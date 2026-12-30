//! AI meeting summaries through a choice of providers. Nothing is sent
//! anywhere unless the user runs a summary and picks the provider for that
//! run. API keys live only in the OS keychain.
//!
//! Each provider is a request builder and a response parser (pure, tested)
//! plus one shared HTTP send.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::error::{AppError, AppResult};
use crate::report::minutes::Minutes;
use crate::settings::AiSettings;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Provider {
    Anthropic,
    OpenAI,
    Gemini,
    AzureOpenAI,
    /// Ollama on this Mac.
    Ollama,
    /// Ollama on another machine you reach privately (e.g. over Tailscale).
    OllamaRemote,
}

impl Provider {
    pub fn label(self) -> &'static str {
        match self {
            Provider::Anthropic => "Claude",
            Provider::OpenAI => "OpenAI",
            Provider::Gemini => "Gemini",
            Provider::AzureOpenAI => "Azure OpenAI",
            Provider::Ollama => "Ollama",
            Provider::OllamaRemote => "Ollama (remote)",
        }
    }

    /// Ollama runs on this machine; the others are cloud services.
    pub fn is_cloud(self) -> bool {
        !self.is_ollama()
    }

    pub fn is_ollama(self) -> bool {
        matches!(self, Provider::Ollama | Provider::OllamaRemote)
    }

    fn keychain_user(self) -> &'static str {
        match self {
            Provider::Anthropic => "ai:anthropic",
            Provider::OpenAI => "ai:openai",
            Provider::Gemini => "ai:gemini",
            Provider::AzureOpenAI => "ai:azure-openai",
            Provider::Ollama => "ai:ollama",
            Provider::OllamaRemote => "ai:ollama-remote",
        }
    }
}

pub const DEFAULT_ANTHROPIC_MODEL: &str = "claude-opus-5-5";
const ANTHROPIC_VERSION: &str = "2026-10-21";
/// Server-side fallback: a safety decline is re-run on another model instead
/// of failing the summary.
const ANTHROPIC_FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";

pub const SYSTEM: &str = "You write concise, accurate, professional summaries of customer \
    meetings for the meeting minutes. You never invent facts, names, dates or commitments. \
    Say who said or owns something only when the transcript or the recorded items show it. \
    Transcript lines labelled with a placeholder such as Speaker 2 or Remote are from someone \
    unidentified: never guess who that is and never print the placeholder; describe what was \
    said without naming anyone.";

pub const DEFAULT_TEMPLATE: &str = "Summarize this customer meeting for the minutes that go to everyone who attended.

Use exactly this layout in plain text. Do not use Markdown, asterisks or # symbols. Put each section label on its own line, and start each point with \"- \". Leave a blank line between sections. Leave out any section with nothing to report.

Overview
One or two sentences on the purpose of the meeting and the outcome.

Key discussion points
- 2 to 5 short points. Name who raised something only when the transcript shows it.

Next steps
- Who will do what, and by when if it was stated.

Only state what the transcript or the items below support. The minutes already list every task and decision in full, so summarize rather than repeat them. Return only the summary, with no introduction.

Meeting: {meeting}
Attendees: {attendees}

Decisions recorded:
{decisions}

Tasks:
{tasks}

Notes:
{notes}

Transcript:
{transcript}";

/// The default before sectioned summaries; if a saved template is still this
/// one, it was never customized, so it moves to the new default.
pub const OLD_DEFAULT_TEMPLATE: &str = "Summarize this customer meeting for the minutes that go to everyone who attended.

Write 4 to 8 short sentences or bullet points covering the purpose of the meeting, what was discussed, what was decided, and what happens next (who owns what). Use plain, professional language. Only state what the transcript or the items below support. The minutes already list every task and decision in full, so summarize rather than repeat them. Return only the summary text, without a heading.

Meeting: {meeting}
Attendees: {attendees}

Decisions recorded:
{decisions}

Tasks:
{tasks}

Notes:
{notes}

