//! `.cadenze` bundles (`.fmeet` from FortiMeeting): hand a series (or a whole customer) to a colleague.
//!
//! A bundle is a zip with `manifest.json`, `data/<table>.json` (every related
//! row, soft-deleted ones included so deletions travel too) and
//! `files/<pdf_path>` for the minutes PDFs.
//!
//! Importing merges by UUID: new rows are inserted, identical rows skipped,
//! and rows that differ become conflicts resolved per row (default: the newer
//! `updated_at` wins). The plan is computed first so the user can review it;
//! applying recomputes the same plan, takes a safety backup, and writes
//! everything in one transaction.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sqlx::{AssertSqlSafe, SqliteConnection, SqlitePool};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::backup::zip_error;
use crate::db;
use crate::domain::task;
use crate::error::{AppError, AppResult};
use crate::settings::Settings;

pub const FORMAT: &str = "cadenze";
/// Bundles FortiMeeting wrote (`.fmeet` files); still imported.
pub const LEGACY_FORMAT: &str = "fmeet";
pub const FORMAT_VERSION: i64 = 1;

/// Every exported table, parents before children (insert order).
const TABLES: [&str; 20] = [
    "customer",
    "contact",
    "team",
    "team_member",
    "meeting_series",
    "series_contact",
    "series_distribution",
    "meeting",
    "roll_call",
    "task",
    "task_assignee",
    "task_team",
    "task_update",
    "note",
    "decision",
    "decision_contact",
    "decision_task",
    "minutes_report",
    "distribution",
    "action_item_send",
];

/// Link tables that allow one live row per pair: a second live link for the
/// same pair (from another machine, with another id) is skipped.
fn natural_key(table: &str) -> Option<[&'static str; 2]> {
    Some(match table {
        "series_contact" | "series_distribution" => ["series_id", "contact_id"],
        "roll_call" => ["meeting_id", "contact_id"],
        "task_assignee" => ["task_id", "contact_id"],
        "team_member" => ["team_id", "contact_id"],
        "task_team" => ["task_id", "team_id"],
        "decision_contact" => ["decision_id", "contact_id"],
        "decision_task" => ["decision_id", "task_id"],
        _ => return None,
    })
}

