//! Search inside meetings: tasks, updates, notes, decisions, AI summaries and
//! transcripts (docs/design/meeting-chat.md). The index (`search_doc` and its
//! FTS5 table `search_fts`, migration 0019) is local to this device and kept
//! current by triggers; transcripts are split into chunks here, by
//! [`refresh`], before each search.

use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};

use crate::error::AppResult;
use crate::help::{self, HelpHit};
use crate::speakers;

/// Results shown for one search.
pub const LIMIT: i64 = 30;
/// A transcript chunk ends after this many seconds or words.
const CHUNK_SECONDS: i64 = 60;
const CHUNK_WORDS: usize = 150;
/// Meetings re-chunked per pass of [`refresh`].
const REFRESH_BATCH: i64 = 50;

/// Marks around matching words in [`Hit::snippet`]: start and end.
pub const MARK_START: char = '\u{1}';
pub const MARK_END: char = '\u{2}';

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScopeKind {
    Meeting,
    Series,
    Customer,
    All,
}

/// Where to look: one meeting, series or customer (by id), or everywhere.
#[derive(Debug, Clone, Deserialize)]
pub struct Scope {
    pub kind: ScopeKind,
    #[serde(default)]
    pub id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, FromRow)]
pub struct Hit {
    /// task | step | update | note | decision | summary | transcript
    pub kind: String,
    pub row_id: String,
    pub meeting_id: Option<String>,
    pub meeting_title: Option<String>,
    pub meeting_at: Option<String>,
    pub task_id: Option<String>,
    pub task_key: Option<String>,
    pub task_title: Option<String>,
    pub series_id: String,
    pub series_name: String,
    pub one_off: bool,
    pub customer_id: String,
    pub customer_name: String,
    /// A transcript chunk's start, in seconds.
    pub at_s: Option<i64>,
    /// The matching words, between [`MARK_START`] and [`MARK_END`].
    pub snippet: String,
    /// The whole passage, for a model to read; not sent to the screen.
    #[serde(skip)]
    pub body: String,
}

