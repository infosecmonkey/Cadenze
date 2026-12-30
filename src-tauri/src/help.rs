//! The user manual (docs/manual), built into the app: shown in the Help
//! panel and searchable from Help and Chat, so "how do I…" questions find
//! their answer offline. The search index (`search_help`, migration 0022) is
//! rebuilt whenever this build's manual differs from the one indexed.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};

use crate::error::{AppError, AppResult};

/// A manual page: file stem, title, the sidebar group, and its markdown.
pub struct Page {
    pub stem: &'static str,
    pub title: &'static str,
    pub group: &'static str,
    pub markdown: &'static str,
}

macro_rules! page {
    ($stem:literal, $title:literal, $group:literal) => {
        Page {
            stem: $stem,
            title: $title,
            group: $group,
            markdown: include_str!(concat!("../../docs/manual/", $stem, ".md")),
        }
    };
}

/// In reading order, as on the website (scripts/build-manual.mjs).
pub const PAGES: &[Page] = &[
    page!("README", "Overview", "Start here"),
    page!("installing", "Installing and updating", "Start here"),
    page!("getting-started", "Getting started", "Start here"),
    page!(
        "customers-and-contacts",
        "Customers and contacts",
        "Meetings"
    ),
    page!(
        "series-and-one-offs",
        "Series and one-off meetings",
        "Meetings"
    ),
    page!("running-a-meeting", "Running a meeting", "Meetings"),
    page!(
        "tasks-notes-decisions",
        "Tasks, notes and decisions",
        "Meetings"
    ),
    page!(
        "recording-and-transcripts",
        "Recording and transcripts",
        "After the meeting"
    ),
    page!("ai-summaries", "AI summaries", "After the meeting"),
    page!(
        "minutes-and-sending",
        "Minutes and sending",
        "After the meeting"
    ),
    page!(
        "backups-and-sharing",
        "Backups, handoff and CSV",
        "Your data"
    ),
    page!("sync", "Sync between your Macs", "Your data"),
    page!("settings", "Settings", "Your data"),
    page!("privacy", "Privacy and data", "Your data"),
    page!("keyboard", "Keyboard shortcuts", "Help"),
    page!("troubleshooting", "Troubleshooting and FAQ", "Help"),
];

/// A page in the Help panel's list.
#[derive(Debug, Clone, Serialize)]
pub struct PageInfo {
    pub stem: &'static str,
    pub title: &'static str,
    pub group: &'static str,
}

pub fn pages() -> Vec<PageInfo> {
    PAGES
        .iter()
        .map(|p| PageInfo {
            stem: p.stem,
            title: p.title,
            group: p.group,
        })
        .collect()
}

pub fn page(stem: &str) -> AppResult<&'static str> {
    PAGES
        .iter()
        .find(|p| p.stem == stem)
        .map(|p| p.markdown)
        .ok_or(AppError::NotFound("Manual page"))
}

/// One part of a page: its heading (plain text, as shown) and what's under
/// it, down to the next heading.
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub page: &'static str,
    pub heading: String,
    pub body: String,
}

/// Splits every page at its `##` and `###` headings (not inside code blocks).
/// The text before the first is filed under the page title.
pub fn sections() -> Vec<Section> {
    let mut out = Vec::new();
    for p in PAGES {
        let mut heading = p.title.to_string();
        let mut body = String::new();
        let mut fenced = false;
        let mut push = |heading: &str, body: &mut String| {
            let text = plain(body);
            if !text.trim().is_empty() {
                out.push(Section {
                    page: p.stem,
                    heading: heading.to_string(),
                    body: text.trim().to_string(),
                });
            }
            body.clear();
        };
        for line in p.markdown.lines() {
            if line.starts_with("```") {
                fenced = !fenced;
            }
            let h = (!fenced)
                .then(|| line.strip_prefix("### ").or(line.strip_prefix("## ")))
                .flatten();
            if let Some(h) = h {
                push(&heading, &mut body);
                heading = plain(h).trim().to_string();
            } else if !(line.starts_with("# ") && !fenced) {
                body.push_str(line);
                body.push('\n');
            }
        }
        push(&heading, &mut body);
    }
    out
}

