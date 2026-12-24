use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

use super::*;

struct Server {
    app: Router,
    state: AppState,
    _dir: TempDir,
}

/// A temporary folder removed when the test ends.
struct TempDir(PathBuf);
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn server() -> Server {
    let dir = std::env::temp_dir().join(format!("cadenze-sync-test-{}", uuid::Uuid::now_v7()));
    let state = open(&dir).await.unwrap();
    Server {
        app: router(state.clone()),
        state,
        _dir: TempDir(dir),
    }
}

impl Server {
    async fn call(
        &self,
        method: Method,
        uri: &str,
        token: Option<&str>,
        headers: &[(&str, &str)],
        body: Body,
    ) -> (StatusCode, Vec<u8>) {
        let mut req = Request::builder().method(method).uri(uri);
        if let Some(t) = token {
            req = req.header("authorization", format!("Bearer {t}"));
        }
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        let res = self
            .app
            .clone()
            .oneshot(req.body(body).unwrap())
            .await
            .unwrap();
        let status = res.status();
        (
            status,
            res.into_body().collect().await.unwrap().to_bytes().to_vec(),
        )
    }

    async fn json(
        &self,
        method: Method,
        uri: &str,
        token: Option<&str>,
        body: Value,
    ) -> (StatusCode, Value) {
        let (s, b) = self
            .call(
                method,
                uri,
                token,
                &[("content-type", "application/json")],
                Body::from(body.to_string()),
            )
            .await;
        (s, serde_json::from_slice(&b).unwrap_or(Value::Null))
    }

    async fn get(&self, uri: &str, token: &str) -> (StatusCode, Value) {
        let (s, b) = self
            .call(Method::GET, uri, Some(token), &[], Body::empty())
            .await;
        (s, serde_json::from_slice(&b).unwrap_or(Value::Null))
    }

    /// Enrols a device and returns its token.
    async fn device(&self, name: &str) -> String {
        let code = add_device(&self.state.pool, name).await.unwrap();
        let (s, body) = self
            .json(
                Method::POST,
                "/v1/devices/enroll",
                None,
                json!({ "code": code }),
            )
            .await;
        assert_eq!(s, StatusCode::OK, "{body}");
        body["token"].as_str().unwrap().to_string()
    }

    async fn push(&self, token: &str, changes: Value) -> (StatusCode, Value) {
        self.json(
            Method::POST,
            "/v1/changes",
            Some(token),
            json!({ "schema": 15, "changes": changes }),
        )
        .await
    }
}

fn change(id: &str, table: &str, row: &str, ct: &str) -> Value {
    json!({ "client_change_id": id, "table": table, "row_id": row, "nonce": "bm9uY2U=", "ciphertext": ct })
}

fn uid() -> String {
    uuid::Uuid::now_v7().to_string()
}

#[tokio::test]
async fn health_needs_no_sign_in() {
    let s = server().await;
    let (status, body) = s
        .call(Method::GET, "/v1/health", None, &[], Body::empty())
        .await;
    assert_eq!(status, StatusCode::OK);
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["ok"], true);
}