/// A meeting in scope with a recording but no transcript yet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, FromRow)]
pub struct Untranscribed {
    pub meeting_id: String,
    pub title: String,
    pub scheduled_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Results {
    pub hits: Vec<Hit>,
    /// No passage had every word, so these have some of them.
    pub loose: bool,
    pub untranscribed: Vec<Untranscribed>,
    /// Manual sections that match, for questions about Cadenze itself.
    pub help: Vec<HelpHit>,
}

/// Manual sections shown with each search.
pub const HELP_LIMIT: i64 = 3;

/// Searches `scope` for `query`, in the given kinds (all when empty). The
/// kind `help` is the manual, which every scope includes.
pub async fn search(
    pool: &SqlitePool,
    query: &str,
    scope: &Scope,
    kinds: &[String],
    limit: i64,
) -> AppResult<Results> {
    refresh(pool).await?;
    let untranscribed = untranscribed(pool, scope).await?;
    let mut out = Results {
        hits: vec![],
        loose: false,
        untranscribed,
        help: vec![],
    };
    let Some(strict) = fts_query(query, false) else {
        return Ok(out);
    };
    let any = fts_query(query, true).filter(|q| *q != strict);
    let want_help = kinds.is_empty() || kinds.iter().any(|k| k == "help");
    let rows: Vec<String> = kinds.iter().filter(|k| *k != "help").cloned().collect();
    if kinds.is_empty() || !rows.is_empty() {
        out.hits = run(pool, &strict, scope, &rows, limit).await?;
        if out.hits.is_empty()
            && let Some(any) = &any
        {
            out.hits = run(pool, any, scope, &rows, limit).await?;
            out.loose = !out.hits.is_empty();
        }
    }
    if want_help {
        out.help = help::search(pool, &strict, HELP_LIMIT).await?;
        if out.help.is_empty()
            && let Some(any) = &any
        {
            out.help = help::search(pool, any, HELP_LIMIT).await?;
        }
    }
    Ok(out)
}

const SCOPE_SQL: &str = "CASE ?3
      WHEN 'meeting' THEN m.id = ?4
      WHEN 'series' THEN s.id = ?4
      WHEN 'customer' THEN c.id = ?4
      ELSE 1 END";

pub(crate) async fn run(
    pool: &SqlitePool,
    fts: &str,
    scope: &Scope,
    kinds: &[String],
    limit: i64,
) -> AppResult<Vec<Hit>> {
    let sql = format!(
        "SELECT d.kind, d.row_id, m.id AS meeting_id, m.title AS meeting_title,
                m.scheduled_at AS meeting_at, t.id AS task_id, t.task_key, t.title AS task_title,
                s.id AS series_id, s.name AS series_name, s.one_off, c.id AS customer_id,
                c.name AS customer_name, d.at_s,
                snippet(search_fts, 0, char(1), char(2), '…', 24) AS snippet, d.body
         FROM search_fts
         JOIN search_doc d ON d.docid = search_fts.rowid
         LEFT JOIN task t ON t.id = d.task_id
         -- A next step shows with the meeting its task came from.
         LEFT JOIN meeting m ON m.id = coalesce(d.meeting_id, CASE WHEN d.kind = 'step' THEN t.created_in_meeting_id END)
                            AND m.deleted_at IS NULL
         JOIN meeting_series s ON s.id = coalesce(t.series_id, m.series_id) AND s.deleted_at IS NULL
         JOIN customer c ON c.id = s.customer_id AND c.deleted_at IS NULL
         WHERE search_fts MATCH ?1
           AND (d.task_id IS NULL OR (t.deleted_at IS NULL AND t.merged_into_id IS NULL))
           AND (d.kind IN ('task', 'step') OR m.id IS NOT NULL)
           AND (?2 = '[]' OR d.kind IN (SELECT value FROM json_each(?2)))
           AND {SCOPE_SQL}
         ORDER BY bm25(search_fts), m.scheduled_at DESC
         LIMIT ?5"
    );
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(fts)
        .bind(serde_json::to_string(kinds).expect("serializable"))
        .bind(scope_name(scope.kind))
        .bind(scope.id.as_deref().unwrap_or(""))
        .bind(limit)
        .fetch_all(pool)
        .await?)
}

fn scope_name(kind: ScopeKind) -> &'static str {
    match kind {
        ScopeKind::Meeting => "meeting",
        ScopeKind::Series => "series",
        ScopeKind::Customer => "customer",
        ScopeKind::All => "all",
    }
}

async fn untranscribed(pool: &SqlitePool, scope: &Scope) -> AppResult<Vec<Untranscribed>> {
    Ok(sqlx::query_as(
        "SELECT m.id AS meeting_id, m.title, m.scheduled_at
         FROM meeting m
         JOIN meeting_series s ON s.id = m.series_id AND s.deleted_at IS NULL
         JOIN customer c ON c.id = s.customer_id AND c.deleted_at IS NULL
         WHERE m.deleted_at IS NULL AND m.audio_path IS NOT NULL
           AND trim(coalesce(m.transcript, '')) = ''
           AND CASE ?1 WHEN 'meeting' THEN m.id = ?2 WHEN 'series' THEN s.id = ?2
                       WHEN 'customer' THEN c.id = ?2 ELSE 1 END
         ORDER BY m.scheduled_at DESC LIMIT 10",
    )
    .bind(scope_name(scope.kind))
    .bind(scope.id.as_deref().unwrap_or(""))
    .fetch_all(pool)
    .await?)
}