/// Markdown to plain text, roughly: links keep their words, emphasis,
/// code marks, quote marks and table rules go.
pub fn plain(md: &str) -> String {
    let mut out = String::with_capacity(md.len());
    let mut rest = md;
    // [words](target) → words
    while let Some(open) = rest.find('[') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        match after.find("](").and_then(|close| {
            after[close + 2..]
                .find(')')
                .map(|end| (close, close + 2 + end))
        }) {
            Some((close, end)) if !after[..close].contains('[') => {
                out.push_str(&after[..close]);
                rest = &after[end + 1..];
            }
            _ => {
                out.push('[');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out.lines()
        .map(|l| {
            let l = l.trim_start();
            let l = l.strip_prefix("> ").unwrap_or(l);
            if l.starts_with('|') && l.chars().all(|c| matches!(c, '|' | '-' | ':' | ' ')) {
                return String::new();
            }
            l.replace("**", "")
                .replace('`', "")
                .replace(" | ", " · ")
                .trim_matches('|')
                .trim()
                .to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Which manual this build carries, to tell when the index is out of date.
fn version() -> &'static str {
    static V: OnceLock<String> = OnceLock::new();
    V.get_or_init(|| {
        // FNV-1a over every page: stable across builds, unlike std's hasher.
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for p in PAGES {
            for b in p.stem.bytes().chain(p.markdown.bytes()) {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0100_0000_01b3);
            }
        }
        format!("{h:016x}")
    })
}

/// Rebuilds `search_help` when it doesn't hold this build's manual.
pub async fn ensure_index(pool: &SqlitePool) -> AppResult<()> {
    let indexed: Option<String> =
        sqlx::query_scalar("SELECT version FROM search_help_meta WHERE id = 1")
            .fetch_optional(pool)
            .await?;
    if indexed.as_deref() == Some(version()) {
        return Ok(());
    }
    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM search_help")
        .execute(&mut *tx)
        .await?;
    for s in sections() {
        sqlx::query("INSERT INTO search_help (page, heading, body) VALUES (?, ?, ?)")
            .bind(s.page)
            .bind(&s.heading)
            .bind(&s.body)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query(
        "INSERT INTO search_help_meta (id, version) VALUES (1, ?1)
         ON CONFLICT (id) DO UPDATE SET version = ?1",
    )
    .bind(version())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// A manual section that matched.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, FromRow)]
pub struct HelpHit {
    pub page: String,
    pub page_title: String,
    pub heading: String,
    /// The matching words, between search::MARK_START and MARK_END.
    pub snippet: String,
    /// The whole section, for a model to read; not sent to the screen.
    #[serde(skip)]
    pub body: String,
}

/// Searches the manual with an FTS5 query from [`crate::search::fts_query`].
pub async fn search(pool: &SqlitePool, fts: &str, limit: i64) -> AppResult<Vec<HelpHit>> {
    ensure_index(pool).await?;
    // Words in a heading count for more than words in the text.
    let rows: Vec<(String, String, String, String)> = sqlx::query_as(
        "SELECT page, heading, snippet(search_help, 2, char(1), char(2), '…', 24), body
         FROM search_help WHERE search_help MATCH ?1
         ORDER BY bm25(search_help, 0.0, 4.0, 1.0) LIMIT ?2",
    )
    .bind(fts)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(page, heading, snippet, body)| HelpHit {
            page_title: PAGES
                .iter()
                .find(|p| p.stem == page)
                .map_or("", |p| p.title)
                .to_string(),
            page,
            heading,
            snippet,
            body,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::fts_query;

    #[test]
    fn every_page_is_built_in_and_titled() {
        assert_eq!(PAGES.len(), 16);
        for p in PAGES {
            assert!(p.markdown.starts_with("# "), "{} has no title", p.stem);
        }
        assert!(page("sync").unwrap().contains("Sync"));
        assert!(page("nope").is_err());
    }

    #[test]
    fn sections_split_at_headings_and_read_as_plain_text() {
        let all = sections();
        let roll = all
            .iter()
            .find(|s| s.page == "running-a-meeting" && s.heading == "Roll call")
            .expect("Roll call section");
        assert!(roll.body.contains("Add attendee"));
        assert!(!roll.body.contains("**"));
        // No section holds the next heading's text.
        assert!(!roll.body.contains("## "));
        // A code block's lines stay in their section.
        assert!(all.iter().all(|s| !s.heading.starts_with('#')));
    }

    #[test]
    fn plain_keeps_link_words_and_drops_marks() {
        assert_eq!(
            plain("See [Sync](sync.md#setup) and **bold** `code`.\n> Quote"),
            "See Sync and bold code.\nQuote"
        );
        assert_eq!(plain("| a | b |\n|---|---|\n| 1 | 2 |"), "a · b\n\n1 · 2");
        assert_eq!(plain("a [b c"), "a [b c");
    }

    #[tokio::test]
    async fn the_manual_is_searchable_and_reindexed_only_when_it_changes() {
        let pool = crate::db::test_pool().await;
        let hits = search(&pool, &fts_query("roll call", false).unwrap(), 5)
            .await
            .unwrap();
        assert_eq!(hits[0].page, "running-a-meeting");
        assert_eq!(hits[0].heading, "Roll call");
        assert_eq!(hits[0].page_title, "Running a meeting");
        assert!(hits[0].snippet.contains('\u{1}'));

        let count = || async {
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM search_help")
                .fetch_one(&pool)
                .await
                .unwrap()
        };
        let n = count().await;
        assert_eq!(n as usize, sections().len());
        ensure_index(&pool).await.unwrap();
        assert_eq!(count().await, n);

        // An older manual is replaced.
        sqlx::query("UPDATE search_help_meta SET version = 'old'")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO search_help (page, heading, body) VALUES ('x', 'Stale', 'zebra')")
            .execute(&pool)
            .await
            .unwrap();
        ensure_index(&pool).await.unwrap();
        assert_eq!(count().await, n);
        assert!(search(&pool, "zebra", 5).await.unwrap().is_empty());
    }
}