Transcript:
{transcript}";

fn bullets<T>(items: &[T], f: impl Fn(&T) -> String) -> String {
    if items.is_empty() {
        "(none)".into()
    } else {
        items
            .iter()
            .map(|i| format!("- {}", f(i)))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// Fills the template with the meeting's structured items and transcript, so
/// the summary matches what was captured by hand.
pub fn build_prompt(template: &str, m: &Minutes, transcript: Option<&str>) -> String {
    let meeting = format!("{} ({}, {}), {}", m.title, m.customer, m.series, m.date);
    let attendees = m
        .attendees
        .iter()
        .flat_map(|g| {
            g.people
                .iter()
                .map(move |p| format!("{} ({})", p.name, g.label))
        })
        .collect::<Vec<_>>()
        .join(", ");
    let decisions = bullets(&m.decisions, |d| {
        let mut s = d.title.clone();
        if !d.body.is_empty() {
            s.push_str(&format!(": {}", d.body.replace('\n', " ")));
        }
        s
    });
    let mut task_lines: Vec<String> = m
        .new_tasks
        .iter()
        .map(|t| {
            format!(
                "{} {} (new; owner {}; {}{})",
                t.key,
                t.title,
                t.primary.as_deref().unwrap_or("unassigned"),
                t.status,
                t.due
                    .as_deref()
                    .map(|d| format!("; due {d}"))
                    .unwrap_or_default()
            )
        })
        .collect();
    task_lines.extend(m.updated_tasks.iter().map(|t| {
        let updates: Vec<String> = t
            .updates
            .iter()
            .filter(|u| !u.body.is_empty())
            .map(|u| u.body.replace('\n', " "))
            .collect();
        format!(
            "{} {} (updated; {}, {}%){}",
            t.key,
            t.title,
            t.status,
            t.percent,
            if updates.is_empty() {
                String::new()
            } else {
                format!(": {}", updates.join("; "))
            }
        )
    }));
    let tasks = bullets(&task_lines, Clone::clone);
    let notes = bullets(&m.notes, |n| n.replace('\n', " "));
    let transcript = match transcript.map(str::trim) {
        Some(t) if !t.is_empty() => t.to_string(),
        _ => "(No transcript. Summarize from the items above.)".into(),
    };
    template
        .replace("{meeting}", &meeting)
        .replace(
            "{attendees}",
            if attendees.is_empty() {
                "(not recorded)"
            } else {
                &attendees
            },
        )
        .replace("{decisions}", &decisions)
        .replace("{tasks}", &tasks)
        .replace("{notes}", &notes)
        .replace("{transcript}", &transcript)
}

pub struct Request {
    pub url: String,
    pub headers: Vec<(&'static str, String)>,
    pub body: Value,
}

pub fn default_base(p: Provider, s: &AiSettings) -> String {
    match p {
        Provider::Anthropic => "https://api.anthropic.com".into(),
        Provider::OpenAI => "https://api.openai.com".into(),
        Provider::Gemini => "https://generativelanguage.googleapis.com".into(),
        Provider::AzureOpenAI => azure_base(&s.azure_endpoint),
        Provider::Ollama => s.ollama_url.trim_end_matches('/').to_string(),
        Provider::OllamaRemote => s.ollama_remote_url.trim().trim_end_matches('/').to_string(),
    }
}

/// The resource address, however much of the API path was pasted with it.
fn azure_base(endpoint: &str) -> String {
    let e = endpoint.trim().trim_end_matches('/');
    let e = e.strip_suffix("/openai/v1").unwrap_or(e);
    e.strip_suffix("/openai").unwrap_or(e).to_string()
}

/// The key goes in a header, so it only travels over HTTPS (or to this machine).
fn check_azure_endpoint(endpoint: &str) -> AppResult<()> {
    let base = azure_base(endpoint);
    if base.is_empty() {
        return Err(AppError::Validation(
            "Set the Azure OpenAI endpoint in Settings → AI first".into(),
        ));
    }
    if base.starts_with("https://") || base.starts_with("http://127.0.0.1") {
        return Ok(());
    }
    Err(AppError::Validation(format!(
        "The Azure OpenAI endpoint must start with https:// (got {base})"
    )))
}

/// How a run is named in the minutes: "Ollama on Home server" for the remote one.
pub fn display_name(p: Provider, s: &AiSettings) -> String {
    match p {
        Provider::OllamaRemote => format!("Ollama on {}", remote_name(s)),
        _ => p.label().to_string(),
    }
}

pub fn remote_name(s: &AiSettings) -> &str {
    match s.ollama_remote_name.trim() {
        "" => "remote",
        n => n,
    }
}

pub fn model_for(p: Provider, s: &AiSettings) -> AppResult<String> {
    if p == Provider::OllamaRemote && s.ollama_remote_url.trim().is_empty() {
        return Err(AppError::Validation(
            "Set the remote Ollama's address in Settings → AI first".into(),
        ));
    }
    if p == Provider::AzureOpenAI {
        check_azure_endpoint(&s.azure_endpoint)?;
    }
    let m = match p {
        Provider::Anthropic => s.anthropic_model.trim(),
        Provider::OpenAI => s.openai_model.trim(),
        Provider::Gemini => s.gemini_model.trim(),
        Provider::AzureOpenAI => s.azure_deployment.trim(),
        Provider::Ollama => s.ollama_model.trim(),
        Provider::OllamaRemote => s.ollama_remote_model.trim(),
    };
    if m.is_empty() && p == Provider::AzureOpenAI {
        return Err(AppError::Validation(
            "Set the Azure OpenAI deployment name in Settings → AI first".into(),
        ));
    }
    if m.is_empty() {
        return Err(AppError::Validation(format!(
            "Set the {} model in Settings → AI first",
            p.label()
        )));
    }
    Ok(m.to_string())
}

pub fn build_request(
    p: Provider,
    base: &str,
    model: &str,
    key: &str,
    system: &str,
    prompt: &str,
) -> Request {
    match p {
        Provider::Anthropic => Request {
            url: format!("{base}/v1/messages"),
            headers: vec![
                ("x-api-key", key.into()),
                ("anthropic-version", ANTHROPIC_VERSION.into()),
                ("anthropic-beta", ANTHROPIC_FALLBACK_BETA.into()),
            ],
            body: json!({
                "model": model,
                "max_tokens": 16000,
                "system": system,
                "messages": [{"role": "user", "content": prompt}],
                // Opus 5.5 defaults to medium; set it explicitly.
                "output_config": {"effort": "medium"},
                "fallbacks": "default",
            }),
        },
        Provider::OpenAI => Request {
            url: format!("{base}/v1/chat/completions"),
            headers: vec![("authorization", format!("Bearer {key}"))],
            body: json!({
                "model": model,
                "messages": [
                    {"role": "system", "content": system},
                    {"role": "user", "content": prompt},
                ],
            }),
        },
        // Azure's v1 API: `model` is the name of your deployment.
        Provider::AzureOpenAI => Request {
            url: format!("{base}/openai/v1/chat/completions"),
            headers: vec![("api-key", key.into())],
            body: json!({
                "model": model,
                "messages": [
                    {"role": "system", "content": system},
                    {"role": "user", "content": prompt},
                ],
            }),
        },
        Provider::Gemini => Request {
            url: format!("{base}/v1beta/models/{model}:generateContent"),
            headers: vec![("x-goog-api-key", key.into())],
            body: json!({
                "systemInstruction": {"parts": [{"text": system}]},
                "contents": [{"role": "user", "parts": [{"text": prompt}]}],
            }),
        },
        Provider::Ollama | Provider::OllamaRemote => Request {
            url: format!("{base}/api/chat"),
            headers: vec![],
            body: json!({
                "model": model,
                "stream": false,
                "messages": [
                    {"role": "system", "content": system},
                    {"role": "user", "content": prompt},
                ],
            }),
        },
    }
}

/// The summary text and the model that produced it.
#[derive(Debug, Clone, PartialEq)]
pub struct Reply {
    pub text: String,
    pub model: String,
}

fn api_message(body: &Value) -> Option<String> {
    body.pointer("/error/message")
        .or_else(|| body.get("error"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

const CONTENT_FILTERED: &str = "The provider's content filter blocked this summary. \
    Edit the summary by hand or try another provider.";

pub fn parse_response(p: Provider, status: u16, body: &Value, model: &str) -> AppResult<Reply> {
    let label = p.label();
    if !(200..300).contains(&status) {
        let detail = api_message(body).unwrap_or_default();
        let msg = match status {
            401 | 403 => format!("{label} rejected the API key. Check it in Settings → AI."),
            404 if p.is_ollama() => {
                format!("Ollama doesn't have the model {model}. Run `ollama pull {model}` first.")
            }
            404 if p == Provider::AzureOpenAI => {
                format!(
                    "Azure OpenAI has no deployment named {model}. Check the endpoint and deployment in Settings → AI."
                )
            }
            404 => format!("{label} doesn't know the model {model}. Check it in Settings → AI."),
            400 if body.pointer("/error/code").and_then(Value::as_str)
                == Some("content_filter") =>
            {
                return Err(AppError::Validation(CONTENT_FILTERED.into()));
            }
            429 => format!("{label} is rate-limiting requests; try again in a minute."),
            500..=599 => {
                format!("{label} is unavailable or overloaded right now; try again shortly.")
            }
            _ => format!("{label} returned an error ({status})"),
        };
        return Err(AppError::Validation(if detail.is_empty() {
            msg
        } else {
            format!("{msg} {detail}")
        }));
    }
    let text = match p {
        Provider::Anthropic => {
            match body["stop_reason"].as_str() {
                Some("refusal") => {
                    return Err(AppError::Validation(
                        "Claude declined to summarize this meeting. Edit the summary by hand or try another provider.".into(),
                    ));
                }
                Some("max_tokens") => {
                    return Err(AppError::Validation(
                        "The summary was cut off; try again".into(),
                    ));
                }
                _ => {}
            }
            body["content"]
                .as_array()
                .map(|blocks| {
                    blocks
                        .iter()
                        .filter(|b| b["type"] == "text")
                        .filter_map(|b| b["text"].as_str())
                        .collect::<Vec<_>>()
                        .join("")
                })
                .unwrap_or_default()
        }
        Provider::OpenAI | Provider::AzureOpenAI => {
            if body
                .pointer("/choices/0/finish_reason")
                .and_then(Value::as_str)
                == Some("content_filter")
            {
                return Err(AppError::Validation(CONTENT_FILTERED.into()));
            }
            body.pointer("/choices/0/message/content")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        }
        Provider::Gemini => {
            if let Some(reason) = body
                .pointer("/promptFeedback/blockReason")
                .and_then(Value::as_str)
            {
                return Err(AppError::Validation(format!(
                    "Gemini blocked the request ({reason})"
                )));
            }
            body.pointer("/candidates/0/content/parts")
                .and_then(Value::as_array)
                .map(|parts| {
                    parts
                        .iter()
                        .filter_map(|p| p["text"].as_str())
                        .collect::<Vec<_>>()
                        .join("")
                })
                .unwrap_or_default()
        }
        Provider::Ollama | Provider::OllamaRemote => body
            .pointer("/message/content")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
    };
    let text = text.trim().to_string();
    if text.is_empty() {
        return Err(AppError::Validation(format!(
            "{label} returned an empty summary; try again"
        )));
    }
    Ok(Reply {
        text,
        model: body["model"].as_str().unwrap_or(model).to_string(),
    })
}

/// The remote Ollama is on a private network that may be down.
pub fn remote_unreachable(url: &str) -> String {
    let host = url
        .split("://")
        .nth(1)
        .and_then(|r| r.split('/').next())
        .unwrap_or(url);
    format!(
        "Couldn't reach the remote Ollama at {host}. Check that Tailscale (or your network) \
         is connected and Ollama is running there."
    )
}

pub const OLLAMA_UNREACHABLE: &str = "Ollama isn't installed or isn't running on this Mac. \
     Install it from ollama.com (or `brew install ollama`), open it, then try again.";

/// A model Ollama has downloaded.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct OllamaModel {
    pub name: String,
    /// Bytes on disk.
    pub size: u64,
}

/// Lists the models the local Ollama has (`GET /api/tags`), so Settings can
/// offer them instead of a free-text name. Nothing leaves the machine.
pub async fn ollama_models(base: &str) -> AppResult<Vec<OllamaModel>> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(5))
        .build()
        .map_err(|e| AppError::Validation(e.to_string()))?;
    let url = format!("{}/api/tags", base.trim_end_matches('/'));
    let resp = client.get(&url).send().await.map_err(|e| {
        AppError::Validation(if (e.is_connect() || e.is_timeout()) && is_local(base) {
            OLLAMA_UNREACHABLE.into()
        } else if e.is_connect() || e.is_timeout() {
            remote_unreachable(&url)
        } else {
            format!("Couldn't reach Ollama at {base}: {e}")
        })
    })?;
    let body: Value = resp.json().await.map_err(|_| {
        AppError::Validation(format!(
            "{base} answered, but not like Ollama does. Check the address."
        ))
    })?;
    Ok(parse_tags(&body))
}

fn is_local(base: &str) -> bool {
    ["//localhost", "//127.0.0.1", "//[::1]"]
        .iter()
        .any(|h| base.contains(h))
}

fn parse_tags(body: &Value) -> Vec<OllamaModel> {
    let mut out: Vec<OllamaModel> = body["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            Some(OllamaModel {
                name: m["name"].as_str()?.to_string(),
                size: m["size"].as_u64().unwrap_or(0),
            })
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

pub async fn send(p: Provider, req: Request, model: &str) -> AppResult<Reply> {
    // Long transcripts plus thinking can take a while.
    send_timeout(p, req, model, std::time::Duration::from_secs(600)).await
}

pub async fn send_timeout(
    p: Provider,
    req: Request,
    model: &str,
    timeout: std::time::Duration,
) -> AppResult<Reply> {
    let client = reqwest::Client::builder()
        .timeout(timeout)
        .build()
        .map_err(|e| AppError::Validation(e.to_string()))?;
    let mut attempt = 0;
    loop {
        let mut rb = client.post(&req.url).json(&req.body);
        for (k, v) in &req.headers {
            rb = rb.header(*k, v);
        }
        let resp = rb.send().await.map_err(|e| {
            AppError::Validation(if p == Provider::Ollama && e.is_connect() {
                OLLAMA_UNREACHABLE.into()
            } else if p == Provider::OllamaRemote && (e.is_connect() || e.is_timeout()) {
                remote_unreachable(&req.url)
            } else {
                format!("Couldn't reach {}: {e}", p.label())
            })
        })?;
        let status = resp.status().as_u16();
        // One retry for transient overload.
        if (status == 429 || status == 529 || status >= 500) && attempt == 0 {
            attempt += 1;
            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
            continue;
        }
        let body: Value = resp.json().await.unwrap_or(Value::Null);
        return parse_response(p, status, &body, model);
    }
}

pub fn set_api_key(p: Provider, key: &str) -> AppResult<()> {
    crate::settings::keychain_set(p.keychain_user(), key.trim())
}

pub fn api_key(p: Provider) -> AppResult<Option<String>> {
    if !p.is_cloud() {
        return Ok(Some(String::new()));
    }
    crate::settings::keychain_get(p.keychain_user())
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    use super::*;
    use crate::report::minutes::sample;

    #[test]
    fn prompt_includes_items_and_transcript() {
        let p = build_prompt(DEFAULT_TEMPLATE, &sample(), Some("[00:03] Let's start."));
        assert!(p.contains("Meeting: Engineering sync (Acme Logistics, Bi-Weekly Engineering)"));
        assert!(p.contains("Dana Whitfield (Customer)"));
        assert!(
            p.contains("- Upgrade during the Dec 12 window: Rollback plan approved by the CAB.")
        );
        assert!(p.contains("- ACME-0002 Book the maintenance window (new; owner Dana Whitfield; Open; due Nov 5, 2026)"));
        assert!(p.contains(
            "- ACME-0001 Upgrade firewall firmware (updated; In progress, 40%): Lab tested on 7.4.5"
        ));
        assert!(p.contains("[00:03] Let's start."));
        let no_t = build_prompt(DEFAULT_TEMPLATE, &sample(), None);
        assert!(no_t.contains("(No transcript."));
    }

    #[test]
    fn anthropic_request_shape() {
        let r = build_request(
            Provider::Anthropic,
            "https://api.anthropic.com",
            "claude-opus-5-5",
            "k",
            "sys",
            "hi",
        );
        assert_eq!(r.url, "https://api.anthropic.com/v1/messages");
        assert!(
            r.headers
                .contains(&("anthropic-version", "2026-10-21".into()))
        );
        assert!(r.headers.contains(&("x-api-key", "k".into())));
        assert_eq!(r.body["model"], "claude-opus-5-5");
        assert_eq!(r.body["fallbacks"], "default");
        assert_eq!(r.body["output_config"]["effort"], "medium");
        assert!(r.body.get("temperature").is_none());
    }

    #[test]
    fn parses_each_provider() {
        let a = json!({"model": "claude-opus-5-5", "stop_reason": "end_turn",
            "content": [{"type": "thinking", "thinking": ""}, {"type": "text", "text": "Summary."}]});
        assert_eq!(
            parse_response(Provider::Anthropic, 200, &a, "x").unwrap(),
            Reply {
                text: "Summary.".into(),
                model: "claude-opus-5-5".into()
            }
        );
        let refused = json!({"stop_reason": "refusal", "content": []});
        assert!(
            parse_response(Provider::Anthropic, 200, &refused, "x")
                .unwrap_err()
                .to_string()
                .contains("declined")
        );
        let o = json!({"model": "m", "choices": [{"message": {"content": " Hi "}}]});
        assert_eq!(
            parse_response(Provider::OpenAI, 200, &o, "m").unwrap().text,
            "Hi"
        );
        let g = json!({"candidates": [{"content": {"parts": [{"text": "A"}, {"text": "B"}]}}]});
        assert_eq!(
            parse_response(Provider::Gemini, 200, &g, "gm").unwrap(),
            Reply {
                text: "AB".into(),
                model: "gm".into()
            }
        );
        let l = json!({"model": "llama", "message": {"content": "Local."}});
        assert_eq!(
            parse_response(Provider::Ollama, 200, &l, "llama")
                .unwrap()
                .text,
            "Local."
        );
    }

    #[test]
    fn readable_errors() {
        let e = json!({"type": "error", "error": {"type": "authentication_error", "message": "invalid x-api-key"}});
        let msg = parse_response(Provider::Anthropic, 401, &e, "m")
            .unwrap_err()
            .to_string();
        assert!(
            msg.contains("rejected the API key") && msg.contains("invalid x-api-key"),
            "{msg}"
        );
        let ol = parse_response(
            Provider::Ollama,
            404,
            &json!({"error": "model not found"}),
            "llama3",
        )
        .unwrap_err()
        .to_string();
        assert!(ol.contains("ollama pull llama3"), "{ol}");
        assert!(parse_response(Provider::OpenAI, 200, &json!({}), "m").is_err());
    }

    #[test]
    fn model_must_be_set() {
        let s = AiSettings::default();
        assert_eq!(
            model_for(Provider::Anthropic, &s).unwrap(),
            DEFAULT_ANTHROPIC_MODEL
        );
        assert!(model_for(Provider::OpenAI, &s).is_err());
    }

    /// Serves one HTTP request with a canned JSON reply; returns what it got.
    fn fake_api(reply: &'static str) -> (String, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let h = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut head = String::new();
            let mut len = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line.to_ascii_lowercase().starts_with("content-length:") {
                    len = line[15..].trim().parse().unwrap();
                }
                head.push_str(&line);
                if line == "\r\n" {
                    break;
                }
            }
            let mut body = vec![0; len];
            reader.read_exact(&mut body).unwrap();
            let mut out = stream;
            write!(out, "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}", reply.len()).unwrap();
            head + &String::from_utf8(body).unwrap()
        });
        (base, h)
    }

    #[tokio::test]
    async fn sends_to_anthropic_over_http() {
        let (base, server) = fake_api(
            r#"{"model":"claude-opus-5-5","stop_reason":"end_turn","content":[{"type":"text","text":"Agreed on Dec 12."}]}"#,
        );
        let req = build_request(
            Provider::Anthropic,
            &base,
            "claude-opus-5-5",
            "sk-test",
            SYSTEM,
            "Summarize",
        );
        let reply = send(Provider::Anthropic, req, "claude-opus-5-5")
            .await
            .unwrap();
        assert_eq!(reply.text, "Agreed on Dec 12.");
        let got = server.join().unwrap();
        assert!(got.starts_with("POST /v1/messages"));
        assert!(got.contains("x-api-key: sk-test"));
        assert!(got.contains("anthropic-beta: server-side-fallback-2026-07-01"));
        assert!(got.contains("\"fallbacks\":\"default\""));
    }

    #[test]
    fn parses_ollama_tags() {
        let body = json!({"models": [
            {"name": "zeta:7b", "size": 4_000_000_000u64},
            {"name": "alpha:latest", "size": 2_000_000_000u64},
            {"size": 1}
        ]});
        let names: Vec<String> = parse_tags(&body).into_iter().map(|m| m.name).collect();
        assert_eq!(names, ["alpha:latest", "zeta:7b"]);
        assert!(parse_tags(&json!({})).is_empty());
    }

    fn azure(endpoint: &str, deployment: &str) -> AiSettings {
        AiSettings {
            azure_endpoint: endpoint.into(),
            azure_deployment: deployment.into(),
            ..AiSettings::default()
        }
    }

    #[test]
    fn azure_needs_a_secure_endpoint_and_a_deployment() {
        let msg = |s: &AiSettings| model_for(Provider::AzureOpenAI, s).unwrap_err().to_string();
        assert!(msg(&azure("", "fm")).contains("endpoint"));
        assert!(msg(&azure("https://co.openai.azure.com", "")).contains("deployment"));
        // The key must never travel in the clear.
        assert!(msg(&azure("http://co.openai.azure.com", "fm")).contains("https://"));
        assert_eq!(
            model_for(
                Provider::AzureOpenAI,
                &azure("https://co.openai.azure.com", " fm ")
            )
            .unwrap(),
            "fm"
        );
    }

    #[test]
    fn azure_endpoint_tolerates_a_pasted_api_path() {
        for pasted in [
            "https://co.openai.azure.com",
            " https://co.openai.azure.com/ ",
            "https://co.openai.azure.com/openai",
            "https://co.openai.azure.com/openai/v1/",
        ] {
            assert_eq!(
                default_base(Provider::AzureOpenAI, &azure(pasted, "fm")),
                "https://co.openai.azure.com"
            );
        }
    }

    #[test]
    fn azure_errors_are_explained() {
        let err = |status, body: Value| {
            parse_response(Provider::AzureOpenAI, status, &body, "fm")
                .unwrap_err()
                .to_string()
        };
        assert!(err(404, json!({})).contains("no deployment named fm"));
        assert!(err(401, json!({})).contains("rejected the API key"));
        let filtered = json!({"error": {"code": "content_filter", "message": "x"}});
        assert!(err(400, filtered).contains("content filter"));
        let stopped = json!({"choices": [{"finish_reason": "content_filter", "message": {}}]});
        assert!(err(200, stopped).contains("content filter"));
    }

    #[tokio::test]
    async fn sends_to_azure_with_the_key_header_and_deployment() {
        let (base, seen) = fake_api(
            r#"{"model":"gpt-5","choices":[{"finish_reason":"stop","message":{"content":"Azure summary"}}]}"#,
        );
        let settings = azure(&format!("{base}/openai/v1/"), "cadenze");
        let model = model_for(Provider::AzureOpenAI, &settings).unwrap();
        let req = build_request(
            Provider::AzureOpenAI,
            &default_base(Provider::AzureOpenAI, &settings),
            &model,
            "azure-test-key",
            "system",
            "prompt",
        );
        let reply = send(Provider::AzureOpenAI, req, &model).await.unwrap();
        assert_eq!(reply.text, "Azure summary");
        let request = seen.join().unwrap();
        let lower = request.to_lowercase();
        assert!(
            request.starts_with("POST /openai/v1/chat/completions "),
            "{request}"
        );
        assert!(lower.contains("api-key: azure-test-key"), "{request}");
        assert!(!lower.contains("authorization:"), "{request}");
        assert!(request.contains(r#""model":"cadenze""#), "{request}");
    }

    #[tokio::test]
    async fn ollama_not_running_says_so() {
        // Nothing listens on this port.
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        drop(l);
        let err = ollama_models(&base).await.unwrap_err().to_string();
        assert!(err.contains("isn't installed or isn't running"), "{err}");
    }

    #[test]
    fn the_remote_ollama_has_its_own_address_model_and_name() {
        let s = AiSettings {
            ollama_remote_name: "Home server".into(),
            ollama_remote_url: " http://home-server:11434/ ".into(),
            ollama_remote_model: "qwen3:30b".into(),
            ..AiSettings::default()
        };
        assert!(Provider::OllamaRemote.is_ollama() && !Provider::OllamaRemote.is_cloud());
        assert_eq!(
            default_base(Provider::OllamaRemote, &s),
            "http://home-server:11434"
        );
        assert_eq!(model_for(Provider::OllamaRemote, &s).unwrap(), "qwen3:30b");
        assert_eq!(
            display_name(Provider::OllamaRemote, &s),
            "Ollama on Home server"
        );
        assert_eq!(display_name(Provider::Ollama, &s), "Ollama");
        let req = build_request(
            Provider::OllamaRemote,
            "http://home-server:11434",
            "qwen3:30b",
            "",
            "sys",
            "hi",
        );
        assert_eq!(req.url, "http://home-server:11434/api/chat");
        // No address yet: it says so.
        let unset = AiSettings::default();
        assert!(
            model_for(Provider::OllamaRemote, &unset)
                .unwrap_err()
                .to_string()
                .contains("address")
        );
        // The default name, and a blank one.
        assert_eq!(
            display_name(Provider::OllamaRemote, &unset),
            "Ollama on Home server"
        );
        let blank = AiSettings {
            ollama_remote_name: "  ".into(),
            ..AiSettings::default()
        };
        assert_eq!(
            display_name(Provider::OllamaRemote, &blank),
            "Ollama on remote"
        );
        assert_eq!(
            api_key(Provider::OllamaRemote).unwrap().as_deref(),
            Some("")
        );
    }

    #[test]
    fn an_unreachable_remote_points_at_the_network() {
        let msg = remote_unreachable("http://100.64.0.7:11434/api/chat");
        assert!(
            msg.contains("100.64.0.7:11434") && msg.contains("Tailscale"),
            "{msg}"
        );
        assert!(is_local("http://localhost:11434") && !is_local("http://home-server:11434"));
    }
}