/// Turns what was typed into an FTS5 query: every word must appear (or any,
/// with `any`), each matching as a prefix, so "device" finds "devices".
/// Words joined by punctuation, like "ACME-0042", match as a phrase. An
/// upper-case OR between words is kept. Nothing typed is passed through as
/// FTS5 syntax. None when there's nothing to search for.
pub fn fts_query(input: &str, any: bool) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    for word in input.split_whitespace() {
        if word == "OR" {
            if parts.last().is_some_and(|p| p != "OR") {
                parts.push("OR".into());
            }
            continue;
        }
        let tokens: Vec<&str> = word
            .split(|c: char| !c.is_alphanumeric())
            .filter(|t| !t.is_empty())
            .collect();
        if tokens.is_empty() {
            continue;
        }
        if any && parts.last().is_some_and(|p| p != "OR") {
            parts.push("OR".into());
        }
        parts.push(format!("\"{}\"*", tokens.join(" ")));
    }
    while parts.last().is_some_and(|p| p == "OR") {
        parts.pop();
    }
    (!parts.is_empty()).then(|| parts.join(" "))
}

/// Re-chunks the transcripts of meetings marked in `search_dirty`.
pub async fn refresh(pool: &SqlitePool) -> AppResult<usize> {
    let mut done = 0;
    loop {
        let ids: Vec<String> = sqlx::query_scalar("SELECT meeting_id FROM search_dirty LIMIT ?")
            .bind(REFRESH_BATCH)
            .fetch_all(pool)
            .await?;
        if ids.is_empty() {
            return Ok(done);
        }
        for id in ids {
            let mut tx = pool.begin().await?;
            // Writing first takes the write lock, so the transcript read next
            // is the latest; a change after this commit marks it again.
            sqlx::query("DELETE FROM search_dirty WHERE meeting_id = ?")
                .bind(&id)
                .execute(&mut *tx)
                .await?;
            sqlx::query("DELETE FROM search_doc WHERE row_id = ? AND kind = 'transcript'")
                .bind(&id)
                .execute(&mut *tx)
                .await?;
            let text: Option<Option<String>> =
                sqlx::query_scalar("SELECT transcript FROM meeting WHERE id = ?")
                    .bind(&id)
                    .fetch_optional(&mut *tx)
                    .await?;
            for c in chunks(text.flatten().as_deref().unwrap_or("")) {
                sqlx::query(
                    "INSERT INTO search_doc (kind, row_id, meeting_id, at_s, body)
                     VALUES ('transcript', ?1, ?1, ?2, ?3)",
                )
                .bind(&id)
                .bind(c.at_s)
                .bind(&c.text)
                .execute(&mut *tx)
                .await?;
            }
            tx.commit().await?;
            done += 1;
        }
    }
}

/// A stretch of transcript, indexed as one passage.
#[derive(Debug, Clone, PartialEq)]
pub struct Chunk {
    pub at_s: Option<i64>,
    pub text: String,
}

/// Splits a transcript into passages of about a minute or 150 words, at line
/// breaks. `[mm:ss]` stamps set each passage's start and are left out of its
/// text (so a search for "05" doesn't match every stamp); speaker names stay.
pub fn chunks(transcript: &str) -> Vec<Chunk> {
    let mut out = Vec::new();
    let mut cur = Chunk {
        at_s: None,
        text: String::new(),
    };
    let mut words = 0;
    let flush = |cur: &mut Chunk, words: &mut usize, out: &mut Vec<Chunk>| {
        if !cur.text.is_empty() {
            out.push(std::mem::replace(
                cur,
                Chunk {
                    at_s: None,
                    text: String::new(),
                },
            ));
        }
        *words = 0;
    };
    for line in transcript.lines() {
        let line = line.trim();
        if line.is_empty() || line == "— speaker change —" {
            continue;
        }
        let (at, text) = split_stamp(line);
        let long_enough = match (cur.at_s, at) {
            (Some(start), Some(now)) => now - start >= CHUNK_SECONDS,
            _ => false,
        };
        if long_enough || words >= CHUNK_WORDS {
            flush(&mut cur, &mut words, &mut out);
        }
        // A long line without breaks (a pasted transcript): split by words.
        let line_words: Vec<&str> = text.split_whitespace().collect();
        for piece in line_words.chunks(CHUNK_WORDS) {
            if words >= CHUNK_WORDS {
                flush(&mut cur, &mut words, &mut out);
            }
            if cur.text.is_empty() {
                cur.at_s = at;
            } else {
                cur.text.push('\n');
            }
            cur.text.push_str(&piece.join(" "));
            words += piece.len();
        }
    }
    flush(&mut cur, &mut words, &mut out);
    out
}