#[tokio::test]
async fn an_enrolment_code_works_once_in_any_case_and_spacing() {
    let s = server().await;
    let code = add_device(&s.state.pool, "Office Mac").await.unwrap();
    assert_eq!(code.len(), 14);
    let typed = code.to_lowercase().replace('-', " ");
    let (status, body) = s
        .json(
            Method::POST,
            "/v1/devices/enroll",
            None,
            json!({ "code": typed }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["device_name"], "Office Mac");
    assert!(body["token"].as_str().unwrap().starts_with("cz_"));

    let (again, _) = s
        .json(
            Method::POST,
            "/v1/devices/enroll",
            None,
            json!({ "code": code }),
        )
        .await;
    assert_eq!(again, StatusCode::UNAUTHORIZED);
    // The token isn't stored, only its hash.
    let stored: String = sqlx::query_scalar("SELECT token_hash FROM devices")
        .fetch_one(&s.state.pool)
        .await
        .unwrap();
    assert_eq!(
        stored,
        sha256_hex(body["token"].as_str().unwrap().as_bytes())
    );
}

#[tokio::test]
async fn an_expired_code_is_refused() {
    let s = server().await;
    let code = add_device(&s.state.pool, "Laptop").await.unwrap();
    sqlx::query("UPDATE enrollments SET expires_at = '2000-01-01T00:00:00.000Z'")
        .execute(&s.state.pool)
        .await
        .unwrap();
    let (status, _) = s
        .json(
            Method::POST,
            "/v1/devices/enroll",
            None,
            json!({ "code": code }),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn requests_need_a_live_token() {
    let s = server().await;
    let (none, _) = s
        .call(Method::GET, "/v1/changes", None, &[], Body::empty())
        .await;
    assert_eq!(none, StatusCode::UNAUTHORIZED);
    let (wrong, _) = s.get("/v1/changes", "cz_nope").await;
    assert_eq!(wrong, StatusCode::UNAUTHORIZED);

    let token = s.device("Laptop").await;
    assert_eq!(s.get("/v1/changes", &token).await.0, StatusCode::OK);
    assert_eq!(revoke(&s.state.pool, "Laptop").await.unwrap(), "Laptop");
    assert_eq!(
        s.get("/v1/changes", &token).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert!(revoke(&s.state.pool, "Laptop").await.is_err());
}

#[tokio::test]
async fn a_token_used_by_another_tailscale_user_is_refused() {
    let s = server().await;
    let code = add_device(&s.state.pool, "Laptop").await.unwrap();
    let (_, body) = s
        .call(
            Method::POST,
            "/v1/devices/enroll",
            None,
            &[
                ("content-type", "application/json"),
                (TAILSCALE_LOGIN, "me@example.com"),
            ],
            Body::from(json!({ "code": code }).to_string()),
        )
        .await;
    let token = serde_json::from_slice::<Value>(&body).unwrap()["token"]
        .as_str()
        .unwrap()
        .to_string();
    let as_user = |login: &'static str| {
        let s = &s;
        let token = token.clone();
        async move {
            s.call(
                Method::GET,
                "/v1/changes",
                Some(&token),
                &[(TAILSCALE_LOGIN, login)],
                Body::empty(),
            )
            .await
            .0
        }
    };
    assert_eq!(as_user("me@example.com").await, StatusCode::OK);
    assert_eq!(as_user("someone@example.com").await, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn changes_flow_in_order_to_other_devices_only() {
    let s = server().await;
    let mini = s.device("Office Mac").await;
    let laptop = s.device("Laptop").await;
    let (row_a, row_b) = (uid(), uid());

    let (status, body) = s
        .push(
            &mini,
            json!([
                change(&uid(), "customer", &row_a, "AAAA"),
                change(&uid(), "contact", &row_b, "BBBB")
            ]),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let seqs: Vec<i64> = body["accepted"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["seq"].as_i64().unwrap())
        .collect();
    assert_eq!(seqs, [1, 2]);
    s.push(&laptop, json!([change(&uid(), "task", &uid(), "CCCC")]))
        .await;

    // The laptop sees the Mac's two, in order, and not its own.
    let (_, pulled) = s.get("/v1/changes?since=0", &laptop).await;
    let tables: Vec<&str> = pulled["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["table"].as_str().unwrap())
        .collect();
    assert_eq!(tables, ["customer", "contact"]);
    assert_eq!(pulled["next_since"], 3);
    assert_eq!(pulled["more"], false);

    // The Mac sees the laptop's one.
    let (_, pulled) = s.get("/v1/changes?since=2", &mini).await;
    assert_eq!(pulled["changes"].as_array().unwrap().len(), 1);
    assert_eq!(pulled["changes"][0]["ciphertext"], "CCCC");
    // After a restore, a device can ask for its own changes back too.
    let (_, pulled) = s.get("/v1/changes?since=0&own=true", &laptop).await;
    assert_eq!(pulled["changes"].as_array().unwrap().len(), 3);

    // Paging.
    let (_, page) = s.get("/v1/changes?since=0&limit=1", &laptop).await;
    assert_eq!(page["more"], true);
    assert_eq!(page["next_since"], 1);
}

#[tokio::test]
async fn a_retried_push_is_stored_once() {
    let s = server().await;
    let mini = s.device("Office Mac").await;
    let laptop = s.device("Laptop").await;
    let id = uid();
    let batch = json!([change(&id, "note", &uid(), "AAAA")]);
    let first = s.push(&mini, batch.clone()).await.1["accepted"][0]["seq"].clone();
    let second = s.push(&mini, batch.clone()).await.1["accepted"][0]["seq"].clone();
    assert_eq!(first, second);
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM changes")
        .fetch_one(&s.state.pool)
        .await
        .unwrap();
    assert_eq!(n, 1);
    // Another device can't claim (or learn about) that change id.
    assert_eq!(s.push(&laptop, batch).await.0, StatusCode::CONFLICT);
}

#[tokio::test]
async fn bad_changes_are_refused_whole() {
    let s = server().await;
    let t = s.device("Mac").await;
    for bad in [
        change(&uid(), "task; drop", &uid(), "AAAA"),
        change("not a uuid!", "task", &uid(), "AAAA"),
        change(&uid(), "task", &uid(), "not base64 <>"),
        change(&uid(), "task", &uid(), ""),
    ] {
        let (status, _) = s
            .push(&t, json!([change(&uid(), "task", &uid(), "AAAA"), bad]))
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM changes")
        .fetch_one(&s.state.pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
    let too_many: Vec<Value> = (0..=MAX_BATCH)
        .map(|_| change(&uid(), "task", &uid(), "AAAA"))
        .collect();
    assert_eq!(
        s.push(&t, Value::Array(too_many)).await.0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn compaction_keeps_the_newest_change_of_each_row() {
    let s = server().await;
    let mini = s.device("Office Mac").await;
    let laptop = s.device("Laptop").await;
    let row = uid();
    for ct in ["AAAA", "BBBB", "CCCC"] {
        s.push(&mini, json!([change(&uid(), "task", &row, ct)]))
            .await;
    }
    s.push(&mini, json!([change(&uid(), "note", &uid(), "DDDD")]))
        .await;

    // The laptop hasn't pulled yet: nothing can go.
    assert_eq!(compact(&s.state.pool).await.unwrap(), 0);

    // Both have applied up to #4.
    s.get("/v1/changes?since=4", &laptop).await;
    s.get("/v1/changes?since=4", &mini).await;
    assert_eq!(compact(&s.state.pool).await.unwrap(), 2);

    // A device enrolled now still gets the latest of everything.
    let studio = s.device("New Mac").await;
    let (_, pulled) = s.get("/v1/changes?since=0", &studio).await;
    let cts: Vec<&str> = pulled["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["ciphertext"].as_str().unwrap())
        .collect();
    assert_eq!(cts, ["CCCC", "DDDD"]);
}

#[tokio::test]
async fn revoked_devices_dont_hold_back_compaction() {
    let s = server().await;
    let mini = s.device("Office Mac").await;
    s.device("Old laptop").await;
    let row = uid();
    for ct in ["AAAA", "BBBB"] {
        s.push(&mini, json!([change(&uid(), "task", &row, ct)]))
            .await;
    }
    s.get("/v1/changes?since=2", &mini).await;
    assert_eq!(compact(&s.state.pool).await.unwrap(), 0);
    revoke(&s.state.pool, "Old laptop").await.unwrap();
    assert_eq!(compact(&s.state.pool).await.unwrap(), 1);
}

#[tokio::test]
async fn files_are_stored_once_by_hash() {
    let s = server().await;
    let t = s.device("Mac").await;
    let sha = sha256_hex(b"minutes pdf");
    let uri = format!("/v1/blobs/{sha}");
    let put = |body: &'static [u8]| s.call(Method::PUT, &uri, Some(&t), &[], Body::from(body));
    assert_eq!(put(b"encrypted bytes").await.0, StatusCode::CREATED);
    assert_eq!(put(b"encrypted bytes").await.0, StatusCode::OK);

    let (status, body) = s
        .call(Method::GET, &uri, Some(&t), &[], Body::empty())
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, b"encrypted bytes");

    let missing = format!("/v1/blobs/{}", sha256_hex(b"other"));
    assert_eq!(
        s.call(Method::GET, &missing, Some(&t), &[], Body::empty())
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        s.call(
            Method::GET,
            "/v1/blobs/..%2Fsync.db",
            Some(&t),
            &[],
            Body::empty()
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        s.call(Method::GET, &uri, None, &[], Body::empty()).await.0,
        StatusCode::UNAUTHORIZED
    );
}

#[test]
fn only_private_addresses_are_allowed_by_default() {
    for ok in [
        "127.0.0.1:8787",
        "[::1]:8787",
        "100.101.102.103:8787",
        "[fd7a:115c:a1e0::1]:443",
    ] {
        assert!(private_listen_address(ok), "{ok}");
    }
    for no in [
        "0.0.0.0:8787",
        "[::]:8787",
        "203.0.113.5:443",
        "100.128.0.1:8787",
        "example.com:80",
    ] {
        assert!(!private_listen_address(no), "{no}");
    }
}
