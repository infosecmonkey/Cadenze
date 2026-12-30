//! Asking a question in Chat (docs/design/meeting-chat.md, phase 2): search
//! finds the passages, a model reads only those and answers with numbered
//! citations, and citations that point at nothing are dropped.
//!
//! The steps are pure functions (tested) plus [`prepare`] and [`ask`], which
//! search and call the model. Nothing is stored: questions and answers live
//! only in the open panel.

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::SqlitePool;

use crate::ai::{self, Provider};
use crate::error::{AppError, AppResult};
use crate::help::{self, HelpHit};
use crate::search::{self, Hit, Scope};
use crate::settings::Settings;

/// Passages from meetings, and from the manual, given to the model at most.
const MEETING_PASSAGES: i64 = 9;
const PASSAGES: i64 = 12;
/// A passage longer than this is cut (transcript chunks are well under it).
const PASSAGE_CHARS: usize = 1500;
/// Earlier questions and answers included for follow-ups.
const HISTORY_TURNS: usize = 3;
/// Search words a model may add.
const MAX_TERMS: usize = 12;

pub const NOT_FOUND: &str = "Not found in these meetings.";

pub const SYSTEM: &str = "You answer questions about a user's customer meetings, and about the \
    Cadenze app they use to run them, using only the numbered passages you are given. You are \
    accurate and brief, and you never guess.";

/// Placeholders: {question} {passages} {conversation} {today}
pub const DEFAULT_TEMPLATE: &str = "Answer the question using only the numbered passages below. \
They come from my customer meetings (tasks, updates, next steps, notes, decisions, AI summaries \
and transcripts) and from the Cadenze user manual.

- Answer in a few sentences or a short list.
- After each fact, cite the passages it comes from by number, like [2] or [1][3].
- When the answer is a number or a name, quote the words that were used.
- If passages disagree, say so, and give the newest with its date.
- If the passages don't answer the question, reply only: Not found in these meetings.
- Today is {today}.

{conversation}Question: {question}

Passages:

{passages}";

const EXPAND_SYSTEM: &str = "You turn questions into search words. Reply with the words only.";

const EXPAND_PROMPT: &str = "I search my customer meeting notes and transcripts by keyword. \
Give search words for finding the answer to the question below: its key words, plus synonyms, \
related terms, product names and other spellings someone might have used. Reply with one line \
of at most 12 words separated by spaces, and nothing else.

{conversation}Question: {question}";

/// An earlier question and its answer, for follow-ups.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Turn {
    pub question: String,
    pub answer: String,
}

/// A numbered passage given to the model: from a meeting, or the manual.
#[derive(Debug, Clone, Serialize)]
pub struct Source {
    pub n: usize,
    pub hit: Option<Hit>,
    pub help: Option<HelpHit>,
}