/// `[01:05] Speaker 2: text` as (65, "Speaker 2: text").
fn split_stamp(line: &str) -> (Option<i64>, &str) {
    if line.starts_with('[')
        && let Some(end) = line.find("] ")
        && let Some(s) = speakers::seconds(&line[..=end])
    {
        return (Some(s as i64), line[end + 2..].trim_start());
    }
    (None, line)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_pool;
    use crate::domain::decision::{self, DecisionInput};
    use crate::domain::{fixtures, meeting, note, task};

    fn scope(kind: ScopeKind, id: &str) -> Scope {
        Scope {
            kind,
            id: Some(id.into()),
        }
    }

    async fn find(pool: &SqlitePool, q: &str, scope: &Scope) -> Vec<(String, String)> {
        search(pool, q, scope, &[], LIMIT)
            .await
            .unwrap()
            .hits
            .into_iter()
            .map(|h| (h.kind, h.row_id))
            .collect()
    }

    #[test]
    fn queries_are_quoted_prefixes() {
        assert_eq!(fts_query("device", false).unwrap(), "\"device\"*");
        assert_eq!(
            fts_query("change freeze", false).unwrap(),
            "\"change\"* \"freeze\"*"
        );
        assert_eq!(fts_query("ACME-0042", false).unwrap(), "\"ACME 0042\"*");
        assert_eq!(
            fts_query("firewalls OR switches", false).unwrap(),
            "\"firewalls\"* OR \"switches\"*"
        );
        assert_eq!(
            fts_query("how many devices", true).unwrap(),
            "\"how\"* OR \"many\"* OR \"devices\"*"
        );
        // FTS5 syntax typed in is just words.
        assert_eq!(
            fts_query("\"NEAR(a b)\" body:x -y", false).unwrap(),
            "\"NEAR a\"* \"b\"* \"body x\"* \"y\"*"
        );
        assert_eq!(fts_query("  ?? OR  ", false), None);
        assert_eq!(fts_query("OR a OR", false).unwrap(), "\"a\"*");
    }

    #[test]
    fn transcripts_chunk_by_minute_and_keep_speakers() {
        let t = "[00:00] Speaker 1: We run 340 devices.\n\
                 — speaker change —\n\
                 [00:30] Speaker 2: Across twelve sites.\n\
                 [01:05] Speaker 1: Next topic.\n\
                 [1:00:10] Speaker 2: Wrap up.";
        let c = chunks(t);
        assert_eq!(
            c,
            vec![
                Chunk {
                    at_s: Some(0),
                    text: "Speaker 1: We run 340 devices.\nSpeaker 2: Across twelve sites.".into()
                },
                Chunk {
                    at_s: Some(65),
                    text: "Speaker 1: Next topic.".into()
                },
                Chunk {
                    at_s: Some(3610),
                    text: "Speaker 2: Wrap up.".into()
                },
            ]
        );
    }

    #[test]
    fn unstamped_transcripts_chunk_by_words() {
        let long = vec!["word"; 400].join(" ");
        let c = chunks(&long);
        assert_eq!(c.len(), 3);
        assert!(c.iter().all(|c| c.at_s.is_none()));
        assert_eq!(c[0].text.split_whitespace().count(), CHUNK_WORDS);
        assert_eq!(c[2].text.split_whitespace().count(), 100);
        assert!(chunks("").is_empty());
    }

    #[tokio::test]
    async fn finds_every_kind_and_follows_edits_and_deletes() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let s = fixtures::series(&pool, &acme.id, "Bi-Weekly Engineering").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;
        let all = Scope {
            kind: ScopeKind::All,
            id: None,
        };

        let t = fixtures::task(&pool, &m.id, "Replace core switches").await;
        task::add_update(
            &pool,
            &t.task.id,
            &m.id,
            "Ordered the firewalls".into(),
            None,
        )
        .await
        .unwrap();
        let n = note::create(&pool, &m.id, "They have 340 devices".into())
            .await
            .unwrap();
        let d = decision::create(
            &pool,
            &m.id,
            DecisionInput {
                title: "Change freeze in December".into(),
                body: String::new(),
                decided_by: vec![],
                task_ids: vec![],
            },
        )
        .await
        .unwrap();
        meeting::set_summary(&pool, &m.id, "Talked about the wireless survey".into())
            .await
            .unwrap();
        meeting::set_transcript(
            &pool,
            &m.id,
            Some("[02:00] Speaker 1: Twelve sites.".into()),
        )
        .await
        .unwrap();

        assert_eq!(
            find(&pool, "switch", &all).await,
            [("task".into(), t.task.id.clone())]
        );
        assert_eq!(find(&pool, "ACME-0001", &all).await[0].1, t.task.id);
        assert_eq!(find(&pool, "firewalls", &all).await[0].0, "update");
        assert_eq!(
            find(&pool, "340", &all).await,
            [("note".into(), n.id.clone())]
        );
        assert_eq!(
            find(&pool, "freeze", &all).await,
            [("decision".into(), d.decision.id.clone())]
        );
        assert_eq!(
            find(&pool, "wireless", &all).await,
            [("summary".into(), m.id.clone())]
        );
        let hit = &search(&pool, "twelve", &all, &[], LIMIT)
            .await
            .unwrap()
            .hits[0];
        assert_eq!((hit.kind.as_str(), hit.at_s), ("transcript", Some(120)));
        assert!(hit.snippet.contains("\u{1}Twelve\u{2}"));

        // Edits replace the old text; deletes leave the index.
        note::update(&pool, &n.id, "About 400 devices".into())
            .await
            .unwrap();
        assert!(find(&pool, "340", &all).await.is_empty());
        assert_eq!(find(&pool, "400", &all).await.len(), 1);
        note::delete(&pool, &n.id).await.unwrap();
        assert!(find(&pool, "400", &all).await.is_empty());
        meeting::set_transcript(&pool, &m.id, Some("[00:05] Speaker 1: Nine sites.".into()))
            .await
            .unwrap();
        assert!(find(&pool, "twelve", &all).await.is_empty());
        assert_eq!(find(&pool, "nine", &all).await.len(), 1);
        task::delete(&pool, &t.task.id).await.unwrap();
        assert!(find(&pool, "switches", &all).await.is_empty());
        // The update goes with its task.
        assert!(find(&pool, "firewalls", &all).await.is_empty());
        // A deleted meeting's passages go too.
        meeting::delete(&pool, &m.id).await.unwrap();
        assert!(find(&pool, "nine", &all).await.is_empty());
        assert!(find(&pool, "wireless", &all).await.is_empty());
    }

    #[tokio::test]
    async fn scopes_and_kinds_narrow_the_results() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let globex = fixtures::customer(&pool, "Globex Freight", "GLBX").await;
        let qbr = fixtures::series(&pool, &acme.id, "QBR").await;
        let eng = fixtures::series(&pool, &acme.id, "Engineering").await;
        let other = fixtures::series(&pool, &globex.id, "Weekly").await;
        let q1 = fixtures::meeting(&pool, &qbr.id, "2026-01-15T14:00:00Z").await;
        let q2 = fixtures::meeting(&pool, &qbr.id, "2026-04-15T14:00:00Z").await;
        let e1 = fixtures::meeting(&pool, &eng.id, "2026-02-01T14:00:00Z").await;
        let g1 = fixtures::meeting(&pool, &other.id, "2026-02-01T14:00:00Z").await;
        for m in [&q1, &q2, &e1, &g1] {
            note::create(&pool, &m.id, "Firewall refresh".into())
                .await
                .unwrap();
        }
        fixtures::task(&pool, &q1.id, "Firewall licences").await;

        let count = |s: Scope| {
            let pool = pool.clone();
            async move { find(&pool, "firewall", &s).await.len() }
        };
        assert_eq!(count(scope(ScopeKind::Meeting, &q1.id)).await, 2);
        assert_eq!(count(scope(ScopeKind::Meeting, &q2.id)).await, 1);
        assert_eq!(count(scope(ScopeKind::Series, &qbr.id)).await, 3);
        assert_eq!(count(scope(ScopeKind::Customer, &acme.id)).await, 4);
        assert_eq!(
            count(Scope {
                kind: ScopeKind::All,
                id: None
            })
            .await,
            5
        );

        let notes_only = search(
            &pool,
            "firewall",
            &scope(ScopeKind::Series, &qbr.id),
            &["note".into()],
            LIMIT,
        )
        .await
        .unwrap();
        assert_eq!(notes_only.hits.len(), 2);
        assert!(notes_only.hits.iter().all(|h| h.kind == "note"));
        // Equal matches: the newer meeting first.
        assert_eq!(
            notes_only.hits[0].meeting_id.as_deref(),
            Some(q2.id.as_str())
        );
        assert_eq!(notes_only.hits[0].series_name, "QBR");
    }

    #[tokio::test]
    async fn falls_back_to_any_word_and_flags_untranscribed_meetings() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let s = fixtures::series(&pool, &acme.id, "QBR").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-01-15T14:00:00Z").await;
        let recorded = fixtures::meeting(&pool, &s.id, "2026-02-15T14:00:00Z").await;
        note::create(&pool, &m.id, "They run 340 devices".into())
            .await
            .unwrap();
        sqlx::query("UPDATE meeting SET audio_path = 'media/x.m4a' WHERE id = ?")
            .bind(&recorded.id)
            .execute(&pool)
            .await
            .unwrap();

        let r = search(
            &pool,
            "how many devices do they have",
            &scope(ScopeKind::Series, &s.id),
            &[],
            LIMIT,
        )
        .await
        .unwrap();
        assert!(r.loose);
        assert_eq!(r.hits.len(), 1);
        assert_eq!(r.untranscribed.len(), 1);
        assert_eq!(r.untranscribed[0].meeting_id, recorded.id);

        let exact = search(
            &pool,
            "devices",
            &scope(ScopeKind::Series, &s.id),
            &[],
            LIMIT,
        )
        .await
        .unwrap();
        assert!(!exact.loose);
        let none = search(&pool, "zebra", &scope(ScopeKind::Series, &s.id), &[], LIMIT)
            .await
            .unwrap();
        assert!(none.hits.is_empty() && !none.loose);
    }

    /// Rows arriving through sync (or a bundle) are plain inserts, so the
    /// triggers index them too; and existing data is indexed by the migration.
    #[tokio::test]
    async fn rows_written_directly_are_indexed() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let s = fixtures::series(&pool, &acme.id, "QBR").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-01-15T14:00:00Z").await;
        sqlx::query(
            "INSERT INTO note (id, meeting_id, body, created_at, updated_at)
             VALUES ('n-1', ?1, 'Synced from the other Mac', '2026-01-15', '2026-01-15')",
        )
        .bind(&m.id)
        .execute(&pool)
        .await
        .unwrap();
        let all = Scope {
            kind: ScopeKind::All,
            id: None,
        };
        assert_eq!(
            find(&pool, "synced", &all).await,
            [("note".into(), "n-1".into())]
        );
    }
}