type Row = Map<String, Value>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub format: String,
    pub format_version: i64,
    pub schema_version: i64,
    pub exported_by: String,
    pub exported_at: String,
    pub scope: ScopeInfo,
    pub counts: BTreeMap<String, usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScopeInfo {
    /// "series" or "customer"
    pub kind: String,
    pub id: String,
    pub name: String,
    pub customer: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", content = "id")]
pub enum Scope {
    Series(String),
    Customer(String),
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

async fn columns(conn: &mut SqliteConnection, table: &str) -> AppResult<Vec<String>> {
    Ok(
        sqlx::query_scalar("SELECT name FROM pragma_table_info(?) ORDER BY cid")
            .bind(table)
            .fetch_all(&mut *conn)
            .await?,
    )
}

/// Rows of `table` matching `cond` (which may use `?1` bound to `ids` as a
/// JSON array), as JSON objects with every column.
async fn fetch(
    conn: &mut SqliteConnection,
    table: &str,
    cond: &str,
    ids: &[String],
) -> AppResult<Vec<Row>> {
    let cols = columns(conn, table).await?;
    let obj = cols
        .iter()
        .map(|c| format!("'{c}', \"{c}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let json: Vec<String> = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT json_object({obj}) FROM {table} WHERE {cond} ORDER BY created_at, id"
    )))
    .bind(serde_json::to_string(ids).expect("serializable"))
    .fetch_all(&mut *conn)
    .await?;
    Ok(json
        .into_iter()
        .map(|j| serde_json::from_str::<Row>(&j).expect("sqlite json_object"))
        .collect())
}

fn ids_of(rows: &[Row]) -> Vec<String> {
    rows.iter().map(|r| s(&r["id"]).to_string()).collect()
}

const IN_IDS: &str = "IN (SELECT value FROM json_each(?1))";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ExportSummary {
    pub path: String,
    pub rows: usize,
    pub files: usize,
}

pub async fn export(
    pool: &SqlitePool,
    profile: &Path,
    settings: &Settings,
    scope: Scope,
    dest: &Path,
) -> AppResult<ExportSummary> {
    let mut conn = pool.acquire().await?;
    let c = &mut *conn;
    let (customer_id, series_rows) = match &scope {
        Scope::Series(id) => {
            let rows = fetch(
                c,
                "meeting_series",
                &format!("id {IN_IDS} AND deleted_at IS NULL"),
                std::slice::from_ref(id),
            )
            .await?;
            let row = rows.first().ok_or(AppError::NotFound("Series"))?;
            (s(&row["customer_id"]).to_string(), rows)
        }
        Scope::Customer(id) => (
            id.clone(),
            fetch(
                c,
                "meeting_series",
                &format!("customer_id {IN_IDS}"),
                std::slice::from_ref(id),
            )
            .await?,
        ),
    };
    let customers = fetch(
        c,
        "customer",
        &format!("id {IN_IDS} AND deleted_at IS NULL"),
        std::slice::from_ref(&customer_id),
    )
    .await?;
    let customer = customers
        .first()
        .ok_or(AppError::NotFound("Customer"))?
        .clone();
    let series_ids = ids_of(&series_rows);

    let mut data: BTreeMap<&str, Vec<Row>> = BTreeMap::new();
    data.insert("customer", customers);
    data.insert(
        "series_contact",
        fetch(
            c,
            "series_contact",
            &format!("series_id {IN_IDS}"),
            &series_ids,
        )
        .await?,
    );
    data.insert(
        "series_distribution",
        fetch(
            c,
            "series_distribution",
            &format!("series_id {IN_IDS}"),
            &series_ids,
        )
        .await?,
    );
    let meetings = fetch(c, "meeting", &format!("series_id {IN_IDS}"), &series_ids).await?;
    let meeting_ids = ids_of(&meetings);
    data.insert("meeting", meetings);
    data.insert("meeting_series", series_rows);
    for table in [
        "roll_call",
        "note",
        "decision",
        "minutes_report",
        "action_item_send",
    ] {
        data.insert(
            table,
            fetch(c, table, &format!("meeting_id {IN_IDS}"), &meeting_ids).await?,
        );
    }
    let tasks = fetch(c, "task", &format!("series_id {IN_IDS}"), &series_ids).await?;
    let task_ids = ids_of(&tasks);
    data.insert("task", tasks);
    for table in ["task_assignee", "task_update"] {
        data.insert(
            table,
            fetch(c, table, &format!("task_id {IN_IDS}"), &task_ids).await?,
        );
    }
    let decision_ids = ids_of(&data["decision"]);
    for table in ["decision_contact", "decision_task"] {
        data.insert(
            table,
            fetch(c, table, &format!("decision_id {IN_IDS}"), &decision_ids).await?,
        );
    }
    let report_ids = ids_of(&data["minutes_report"]);
    data.insert(
        "distribution",
        fetch(
            c,
            "distribution",
            &format!("report_id {IN_IDS}"),
            &report_ids,
        )
        .await?,
    );
    // The series' teams and which tasks they own.
    data.insert(
        "task_team",
        fetch(c, "task_team", &format!("task_id {IN_IDS}"), &task_ids).await?,
    );
    let teams = fetch(c, "team", &format!("series_id {IN_IDS}"), &series_ids).await?;
    let team_ids = ids_of(&teams);
    data.insert(
        "team_member",
        fetch(c, "team_member", &format!("team_id {IN_IDS}"), &team_ids).await?,
    );
    data.insert("team", teams);

    // The customer's contacts, plus any shared contacts referenced above.
    let mut referenced: Vec<String> = data
        .values()
        .flatten()
        .flat_map(|r| ["contact_id", "owner_contact_id"].map(|k| r.get(k)))
        .flatten()
        .filter(|v| !v.is_null())
        .map(|v| s(v).to_string())
        .collect();
    referenced.sort();
    referenced.dedup();
    let mut contacts = fetch(
        c,
        "contact",
        &format!("customer_id {IN_IDS}"),
        std::slice::from_ref(&customer_id),
    )
    .await?;
    contacts.extend(
        fetch(
            c,
            "contact",
            &format!("customer_id IS NULL AND id {IN_IDS}"),
            &referenced,
        )
        .await?,
    );
    data.insert("contact", contacts);

    let scope_info = match &scope {
        Scope::Series(id) => ScopeInfo {
            kind: "series".into(),
            id: id.clone(),
            name: s(&data["meeting_series"][0]["name"]).into(),
            customer: s(&customer["name"]).into(),
        },
        Scope::Customer(id) => ScopeInfo {
            kind: "customer".into(),
            id: id.clone(),
            name: s(&customer["name"]).into(),
            customer: s(&customer["name"]).into(),
        },
    };
    let exported_by = match (
        settings.sender_name.as_str(),
        settings.sender_email.as_str(),
    ) {
        ("", "") => "Unknown".to_string(),
        (n, "") => n.to_string(),
        ("", e) => e.to_string(),
        (n, e) => format!("{n} <{e}>"),
    };
    let manifest = Manifest {
        format: FORMAT.into(),
        format_version: FORMAT_VERSION,
        schema_version: db::schema_version(),
        exported_by,
        exported_at: crate::util::now(),
        scope: scope_info,
        counts: data
            .iter()
            .map(|(t, rows)| (t.to_string(), rows.len()))
            .collect(),
    };

    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let partial = dest.with_extension("cadenze.partial");
    let mut files = 0;
    {
        let mut zip = ZipWriter::new(File::create(&partial)?);
        zip.start_file("manifest.json", opts).map_err(zip_error)?;
        zip.write_all(&serde_json::to_vec_pretty(&manifest).expect("serializable"))?;
        for table in TABLES {
            zip.start_file(format!("data/{table}.json"), opts)
                .map_err(zip_error)?;
            zip.write_all(&serde_json::to_vec(&data[table]).expect("serializable"))?;
        }
        for report in &data["minutes_report"] {
            let rel = s(&report["pdf_path"]);
            if let Ok(bytes) = fs::read(profile.join(rel)) {
                zip.start_file(format!("files/{rel}"), opts)
                    .map_err(zip_error)?;
                zip.write_all(&bytes)?;
                files += 1;
            }
        }
        zip.finish().map_err(zip_error)?;
    }
    fs::rename(&partial, dest)?;
    Ok(ExportSummary {
        path: dest.to_string_lossy().into_owned(),
        rows: data.values().map(Vec::len).sum(),
        files,
    })
}

pub struct Bundle {
    pub manifest: Manifest,
    data: HashMap<String, Vec<Row>>,
    path: std::path::PathBuf,
}

pub fn read(path: &Path) -> AppResult<Bundle> {
    let bad = || AppError::Validation("This is not a Cadenze bundle".into());
    let mut zip = ZipArchive::new(File::open(path)?).map_err(|_| bad())?;
    let mut text = String::new();
    zip.by_name("manifest.json")
        .map_err(|_| bad())?
        .read_to_string(&mut text)?;
    let manifest: Manifest = serde_json::from_str(&text).map_err(|_| bad())?;
    if manifest.format != FORMAT && manifest.format != LEGACY_FORMAT {
        return Err(bad());
    }
    if manifest.schema_version > db::schema_version() || manifest.format_version > FORMAT_VERSION {
        return Err(AppError::Validation(
            "This bundle is from a newer version of Cadenze; update the app first".into(),
        ));
    }
    let mut data = HashMap::new();
    for table in TABLES {
        let mut json = String::new();
        if let Ok(mut f) = zip.by_name(&format!("data/{table}.json")) {
            f.read_to_string(&mut json)?;
            let mut rows: Vec<Row> = serde_json::from_str(&json).map_err(|_| bad())?;
            if table == "contact" {
                rows.iter_mut().for_each(rename_legacy_team);
            }
            data.insert(table.to_string(), rows);
        }
    }
    Ok(Bundle {
        manifest,
        data,
        path: path.to_path_buf(),
    })
}

/// FortiMeeting called the Internal team "Fortinet" (see migration 0013).
fn rename_legacy_team(row: &mut Row) {
    if row.get("team").and_then(Value::as_str) == Some("Fortinet") {
        row.insert("team".into(), Value::from("Internal"));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Choice {
    Mine,
    Theirs,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ImportOptions {
    /// Merge the incoming customer into the local one with the same short code.
    #[serde(default)]
    pub merge_customer: bool,
    /// Per conflict, keyed "table:id".
    #[serde(default)]
    pub choices: HashMap<String, Choice>,
    /// Take every incoming version, ignoring dates and per-row choices.
    #[serde(default)]
    pub theirs_for_all: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FieldDiff {
    pub field: String,
    pub mine: Value,
    pub theirs: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Conflict {
    pub key: String,
    pub table: String,
    pub label: String,
    pub fields: Vec<FieldDiff>,
    pub mine_updated_at: String,
    pub theirs_updated_at: String,
    /// What the default rule (newer wins) picks.
    pub default: Choice,
    /// What will happen given the options.
    pub choice: Choice,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CustomerClash {
    pub short_code: String,
    pub local_name: String,
    pub incoming_name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Rekey {
    pub old_key: String,
    pub new_key: String,
    pub title: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Counts {
    pub insert: usize,
    pub update: usize,
    pub unchanged: usize,
    pub keep: usize,
    pub skip: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ImportPlan {
    pub manifest: Manifest,
    pub customer_clash: Option<CustomerClash>,
    pub counts: BTreeMap<String, Counts>,
    pub conflicts: Vec<Conflict>,
    /// Incoming contacts matched to existing ones by email.
    pub matched_contacts: Vec<String>,
    pub rekeyed: Vec<Rekey>,
    pub warnings: Vec<String>,
}

enum Op {
    Insert(&'static str, Row),
    Update(&'static str, Row),
}

fn label(table: &str, r: &Row) -> String {
    let short = |v: &Value| {
        let t = s(v).lines().next().unwrap_or("").to_string();
        if t.chars().count() > 60 {
            format!("{}…", t.chars().take(60).collect::<String>())
        } else {
            t
        }
    };
    match table {
        "customer" => format!("Customer {}", s(&r["name"])),
        "contact" => format!("Contact {}", s(&r["full_name"])),
        "meeting_series" => format!("Series {}", s(&r["name"])),
        "meeting" => format!(
            "Meeting {} ({})",
            s(&r["title"]),
            s(&r["scheduled_at"]).get(..10).unwrap_or("")
        ),
        "task" => format!("Task {} {}", s(&r["task_key"]), s(&r["title"])),
        "task_update" => format!("Task update: {}", short(&r["body"])),
        "note" => format!("Note: {}", short(&r["body"])),
        "decision" => format!("Decision {}", s(&r["title"])),
        "minutes_report" => format!("Minutes v{}", r["version"]),
        "roll_call" => "Roll call entry".into(),
        "distribution" => format!("Minutes sent to {}", s(&r["email"])),
        "action_item_send" => format!("Action items sent to {}", s(&r["email"])),
        "team" => format!("Team {}", s(&r["name"])),
        other => format!("Link ({})", other.replace('_', " ")),
    }
}

async fn local_row(conn: &mut SqliteConnection, table: &str, id: &str) -> AppResult<Option<Row>> {
    Ok(
        fetch(conn, table, &format!("id {IN_IDS}"), &[id.to_string()])
            .await?
            .into_iter()
            .next(),
    )
}

/// Builds the plan and the operations it implies. Pure apart from reads.
async fn plan_ops(
    pool: &SqlitePool,
    bundle: &Bundle,
    opts: &ImportOptions,
) -> AppResult<(ImportPlan, Vec<Op>)> {
    let mut conn = pool.acquire().await?;
    let c = &mut *conn;
    let mut plan = ImportPlan {
        manifest: bundle.manifest.clone(),
        customer_clash: None,
        counts: BTreeMap::new(),
        conflicts: vec![],
        matched_contacts: vec![],
        rekeyed: vec![],
        warnings: vec![],
    };
    let rows = |t: &str| bundle.data.get(t).cloned().unwrap_or_default();
    let mut customer_map: HashMap<String, String> = HashMap::new();
    let mut contact_map: HashMap<String, String> = HashMap::new();

    // Same customer created separately on two machines: same short code,
    // different id. Merging maps the incoming customer onto the local one.
    for r in rows("customer") {
        let id = s(&r["id"]).to_string();
        if local_row(c, "customer", &id).await?.is_some() {
            continue;
        }
        let local: Option<(String, String)> = sqlx::query_as(
            "SELECT id, name FROM customer WHERE upper(short_code) = upper(?) AND deleted_at IS NULL",
        )
        .bind(s(&r["short_code"]))
        .fetch_optional(&mut *c)
        .await?;
        if let Some((local_id, local_name)) = local {
            plan.customer_clash = Some(CustomerClash {
                short_code: s(&r["short_code"]).into(),
                local_name,
                incoming_name: s(&r["name"]).into(),
            });
            if opts.merge_customer {
                customer_map.insert(id, local_id);
            }
        }
    }

    // The same person, entered on both machines: match by email.
    for r in rows("contact") {
        let id = s(&r["id"]).to_string();
        let email = s(&r["email"]).to_string();
        if email.is_empty()
            || !r["deleted_at"].is_null()
            || local_row(c, "contact", &id).await?.is_some()
        {
            continue;
        }
        let customer = r["customer_id"]
            .as_str()
            .map(|cid| customer_map.get(cid).cloned().unwrap_or(cid.to_string()));
        let local: Option<String> = sqlx::query_scalar(
            "SELECT id FROM contact WHERE lower(email) = lower(?1) AND deleted_at IS NULL
               AND (customer_id IS NULL OR ?2 IS NULL OR customer_id = ?2) LIMIT 1",
        )
        .bind(&email)
        .bind(&customer)
        .fetch_optional(&mut *c)
        .await?;
        if let Some(local_id) = local {
            plan.matched_contacts
                .push(format!("{} ({email})", s(&r["full_name"])));
            contact_map.insert(id, local_id);
        }
    }

    let remap = |table: &str, mut r: Row| -> Row {
        for (field, map) in [("customer_id", &customer_map), ("contact_id", &contact_map)] {
            if let Some(Value::String(v)) = r.get(field)
                && let Some(to) = map.get(v)
            {
                r.insert(field.into(), Value::String(to.clone()));
            }
        }
        if table == "customer"
            && let Some(to) = customer_map.get(s(&r["id"]))
        {
            r.insert("id".into(), Value::String(to.clone()));
        }
        r
    };

    // Task keys: next free sequence per customer, above both sides' maximum.
    let mut next_seq: HashMap<String, i64> = HashMap::new();
    for r in rows("task") {
        let r = remap("task", r);
        let cid = s(&r["customer_id"]).to_string();
        let incoming = r["task_seq"].as_i64().unwrap_or(0);
        let local: i64 =
            sqlx::query_scalar("SELECT COALESCE(MAX(task_seq), 0) FROM task WHERE customer_id = ?")
                .bind(&cid)
                .fetch_one(&mut *c)
                .await?;
        let e = next_seq.entry(cid).or_insert(0);
        *e = (*e).max(local.max(incoming) + 1);
    }
    let mut next_version: HashMap<String, i64> = HashMap::new();
    let mut report_paths: HashMap<String, String> = HashMap::new();

    let mut ops = Vec::new();
    for table in TABLES {
        let local_cols: HashSet<String> = columns(c, table).await?.into_iter().collect();
        for incoming in rows(table) {
            // Contacts matched to a local one stay as the local version.
            if table == "contact" && contact_map.contains_key(s(&incoming["id"])) {
                plan.counts.entry(table.into()).or_default().skip += 1;
                continue;
            }
            let mut r: Row = remap(table, incoming)
                .into_iter()
                .filter(|(k, _)| local_cols.contains(k))
                .collect();
            let id = s(&r["id"]).to_string();
            let counts = plan.counts.entry(table.into()).or_default();
            match local_row(c, table, &id).await? {
                None => {
                    let live = r["deleted_at"].is_null();
                    if let Some([a, b]) = natural_key(table)
                        && live
                    {
                        let exists: Option<String> = sqlx::query_scalar(AssertSqlSafe(format!(
                            "SELECT id FROM {table} WHERE {a} = ?1 AND {b} = ?2 AND deleted_at IS NULL"
                        )))
                        .bind(s(&r[a]))
                        .bind(s(&r[b]))
                        .fetch_optional(&mut *c)
                        .await?;
                        if exists.is_some() {
                            counts.skip += 1;
                            continue;
                        }
                    }
                    if table == "task_assignee" && live && r["is_primary"].as_i64() == Some(1) {
                        let other: Option<String> = sqlx::query_scalar(
                            "SELECT id FROM task_assignee WHERE task_id = ? AND is_primary = 1
                             AND deleted_at IS NULL",
                        )
                        .bind(s(&r["task_id"]))
                        .fetch_optional(&mut *c)
                        .await?;
                        if other.is_some() {
                            r.insert("is_primary".into(), Value::from(0));
                            plan.warnings.push(
                                "A task already had a primary owner here; the incoming one was added as a secondary".into(),
                            );
                        }
                    }
                    if table == "task" {
                        let cid = s(&r["customer_id"]).to_string();
                        let taken: Option<String> = sqlx::query_scalar(
                            "SELECT id FROM task WHERE customer_id = ?1 AND (task_key = ?2 OR task_seq = ?3)",
                        )
                        .bind(&cid)
                        .bind(s(&r["task_key"]))
                        .bind(r["task_seq"].as_i64())
                        .fetch_optional(&mut *c)
                        .await?;
                        if taken.is_some() {
                            let seq = next_seq.get_mut(&cid).expect("computed above");
                            let code: String =
                                sqlx::query_scalar("SELECT short_code FROM customer WHERE id = ?")
                                    .bind(&cid)
                                    .fetch_optional(&mut *c)
                                    .await?
                                    .unwrap_or_else(|| {
                                        s(&r["task_key"])
                                            .rsplit_once('-')
                                            .map_or("TASK", |x| x.0)
                                            .to_string()
                                    });
                            let new_key = task::format_key(&code, *seq);
                            plan.rekeyed.push(Rekey {
                                old_key: s(&r["task_key"]).into(),
                                new_key: new_key.clone(),
                                title: s(&r["title"]).into(),
                            });
                            r.insert("task_seq".into(), Value::from(*seq));
                            r.insert("task_key".into(), Value::String(new_key));
                            *seq += 1;
                        }
                    }
                    if table == "minutes_report" {
                        let mid = s(&r["meeting_id"]).to_string();
                        let taken: Option<String> = sqlx::query_scalar(
                            "SELECT id FROM minutes_report WHERE meeting_id = ? AND version = ?",
                        )
                        .bind(&mid)
                        .bind(r["version"].as_i64())
                        .fetch_optional(&mut *c)
                        .await?;
                        if taken.is_some() {
                            let local_max: i64 = sqlx::query_scalar(
                                "SELECT COALESCE(MAX(version), 0) FROM minutes_report WHERE meeting_id = ?",
                            )
                            .bind(&mid)
                            .fetch_one(&mut *c)
                            .await?;
                            let v = next_version.entry(mid).or_insert(local_max);
                            *v += 1;
                            r.insert("version".into(), Value::from(*v));
                        }
                        report_paths.insert(id.clone(), s(&r["pdf_path"]).into());
                    }
                    counts.insert += 1;
                    ops.push(Op::Insert(table, r));
                }
                Some(local) => {
                    let differs: Vec<FieldDiff> = r
                        .iter()
                        .filter(|(k, v)| local.get(*k) != Some(*v))
                        .map(|(k, v)| FieldDiff {
                            field: k.clone(),
                            mine: local.get(k).cloned().unwrap_or(Value::Null),
                            theirs: v.clone(),
                        })
                        .collect();
                    if differs.is_empty() {
                        counts.unchanged += 1;
                        continue;
                    }
                    let mine_at = s(&local["updated_at"]).to_string();
                    let theirs_at = s(&r["updated_at"]).to_string();
                    let default = if theirs_at > mine_at {
                        Choice::Theirs
                    } else {
                        Choice::Mine
                    };
                    let key = format!("{table}:{id}");
                    let choice = if opts.theirs_for_all {
                        Choice::Theirs
                    } else {
                        opts.choices.get(&key).copied().unwrap_or(default)
                    };
                    let shown: Vec<FieldDiff> = differs
                        .into_iter()
                        .filter(|d| d.field != "updated_at")
                        .collect();
                    // Rows that differ only in their timestamp aren't worth asking about.
                    if !shown.is_empty() {
                        plan.conflicts.push(Conflict {
                            key,
                            table: table.into(),
                            label: label(table, &r),
                            fields: shown,
                            mine_updated_at: mine_at,
                            theirs_updated_at: theirs_at,
                            default,
                            choice,
                        });
                    }
                    match choice {
                        Choice::Theirs => {
                            counts.update += 1;
                            ops.push(Op::Update(table, r));
                        }
                        Choice::Mine => counts.keep += 1,
                    }
                }
            }
        }
    }
    Ok((plan, ops))
}

pub async fn preview(
    pool: &SqlitePool,
    path: &Path,
    opts: &ImportOptions,
) -> AppResult<ImportPlan> {
    let bundle = read(path)?;
    Ok(plan_ops(pool, &bundle, opts).await?.0)
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ImportResult {
    pub plan: ImportPlan,
    pub files: usize,
    pub backup: Option<String>,
}

fn bind_all<'q>(
    mut q: sqlx::query::Query<'q, sqlx::Sqlite, sqlx::sqlite::SqliteArguments>,
    values: &[&Value],
) -> sqlx::query::Query<'q, sqlx::Sqlite, sqlx::sqlite::SqliteArguments> {
    for v in values {
        q = match v {
            Value::Null => q.bind(None::<String>),
            Value::Bool(b) => q.bind(i64::from(*b)),
            Value::Number(n) => match n.as_i64() {
                Some(i) => q.bind(i),
                None => q.bind(n.as_f64()),
            },
            Value::String(s) => q.bind(s.clone()),
            other => q.bind(other.to_string()),
        };
    }
    q
}

pub async fn apply(
    pool: &SqlitePool,
    profile: &Path,
    settings: &Settings,
    path: &Path,
    opts: &ImportOptions,
) -> AppResult<ImportResult> {
    let bundle = read(path)?;
    let (plan, ops) = plan_ops(pool, &bundle, opts).await?;
    if let Some(clash) = &plan.customer_clash
        && !opts.merge_customer
    {
        return Err(AppError::Conflict(format!(
            "You already have a customer with short code {} ({}). Choose to merge into it to import.",
            clash.short_code, clash.local_name
        )));
    }
    let backup = crate::backup::run(pool, profile, settings, "before-import").await?;

    // PDFs first: an existing file with different content is never replaced.
    let mut zip = ZipArchive::new(File::open(&bundle.path)?).map_err(zip_error)?;
    let mut files = 0;
    let mut ops = ops;
    for op in &mut ops {
        let (Op::Insert("minutes_report", r) | Op::Update("minutes_report", r)) = op else {
            continue;
        };
        let rel = s(&r["pdf_path"]).to_string();
        let Ok(mut entry) = zip.by_name(&format!("files/{rel}")) else {
            continue;
        };
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes)?;
        if rel.contains("..") || Path::new(&rel).is_absolute() {
            continue;
        }
        let mut target = rel.clone();
        if let Ok(existing) = fs::read(profile.join(&target))
            && existing != bytes
        {
            target = rel.replacen(".pdf", &format!("-imported-{}.pdf", &s(&r["id"])[..8]), 1);
            r.insert("pdf_path".into(), Value::String(target.clone()));
        }
        let dest = profile.join(&target);
        fs::create_dir_all(dest.parent().expect("has parent"))?;
        if !dest.exists() {
            fs::write(&dest, &bytes)?;
            files += 1;
        }
    }

    let mut tx = pool.begin().await?;
    // Rows can point at others later in the same table (a task merged into a
    // later one), so foreign keys are checked when the import commits.
    sqlx::query("PRAGMA defer_foreign_keys = ON")
        .execute(&mut *tx)
        .await?;
    for op in &ops {
        match op {
            Op::Insert(table, r) => {
                let cols: Vec<&String> = r.keys().collect();
                let marks = vec!["?"; cols.len()].join(", ");
                let names = cols
                    .iter()
                    .map(|c| format!("\"{c}\""))
                    .collect::<Vec<_>>()
                    .join(", ");
                let values: Vec<&Value> = r.values().collect();
                bind_all(
                    sqlx::query(AssertSqlSafe(format!(
                        "INSERT INTO {table} ({names}) VALUES ({marks})"
                    ))),
                    &values,
                )
                .execute(&mut *tx)
                .await
                .map_err(|e| import_error(table, r, e))?;
            }
            Op::Update(table, r) => {
                let cols: Vec<&String> = r.keys().filter(|k| *k != "id").collect();
                let sets = cols
                    .iter()
                    .map(|c| format!("\"{c}\" = ?"))
                    .collect::<Vec<_>>()
                    .join(", ");
                let mut values: Vec<&Value> = cols.iter().map(|c| &r[*c]).collect();
                values.push(&r["id"]);
                bind_all(
                    sqlx::query(AssertSqlSafe(format!(
                        "UPDATE {table} SET {sets} WHERE id = ?"
                    ))),
                    &values,
                )
                .execute(&mut *tx)
                .await
                .map_err(|e| import_error(table, r, e))?;
            }
        }
    }
    tx.commit().await?;
    Ok(ImportResult {
        plan,
        files,
        backup: backup.written.first().map(|b| b.path.clone()),
    })
}

fn import_error(table: &str, r: &Row, e: sqlx::Error) -> AppError {
    AppError::Validation(format!(
        "Nothing was imported: {} could not be written ({e})",
        label(table, r)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::contact::{self, ContactInput, Team};
    use crate::domain::task::{TaskInput, TaskStatus};
    use crate::domain::{customer, fixtures, note, report};

    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("fm-{name}-{}", crate::util::new_id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn person(team: Team, name: &str, email: &str) -> ContactInput {
        ContactInput {
            team,
            full_name: name.into(),
            organization: String::new(),
            title: String::new(),
            email: email.into(),
            phone: String::new(),
            notes: String::new(),
        }
    }

    /// A file database: imports take a backup with `VACUUM INTO`, which an
    /// in-memory test database cannot write to disk.
    async fn file_pool(profile: &Path) -> SqlitePool {
        db::open(&profile.join(db::DB_FILE)).await.unwrap()
    }

    async fn count(pool: &SqlitePool, table: &str) -> i64 {
        sqlx::query_scalar(AssertSqlSafe(format!("SELECT COUNT(*) FROM {table}")))
            .fetch_one(pool)
            .await
            .unwrap()
    }

    /// A customer with a series, a meeting with content and a minutes PDF.
    async fn source(pool: &SqlitePool, profile: &Path) -> (customer::Customer, String, String) {
        let acme = fixtures::customer(pool, "Acme Logistics", "ACME").await;
        let dana = contact::create(
            pool,
            &acme.id,
            person(Team::Customer, "Dana Whitfield", "dana@acme.example"),
        )
        .await
        .unwrap();
        let me = contact::create_shared(
            pool,
            person(Team::Internal, "Sam Rivera", "sam@yourco.example"),
        )
        .await
        .unwrap();
        let s = fixtures::series(pool, &acme.id, "QBR").await;
        crate::domain::series::set_distribution(pool, &s.id, vec![dana.id.clone(), me.id.clone()])
            .await
            .unwrap();
        let m = fixtures::meeting(pool, &s.id, "2026-10-15T14:00:00Z").await;
        crate::domain::roll_call::add_attendee(pool, &m.id, &dana.id)
            .await
            .unwrap();
        let mut t = task::NewTask {
            task: TaskInput {
                title: "Upgrade firewall firmware".into(),
                ..Default::default()
            },
            assignees: Default::default(),
        };
        t.assignees.primary = Some(me.id.clone());
        let t = task::create(pool, &m.id, t).await.unwrap();
        note::create(pool, &m.id, "Change freeze starts Dec 12".into())
            .await
            .unwrap();
        // A team with a member, owning the task: teams travel with the series.
        let net = crate::domain::team::create(pool, &s.id, "Networking Team")
            .await
            .unwrap();
        crate::domain::team::set_members(pool, &net.team.id, vec![dana.id.clone()])
            .await
            .unwrap();
        let owners = task::AssigneesInput {
            primary: Some(me.id.clone()),
            secondaries: vec![],
            teams: vec![net.team.id.clone()],
        };
        task::set_assignees(pool, &t.task.id, owners).await.unwrap();
        crate::report::generate(pool, profile, &m.id).await.unwrap();
        (acme, s.id, t.task.id)
    }

    #[tokio::test]
    async fn merged_tasks_and_notes_travel_with_their_history() {
        use crate::domain::{fixtures, merge, series};
        let (pa, pb) = (temp("ma"), temp("mb"));
        let (a, b) = (file_pool(&pa).await, file_pool(&pb).await);
        let acme = fixtures::customer(&a, "Acme Logistics", "ACME").await;
        let s = fixtures::series(&a, &acme.id, "Bi-Weekly Engineering").await;
        let m = fixtures::meeting(&a, &s.id, "2026-10-29T14:00:00Z").await;
        // The earlier task goes into the later one: it points forward.
        let first = fixtures::task(&a, &m.id, "Firmware upgrade").await;
        let keep = fixtures::task(&a, &m.id, "Upgrade firewall firmware").await;
        let n = note::create(&a, &m.id, "Release notes first".into())
            .await
            .unwrap();
        let input = merge::MergeInput {
            tasks: vec![first.task.id.clone()],
            notes: vec![n.id.clone()],
        };
        merge::merge(&a, &m.id, &keep.task.id, input).await.unwrap();
        let entry = merge::history(&a, &keep.task.id).await.unwrap()[1].entries[0]
            .id
            .clone();
        merge::send_to_main(&a, &keep.task.id, &entry)
            .await
            .unwrap();

        let file = pa.join("merged.fmeet");
        let scope = Scope::Series(s.id.clone());
        export(&a, &pa, &Settings::default(), scope, &file)
            .await
            .unwrap();
        apply(
            &b,
            &pb,
            &Settings::default(),
            &file,
            &ImportOptions::default(),
        )
        .await
        .unwrap();
        let h = merge::history(&b, &keep.task.id).await.unwrap();
        assert_eq!(h.len(), 2);
        assert!(h[1].entries[0].sent);
        assert!(note::list_for_meeting(&b, &m.id).await.unwrap().is_empty());
        let _ = series::get(&b, &s.id).await.unwrap();
    }

    #[tokio::test]
    async fn a_shared_contact_who_only_owns_the_series_travels_with_it() {
        use crate::domain::series;
        let (pa, pb) = (temp("a"), temp("b"));
        let (a, b) = (file_pool(&pa).await, file_pool(&pb).await);
        let acme = crate::domain::fixtures::customer(&a, "Acme Logistics", "ACME").await;
        let owner = contact::create_shared(
            &a,
            ContactInput {
                team: Team::Internal,
                full_name: "Sam Rivera".into(),
                organization: String::new(),
                title: String::new(),
                email: String::new(),
                phone: String::new(),
                notes: String::new(),
            },
        )
        .await
        .unwrap();
        let s = series::create(
            &a,
            &acme.id,
            series::SeriesInput {
                name: "QBR".into(),
                cadence: series::Cadence::Quarterly,
                goals: String::new(),
                intent: String::new(),
                color: None,
                owner_contact_id: Some(owner.id.clone()),
                default_join_mode: None,
            },
        )
        .await
        .unwrap();
        let file = pa.join("owner.fmeet");
        export(
            &a,
            &pa,
            &Settings::default(),
            Scope::Series(s.id.clone()),
            &file,
        )
        .await
        .unwrap();
        apply(
            &b,
            &pb,
            &Settings::default(),
            &file,
            &ImportOptions::default(),
        )
        .await
        .unwrap();
        let imported = series::get(&b, &s.id).await.unwrap();
        assert_eq!(
            imported.owner_contact_id.as_deref(),
            Some(owner.id.as_str())
        );
        assert_eq!(
            contact::get(&b, &owner.id).await.unwrap().full_name,
            "Sam Rivera"
        );
    }

    #[tokio::test]
    async fn export_then_import_into_an_empty_database() {
        let (pa, pb) = (temp("a"), temp("b"));
        let (a, b) = (file_pool(&pa).await, file_pool(&pb).await);
        let (acme, series_id, _) = source(&a, &pa).await;
        let file = pa.join("handoff.fmeet");
        let out = export(
            &a,
            &pa,
            &Settings::default(),
            Scope::Series(series_id),
            &file,
        )
        .await
        .unwrap();
        assert_eq!(out.files, 1);

        let plan = preview(&b, &file, &ImportOptions::default()).await.unwrap();
        assert_eq!(plan.manifest.scope.customer, "Acme Logistics");
        assert!(plan.conflicts.is_empty() && plan.customer_clash.is_none());
        assert_eq!(plan.counts["task"].insert, 1);
        assert_eq!(plan.counts["contact"].insert, 2); // Dana + the shared contact

        let res = apply(
            &b,
            &pb,
            &Settings::default(),
            &file,
            &ImportOptions::default(),
        )
        .await
        .unwrap();
        assert_eq!(res.files, 1);
        assert!(res.backup.is_some());
        for t in TABLES {
            assert_eq!(count(&a, t).await, count(&b, t).await, "{t}");
        }
        let reports = report::list_for_meeting(&b, &plan_meeting(&b).await)
            .await
            .unwrap();
        assert!(pb.join(&reports[0].report.pdf_path).exists());
        assert!(
            contact::list_for_customer(&b, &acme.id)
                .await
                .unwrap()
                .iter()
                .any(|c| c.customer_id.is_none())
        );

        // Importing the same bundle again changes nothing.
        let again = preview(&b, &file, &ImportOptions::default()).await.unwrap();
        assert!(
            again
                .counts
                .values()
                .all(|c| c.insert == 0 && c.update == 0)
        );
    }

    async fn plan_meeting(pool: &SqlitePool) -> String {
        sqlx::query_scalar("SELECT id FROM meeting LIMIT 1")
            .fetch_one(pool)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn conflicts_default_to_newer_and_respect_choices() {
        let (pa, pb) = (temp("a"), temp("b"));
        let (a, b) = (file_pool(&pa).await, file_pool(&pb).await);
        let (acme, _, task_id) = source(&a, &pa).await;
        let file = pa.join("one.fmeet");
        export(
            &a,
            &pa,
            &Settings::default(),
            Scope::Customer(acme.id.clone()),
            &file,
        )
        .await
        .unwrap();
        apply(
            &b,
            &pb,
            &Settings::default(),
            &file,
            &ImportOptions::default(),
        )
        .await
        .unwrap();

        // Colleague (a) edits the task; I (b) edit the customer notes later.
        task::update(
            &a,
            &task_id,
            TaskInput {
                title: "Upgrade to 7.4.5".into(),
                status: TaskStatus::InProgress,
                ..Default::default()
            },
        )
        .await
        .unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        customer::update(
            &b,
            &acme.id,
            customer::CustomerInput {
                name: "Acme Logistics".into(),
                short_code: "ACME".into(),
                notes: "Mine".into(),
            },
        )
        .await
        .unwrap();
        // ...and (a) deletes the note.
        let note_id: String = sqlx::query_scalar("SELECT id FROM note")
            .fetch_one(&a)
            .await
            .unwrap();
        note::delete(&a, &note_id).await.unwrap();
        let file2 = pa.join("two.fmeet");
        export(
            &a,
            &pa,
            &Settings::default(),
            Scope::Customer(acme.id.clone()),
            &file2,
        )
        .await
        .unwrap();

        let plan = preview(&b, &file2, &ImportOptions::default())
            .await
            .unwrap();
        let by = |label: &str| {
            plan.conflicts
                .iter()
                .find(|c| c.label.starts_with(label))
                .unwrap()
                .clone()
        };
        assert_eq!(by("Task ").default, Choice::Theirs);
        assert!(by("Task ").fields.iter().any(|f| f.field == "title"));
        assert_eq!(by("Customer ").default, Choice::Mine);
        assert_eq!(by("Note").default, Choice::Theirs);

        // Override: keep my version of the task.
        let mut opts = ImportOptions::default();
        opts.choices.insert(by("Task ").key, Choice::Mine);
        apply(&b, &pb, &Settings::default(), &file2, &opts)
            .await
            .unwrap();
        assert_eq!(
            task::get(&b, &task_id).await.unwrap().task.title,
            "Upgrade firewall firmware"
        );
        assert_eq!(customer::get(&b, &acme.id).await.unwrap().notes, "Mine");
        // The deletion travelled.
        assert!(note::get(&b, &note_id).await.is_err());

        // "Take theirs for all" overrides dates and choices.
        let all = ImportOptions {
            theirs_for_all: true,
            ..Default::default()
        };
        apply(&b, &pb, &Settings::default(), &file2, &all)
            .await
            .unwrap();
        assert_eq!(
            task::get(&b, &task_id).await.unwrap().task.title,
            "Upgrade to 7.4.5"
        );
        assert_eq!(customer::get(&b, &acme.id).await.unwrap().notes, "");
    }

    #[tokio::test]
    async fn same_customer_on_two_machines_merges_and_rekeys() {
        let (pa, pb) = (temp("a"), temp("b"));
        let (a, b) = (file_pool(&pa).await, file_pool(&pb).await);
        let (acme_a, _, _) = source(&a, &pa).await;
        let file = pa.join("x.fmeet");
        export(
            &a,
            &pa,
            &Settings::default(),
            Scope::Customer(acme_a.id.clone()),
            &file,
        )
        .await
        .unwrap();

        // B created "ACME" independently, with its own ACME-0001 and the same Dana.
        let acme_b = fixtures::customer(&b, "ACME Logistics Inc", "ACME").await;
        let dana_b = contact::create(
            &b,
            &acme_b.id,
            person(Team::Customer, "Dana W.", "DANA@acme.example"),
        )
        .await
        .unwrap();
        let sb = fixtures::series(&b, &acme_b.id, "Weekly").await;
        let mb = fixtures::meeting(&b, &sb.id, "2026-10-01T14:00:00Z").await;
        fixtures::task(&b, &mb.id, "B's own first task").await;

        let plan = preview(&b, &file, &ImportOptions::default()).await.unwrap();
        assert_eq!(
            plan.customer_clash.as_ref().unwrap().local_name,
            "ACME Logistics Inc"
        );
        assert!(matches!(
            apply(
                &b,
                &pb,
                &Settings::default(),
                &file,
                &ImportOptions::default()
            )
            .await,
            Err(AppError::Conflict(_))
        ));

        let opts = ImportOptions {
            merge_customer: true,
            ..Default::default()
        };
        let res = apply(&b, &pb, &Settings::default(), &file, &opts)
            .await
            .unwrap();
        assert_eq!(res.plan.rekeyed.len(), 1);
        assert_eq!(
            (
                res.plan.rekeyed[0].old_key.as_str(),
                res.plan.rekeyed[0].new_key.as_str()
            ),
            ("ACME-0001", "ACME-0002")
        );
        assert!(
            res.plan
                .matched_contacts
                .iter()
                .any(|m| m.contains("dana@acme.example"))
        );

        // One customer, one Dana, both series, both tasks with distinct keys.
        assert_eq!(count(&b, "customer").await, 1);
        let contacts = contact::list_for_customer(&b, &acme_b.id).await.unwrap();
        assert_eq!(
            contacts
                .iter()
                .filter(|c| c.email.eq_ignore_ascii_case("dana@acme.example"))
                .count(),
            1
        );
        let series = crate::domain::series::list_for_customer(&b, &acme_b.id)
            .await
            .unwrap();
        assert_eq!(series.len(), 2);
        let keys: Vec<String> = sqlx::query_scalar("SELECT task_key FROM task ORDER BY task_seq")
            .fetch_all(&b)
            .await
            .unwrap();
        assert_eq!(keys, ["ACME-0001", "ACME-0002"]);
        // Imported history now points at B's Dana.
        let on_list: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM series_distribution WHERE contact_id = ?")
                .bind(&dana_b.id)
                .fetch_one(&b)
                .await
                .unwrap();
        assert_eq!(on_list, 1);
    }

    /// A `.fmeet` from FortiMeeting: old format name, and the Internal team
    /// still called "Fortinet".
    #[tokio::test]
    async fn imports_fortimeeting_bundles() {
        let (pa, pb) = (temp("old-a"), temp("old-b"));
        let (a, b) = (file_pool(&pa).await, file_pool(&pb).await);
        let (_, series_id, _) = source(&a, &pa).await;
        let new = pa.join("new.cadenze");
        let settings = Settings::default();
        export(&a, &pa, &settings, Scope::Series(series_id), &new)
            .await
            .unwrap();

        let old = pa.join("old.fmeet");
        {
            let mut src = ZipArchive::new(File::open(&new).unwrap()).unwrap();
            let mut out = ZipWriter::new(File::create(&old).unwrap());
            for i in 0..src.len() {
                let mut f = src.by_index(i).unwrap();
                let name = f.name().unwrap().to_string();
                let mut text = Vec::new();
                f.read_to_end(&mut text).unwrap();
                if name == "manifest.json" || name == "data/contact.json" {
                    let t = String::from_utf8(text).unwrap();
                    let t = t.replace("\"cadenze\"", "\"fmeet\"");
                    text = t.replace("\"Internal\"", "\"Fortinet\"").into_bytes();
                }
                out.start_file(name, SimpleFileOptions::default()).unwrap();
                out.write_all(&text).unwrap();
            }
            out.finish().unwrap();
        }
        assert_eq!(read(&old).unwrap().manifest.format, LEGACY_FORMAT);

        apply(&b, &pb, &settings, &old, &ImportOptions::default())
            .await
            .unwrap();
        let teams: Vec<String> = sqlx::query_scalar("SELECT team FROM contact ORDER BY team")
            .fetch_all(&b)
            .await
            .unwrap();
        assert_eq!(teams, ["Customer", "Internal"]);
    }

    #[tokio::test]
    async fn rejects_other_files() {
        let p = temp("bad");
        let file = p.join("x.fmeet");
        fs::write(&file, b"not a zip").unwrap();
        assert!(matches!(read(&file), Err(AppError::Validation(_))));
    }
}