/// What would be sent, so it can be shown first.
#[derive(Debug, Clone, Serialize)]
pub struct Prepared {
    pub prompt: String,
    pub terms: Vec<String>,
    pub sources: Vec<Source>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Answer {
    /// With citations checked: only numbers of passages that exist.
    pub text: String,
    pub not_found: bool,
    /// Every passage the model saw.
    pub sources: Vec<Source>,
    /// The numbers the answer cites, in order.
    pub cited: Vec<usize>,
    pub terms: Vec<String>,
    /// e.g. "Ollama (llama3.2:3b)"
    pub model: String,
}

const STOPWORDS: &[&str] = &[
    "a", "about", "after", "all", "am", "an", "and", "any", "are", "as", "at", "be", "been",
    "before", "but", "by", "can", "could", "did", "do", "does", "doing", "for", "from", "get",
    "got", "had", "has", "have", "he", "her", "him", "his", "how", "i", "if", "in", "into", "is",
    "it", "its", "just", "many", "me", "much", "my", "of", "on", "or", "our", "out", "said", "say",
    "says", "she", "should", "so", "some", "tell", "than", "that", "the", "their", "them", "then",
    "there", "these", "they", "this", "those", "to", "told", "up", "us", "was", "we", "were",
    "what", "when", "where", "which", "who", "whom", "why", "will", "with", "would", "you", "your",
];

/// The words worth searching for in `text`, lower-cased, in order, once each.
pub fn keywords(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in text.split(|c: char| c.is_whitespace() || c == ',' || c == ';') {
        let w = raw
            .trim_matches(|c: char| !c.is_alphanumeric())
            .to_lowercase();
        let w = w.strip_suffix("'s").unwrap_or(&w).to_string();
        if w.is_empty() || STOPWORDS.contains(&w.as_str()) {
            continue;
        }
        if w.chars().count() < 2 && !w.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        if !out.contains(&w) {
            out.push(w);
        }
    }
    out
}

/// The search words in a model's reply: its first line that has any.
pub fn parse_terms(reply: &str) -> Vec<String> {
    reply
        .lines()
        .map(|l| l.trim().trim_start_matches(['-', '*', '•']))
        .map(keywords)
        .find(|k| !k.is_empty())
        .map(|mut k| {
            k.truncate(MAX_TERMS);
            k
        })
        .unwrap_or_default()
}

/// The question's own words first, then the model's, as one any-word query.
pub fn search_query(question: &str, terms: &[String]) -> Option<String> {
    let mut words = keywords(question);
    for t in terms {
        if !words.contains(t) {
            words.push(t.clone());
        }
    }
    search::fts_query(&words.join(" "), true)
}

fn conversation(history: &[Turn]) -> String {
    let recent = &history[history.len().saturating_sub(HISTORY_TURNS)..];
    if recent.is_empty() {
        return String::new();
    }
    let mut s = String::from("Earlier in this conversation:\n");
    for t in recent {
        s.push_str(&format!(
            "Q: {}\nA: {}\n",
            t.question.trim(),
            t.answer.trim()
        ));
    }
    s.push('\n');
    s
}

/// 65 → "01:05", 3725 → "1:02:05", as transcripts show times.
fn clock(s: i64) -> String {
    let (h, m, s) = (s / 3600, s % 3600 / 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

fn day(iso: &str) -> String {
    DateTime::parse_from_rfc3339(iso)
        .map(|d| d.with_timezone(&Local).format("%b %-d, %Y").to_string())
        .unwrap_or_else(|_| iso.chars().take(10).collect())
}

fn cut(text: &str) -> String {
    let t = text.trim();
    match t.char_indices().nth(PASSAGE_CHARS) {
        Some((i, _)) => format!("{}…", &t[..i]),
        None => t.to_string(),
    }
}

/// "[3] Transcript at 12:05 · Oct 15, 2026 meeting · Acme Logistics, QBR:" and the text.
pub fn passage(s: &Source) -> String {
    if let Some(h) = &s.help {
        return format!(
            "[{}] Cadenze manual, {} › {}:\n{}",
            s.n,
            h.page_title,
            h.heading,
            cut(&h.body)
        );
    }
    let Some(h) = &s.hit else {
        return String::new();
    };
    let what = match h.kind.as_str() {
        "task" => format!("Task {}", h.task_key.as_deref().unwrap_or("")),
        "step" => format!(
            "Next step on task {} ({})",
            h.task_key.as_deref().unwrap_or(""),
            h.task_title.as_deref().unwrap_or("")
        ),
        "update" => format!(
            "Update on task {} ({})",
            h.task_key.as_deref().unwrap_or(""),
            h.task_title.as_deref().unwrap_or("")
        ),
        "note" => "Note".into(),
        "decision" => "Decision".into(),
        "summary" => "AI summary".into(),
        "transcript" => match h.at_s {
            Some(at) => format!("Transcript at {}", clock(at)),
            None => "Transcript".into(),
        },
        other => other.to_string(),
    };
    let when = h
        .meeting_at
        .as_deref()
        .map(|at| format!(" · {} meeting", day(at)))
        .unwrap_or_default();
    let series = if h.one_off {
        "one-off meeting".to_string()
    } else {
        h.series_name.clone()
    };
    format!(
        "[{}] {what}{when} · {}, {series}:\n{}",
        s.n,
        h.customer_name,
        cut(&h.body)
    )
}

pub fn build_prompt(
    template: &str,
    question: &str,
    history: &[Turn],
    sources: &[Source],
) -> String {
    let passages = if sources.is_empty() {
        "(none found)".to_string()
    } else {
        sources.iter().map(passage).collect::<Vec<_>>().join("\n\n")
    };
    template
        .replace("{today}", &Local::now().format("%b %-d, %Y").to_string())
        .replace("{conversation}", &conversation(history))
        .replace("{question}", question.trim())
        .replace("{passages}", &passages)
}

/// Keeps only citations of passages 1..=count, as `[n]`, and lists them in
/// the order first cited. `[2, 9]` with 5 passages becomes `[2]`.
pub fn check_citations(text: &str, count: usize) -> (String, Vec<usize>) {
    let mut out = String::with_capacity(text.len());
    let mut cited = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let close = after.find(']');
        let inner = close.map(|c| &after[..c]);
        let nums: Option<Vec<usize>> = inner.and_then(|i| {
            let parts: Vec<&str> = i.split([',', ';']).map(str::trim).collect();
            let all_numbers = !i.trim().is_empty()
                && parts
                    .iter()
                    .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()));
            all_numbers.then(|| parts.iter().filter_map(|p| p.parse().ok()).collect())
        });
        match (nums, close) {
            (Some(nums), Some(c)) => {
                for n in nums.into_iter().filter(|n| (1..=count).contains(n)) {
                    out.push_str(&format!("[{n}]"));
                    if !cited.contains(&n) {
                        cited.push(n);
                    }
                }
                rest = &after[c + 1..];
            }
            _ => {
                out.push('[');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    // A dropped citation leaves "word ." behind.
    let tidy = out.replace(" .", ".").replace(" ,", ",").replace("  ", " ");
    (tidy.trim().to_string(), cited)
}

pub fn is_not_found(text: &str) -> bool {
    text.trim()
        .trim_end_matches('.')
        .eq_ignore_ascii_case(NOT_FOUND.trim_end_matches('.'))
}

/// The passages for a question: meetings in scope, then the manual.
pub async fn gather(
    pool: &SqlitePool,
    question: &str,
    terms: &[String],
    scope: &Scope,
) -> AppResult<Vec<Source>> {
    search::refresh(pool).await?;
    let Some(fts) = search_query(question, terms) else {
        return Ok(vec![]);
    };
    let hits = search::run(pool, &fts, scope, &[], MEETING_PASSAGES).await?;
    let room = (PASSAGES - hits.len() as i64).min(6);
    let manual = help::search(pool, &fts, room).await?;
    let mut n = 0;
    let mut next = || {
        n += 1;
        n
    };
    let mut out: Vec<Source> = hits
        .into_iter()
        .map(|h| Source {
            n: next(),
            hit: Some(h),
            help: None,
        })
        .collect();
    out.extend(manual.into_iter().map(|h| Source {
        n: next(),
        hit: None,
        help: Some(h),
    }));
    Ok(out)
}

fn template(settings: &Settings) -> &str {
    match settings.ai.ask_template.trim() {
        "" => DEFAULT_TEMPLATE,
        _ => &settings.ai.ask_template,
    }
}

/// A request tuned for short, factual answers.
fn request(
    p: Provider,
    settings: &Settings,
    model: &str,
    system: &str,
    prompt: &str,
) -> AppResult<ai::Request> {
    let key = ai::api_key(p)?.ok_or_else(|| {
        AppError::Validation(format!(
            "Add your {} API key in Settings → AI first",
            p.label()
        ))
    })?;
    let base = ai::default_base(p, &settings.ai);
    let mut req = ai::build_request(p, &base, model, &key, system, prompt);
    match p {
        Provider::Ollama | Provider::OllamaRemote => {
            req.body["options"] = json!({"temperature": 0.1});
        }
        Provider::Anthropic => {
            req.body["max_tokens"] = json!(4000);
            req.body["output_config"] = json!({"effort": "low"});
        }
        _ => {}
    }
    Ok(req)
}

/// Search words from a model. A local or private model is used for this
/// even when the answer comes from a cloud provider, so the question alone
/// never goes to the cloud first; with none, the question's own words are used.
async fn expand(
    settings: &Settings,
    provider: Provider,
    question: &str,
    history: &[Turn],
) -> Vec<String> {
    let p = if provider.is_ollama() {
        provider
    } else {
        Provider::Ollama
    };
    let Ok(model) = crate::media::resolve_model(p, settings).await else {
        return vec![];
    };
    let prompt = EXPAND_PROMPT
        .replace("{conversation}", &conversation(history))
        .replace("{question}", question.trim());
    let Ok(req) = request(p, settings, &model, EXPAND_SYSTEM, &prompt) else {
        return vec![];
    };
    match ai::send_timeout(p, req, &model, std::time::Duration::from_secs(45)).await {
        Ok(reply) => parse_terms(&reply.text),
        Err(_) => vec![],
    }
}

/// Finds the passages and builds the prompt, without sending it. `terms`
/// from an earlier [`prepare`] are reused, so what was shown is what's sent.
pub async fn prepare(
    pool: &SqlitePool,
    settings: &Settings,
    provider: Provider,
    question: &str,
    scope: &Scope,
    history: &[Turn],
    terms: Option<Vec<String>>,
) -> AppResult<Prepared> {
    if question.trim().is_empty() {
        return Err(AppError::Validation("Type a question first".into()));
    }
    let terms = match terms {
        Some(t) => t,
        None => expand(settings, provider, question, history).await,
    };
    let sources = gather(pool, question, &terms, scope).await?;
    Ok(Prepared {
        prompt: build_prompt(template(settings), question, history, &sources),
        terms,
        sources,
    })
}

pub async fn ask(
    pool: &SqlitePool,
    settings: &Settings,
    provider: Provider,
    question: &str,
    scope: &Scope,
    history: &[Turn],
    terms: Option<Vec<String>>,
) -> AppResult<Answer> {
    let model = crate::media::resolve_model(provider, settings).await?;
    let prep = prepare(pool, settings, provider, question, scope, history, terms).await?;
    let label = |m: &str| format!("{} ({m})", ai::display_name(provider, &settings.ai));
    if prep.sources.is_empty() {
        return Ok(Answer {
            text: NOT_FOUND.into(),
            not_found: true,
            sources: vec![],
            cited: vec![],
            terms: prep.terms,
            model: label(&model),
        });
    }
    let req = request(provider, settings, &model, SYSTEM, &prep.prompt)?;
    let reply = ai::send(provider, req, &model).await?;
    let (text, cited) = check_citations(&reply.text, prep.sources.len());
    Ok(Answer {
        not_found: is_not_found(&text),
        text,
        sources: prep.sources,
        cited,
        terms: prep.terms,
        model: label(&reply.model),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{fixtures, meeting, note};
    use crate::search::ScopeKind;

    #[test]
    fn keywords_drop_filler_and_keep_numbers_and_keys() {
        assert_eq!(
            keywords("How many devices did they say they had?"),
            ["devices"]
        );
        assert_eq!(
            keywords("What's ACME-0042's status, in Q4?"),
            ["acme-0042", "status", "q4"]
        );
        assert_eq!(keywords("the 3 sites"), ["3", "sites"]);
    }

    #[test]
    fn terms_come_from_the_first_line_with_words() {
        assert_eq!(
            parse_terms("\nfirewalls, FortiGates OR units appliances\nignored"),
            ["firewalls", "fortigates", "units", "appliances"]
        );
        assert_eq!(
            parse_terms("- aa bb cc dd ee ff gg hh ii jj kk ll mm nn").len(),
            MAX_TERMS
        );
        assert!(parse_terms("").is_empty());
    }

    #[test]
    fn the_query_is_any_of_the_question_and_model_words() {
        let q = search_query("How many devices?", &["devices".into(), "firewalls".into()]).unwrap();
        assert_eq!(q, "\"devices\"* OR \"firewalls\"*");
        assert!(search_query("how many?", &[]).is_none());
    }

    #[test]
    fn citations_to_missing_passages_are_dropped() {
        let (t, c) = check_citations("They have 340 [2]. Twelve sites [1, 9]. Maybe [7].", 3);
        assert_eq!(t, "They have 340 [2]. Twelve sites [1]. Maybe.");
        assert_eq!(c, [2, 1]);
        let (t, c) = check_citations("A list [x] and [3][3] and [", 3);
        assert_eq!(t, "A list [x] and [3][3] and [");
        assert_eq!(c, [3]);
    }

    #[test]
    fn not_found_is_recognised() {
        assert!(is_not_found("Not found in these meetings."));
        assert!(is_not_found(" not found in these meetings "));
        assert!(!is_not_found("Not found in these meetings, but [1] says…"));
    }

    #[tokio::test]
    async fn the_prompt_holds_only_the_passages_found_and_the_conversation() {
        let pool = crate::db::test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let s = fixtures::series(&pool, &acme.id, "Quarterly Business Review").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;
        note::create(
            &pool,
            &m.id,
            "They run 340 FortiGates across twelve sites".into(),
        )
        .await
        .unwrap();
        note::create(&pool, &m.id, "Lunch was pizza".into())
            .await
            .unwrap();
        meeting::set_transcript(
            &pool,
            &m.id,
            Some("[12:05] Speaker 2: We have about 340 firewalls in total.".into()),
        )
        .await
        .unwrap();
        let scope = Scope {
            kind: ScopeKind::Series,
            id: Some(s.id.clone()),
        };

        let terms = vec!["fortigates".to_string(), "firewalls".to_string()];
        let sources = gather(&pool, "How many devices do they have?", &terms, &scope)
            .await
            .unwrap();
        let kinds: Vec<&str> = sources
            .iter()
            .filter_map(|s| s.hit.as_ref().map(|h| h.kind.as_str()))
            .collect();
        assert!(
            kinds.contains(&"note") && kinds.contains(&"transcript"),
            "{kinds:?}"
        );
        assert_eq!(
            sources.iter().map(|s| s.n).collect::<Vec<_>>(),
            (1..=sources.len()).collect::<Vec<_>>()
        );

        let history = [Turn {
            question: "Who owns the upgrade?".into(),
            answer: "Dana [1].".into(),
        }];
        let prompt = build_prompt(DEFAULT_TEMPLATE, "How many devices?", &history, &sources);
        assert!(prompt.contains("340 FortiGates"));
        assert!(prompt.contains("Transcript at 12:05"));
        assert!(prompt.contains("Acme Logistics, Quarterly Business Review"));
        assert!(prompt.contains("Q: Who owns the upgrade?\nA: Dana [1]."));
        assert!(!prompt.contains("pizza"));
        assert!(!prompt.contains("{"));

        // Another series isn't searched.
        let other = fixtures::series(&pool, &acme.id, "Bi-Weekly Engineering").await;
        let none = gather(
            &pool,
            "fortigates",
            &[],
            &Scope {
                kind: ScopeKind::Series,
                id: Some(other.id),
            },
        )
        .await
        .unwrap();
        assert!(none.iter().all(|s| s.hit.is_none()));
    }

    #[tokio::test]
    async fn app_questions_find_the_manual() {
        let pool = crate::db::test_pool().await;
        let scope = Scope {
            kind: ScopeKind::All,
            id: None,
        };
        let sources = gather(&pool, "How do I resend the minutes?", &[], &scope)
            .await
            .unwrap();
        let first = sources[0].help.as_ref().expect("a manual section");
        assert_eq!(first.page, "minutes-and-sending");
        assert!(passage(&sources[0]).starts_with("[1] Cadenze manual, Minutes and sending › "));
    }

    /// A stand-in Ollama that answers each request in turn and keeps what it was sent.
    fn ollama(
        replies: Vec<&'static str>,
    ) -> (String, std::thread::JoinHandle<Vec<serde_json::Value>>) {
        use std::io::{BufRead, BufReader, Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let h = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for content in replies {
                let (stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut len = 0;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line.to_ascii_lowercase().starts_with("content-length:") {
                        len = line[15..].trim().parse().unwrap();
                    }
                    if line == "\r\n" {
                        break;
                    }
                }
                let mut body = vec![0; len];
                reader.read_exact(&mut body).unwrap();
                let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
                let reply = json!({"model": body["model"], "message": {"role": "assistant", "content": content}}).to_string();
                seen.push(body);
                let mut out = stream;
                write!(out, "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}", reply.len()).unwrap();
            }
            seen
        });
        (base, h)
    }

    #[tokio::test]
    async fn ask_expands_the_question_answers_from_the_passages_and_checks_citations() {
        let pool = crate::db::test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let s = fixtures::series(&pool, &acme.id, "Quarterly Business Review").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;
        note::create(
            &pool,
            &m.id,
            "They run 340 FortiGates across twelve sites".into(),
        )
        .await
        .unwrap();
        let (base, server) = ollama(vec![
            "fortigates firewalls appliances",
            "They run \"340 FortiGates\" [1][4].",
        ]);
        let mut settings = Settings::default();
        settings.ai.ollama_url = base;
        settings.ai.ollama_model = "llama-test".into();
        let scope = Scope {
            kind: ScopeKind::Customer,
            id: Some(acme.id.clone()),
        };

        let a = ask(
            &pool,
            &settings,
            Provider::Ollama,
            "How many devices do they have?",
            &scope,
            &[],
            None,
        )
        .await
        .unwrap();
        assert_eq!(a.terms, ["fortigates", "firewalls", "appliances"]);
        assert_eq!(a.text, "They run \"340 FortiGates\" [1].");
        assert_eq!(a.cited, [1]);
        assert!(!a.not_found);
        assert_eq!(a.model, "Ollama (llama-test)");
        assert_eq!(a.sources[0].hit.as_ref().unwrap().kind, "note");

        let sent = server.join().unwrap();
        assert_eq!(sent.len(), 2);
        let answer_prompt = sent[1]["messages"][1]["content"].as_str().unwrap();
        assert!(answer_prompt.contains("[1] Note · "));
        assert!(answer_prompt.contains("340 FortiGates"));
        assert_eq!(sent[1]["options"]["temperature"], 0.1);

        // Terms from a preview are reused, so nothing is asked twice.
        let (base, server) = ollama(vec!["Not found in these meetings."]);
        settings.ai.ollama_url = base;
        let a = ask(
            &pool,
            &settings,
            Provider::Ollama,
            "fortigates?",
            &scope,
            &[],
            Some(vec![]),
        )
        .await
        .unwrap();
        assert!(a.not_found);
        assert_eq!(server.join().unwrap().len(), 1);
    }
}
