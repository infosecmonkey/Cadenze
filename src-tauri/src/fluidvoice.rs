//! Transcripts from FluidVoice's meeting recorder (FluidMeet), through its
//! Local API on this Mac. FluidVoice records the call and tells speakers
//! apart; Cadenze lists its recordings, suggests the one that overlaps
//! the meeting, and imports the transcript with names and timestamps.
//!
//! The API only listens on loopback and has no key. It is off until turned on
//! in FluidVoice's settings. Nothing here leaves the Mac.

use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::speakers;
use crate::transcribe::Segment;

pub const DEFAULT_PORT: u16 = 47_733;

/// How many recent recordings to offer.
const LIST_LIMIT: u32 = 50;

pub fn base_url(port: u16) -> String {
    format!("http://127.0.0.1:{port}")
}

fn unreachable() -> AppError {
    AppError::Validation(
        "FluidVoice didn't answer. Open FluidVoice and turn on its Local API in its \
         settings, and check the port in Settings → Transcription."
            .into(),
    )
}

fn client(timeout: Duration) -> AppResult<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(timeout)
        // Loopback only: never through a proxy, never redirected elsewhere.
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| AppError::Validation(e.to_string()))
}

#[derive(Deserialize)]
struct ApiError {
    error: String,
}

async fn get_json<T: serde::de::DeserializeOwned>(
    base: &str,
    path: &str,
    timeout: Duration,
) -> AppResult<T> {
    let resp = client(timeout)?
        .get(format!("{base}{path}"))
        .send()
        .await
        .map_err(|_| unreachable())?;
    let status = resp.status();
    let body = resp.bytes().await.map_err(|_| unreachable())?;
    if !status.is_success() {
        let message = serde_json::from_slice::<ApiError>(&body)
            .map(|e| e.error)
            .unwrap_or_else(|_| format!("HTTP {status}"));
        return Err(AppError::Validation(format!("FluidVoice: {message}")));
    }
    serde_json::from_slice(&body).map_err(|e| {
        AppError::Validation(format!(
            "FluidVoice sent something Cadenze doesn't understand ({e}). \
             It may need an update of Cadenze for this FluidVoice version."
        ))
    })
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Status {
    pub running: bool,
    pub version: Option<String>,
}

#[derive(Deserialize)]
struct Health {
    version: Option<String>,
}

pub async fn status(base: &str) -> Status {
    match get_json::<Health>(base, "/v1/health", Duration::from_secs(3)).await {
        Ok(h) => Status {
            running: true,
            version: h.version,
        },
        Err(_) => Status::default(),
    }
}

/// One FluidMeet recording, as offered for import.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Recording {
    pub id: String,
    #[serde(default)]
    pub title: String,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    #[serde(default)]
    pub duration_seconds: f64,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub transcript_is_complete: bool,
    /// Seconds this recording overlaps the meeting; worked out here.
    #[serde(default, skip_deserializing)]
    pub overlap_seconds: f64,
}

#[derive(Deserialize)]
struct RecordingList {
    items: Vec<Recording>,
}

fn time(s: Option<&str>) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s?)
        .ok()
        .map(|t| t.with_timezone(&Utc))
}

/// Seconds two time spans share. A span with no end runs to `now`.
fn overlap(
    a: (Option<&str>, Option<&str>),
    b: (Option<&str>, Option<&str>),
    now: DateTime<Utc>,
) -> f64 {
    let (Some(a0), Some(b0)) = (time(a.0), time(b.0)) else {
        return 0.0;
    };
    let a1 = time(a.1).unwrap_or(now);
    let b1 = time(b.1).unwrap_or(now);
    let secs = (a1.min(b1) - a0.max(b0)).num_milliseconds() as f64 / 1000.0;
    secs.max(0.0)
}

/// Best match first: most overlap with the meeting, then most recent.
pub fn rank(
    mut items: Vec<Recording>,
    meeting: (Option<&str>, Option<&str>),
    now: DateTime<Utc>,
) -> Vec<Recording> {
    for r in &mut items {
        r.overlap_seconds = overlap(
            meeting,
            (r.started_at.as_deref(), r.ended_at.as_deref()),
            now,
        );
    }
    items.sort_by(|a, b| {
        b.overlap_seconds
            .total_cmp(&a.overlap_seconds)
            .then_with(|| time(b.started_at.as_deref()).cmp(&time(a.started_at.as_deref())))
    });
    items
}

pub async fn recordings(
    base: &str,
    meeting: (Option<&str>, Option<&str>),
) -> AppResult<Vec<Recording>> {
    let list: RecordingList = get_json(
        base,
        &format!("/v1/meetings?limit={LIST_LIMIT}"),
        Duration::from_secs(10),
    )
    .await?;
    Ok(rank(list.items, meeting, Utc::now()))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TranscriptDoc {
    started_at: Option<String>,
    #[serde(default)]
    speakers: Vec<Speaker>,
    #[serde(default)]
    segments: Vec<TranscriptSegment>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Speaker {
    id: String,
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    is_local_user: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TranscriptSegment {
    #[serde(default)]
    start_seconds: f64,
    #[serde(rename = "speakerID")]
    speaker_id: Option<String>,
    #[serde(default)]
    text: String,
    #[serde(default)]
    is_likely_echo: bool,
}

/// FluidMeet's segments as Cadenze segments. You are labelled `me_label`
/// so a two-track Cadenze transcript and this one read alike; voices
/// FluidVoice hasn't placed are `Unknown`, for Who's who. Times are moved to
/// count from `meeting_start` when there is one.
fn to_segments(doc: TranscriptDoc, me_label: &str, meeting_start: Option<&str>) -> Vec<Segment> {
    let name = |id: Option<&str>| -> String {
        let Some(s) = id.and_then(|id| doc.speakers.iter().find(|s| s.id == id)) else {
            return speakers::UNKNOWN.to_string();
        };
        if s.is_local_user {
            return me_label.to_string();
        }
        speakers::label_from(&s.display_name).unwrap_or_else(|| speakers::UNKNOWN.to_string())
    };
    let shift = match (time(doc.started_at.as_deref()), time(meeting_start)) {
        (Some(rec), Some(meeting)) => (rec - meeting).num_milliseconds() as f64 / 1000.0,
        _ => 0.0,
    };
    let mut out: Vec<Segment> = doc
        .segments
        .iter()
        .filter(|s| !s.is_likely_echo && !s.text.trim().is_empty())
        .map(|s| Segment {
            start: (s.start_seconds + shift).max(0.0),
            speaker: Some(name(s.speaker_id.as_deref())),
            text: s.text.split_whitespace().collect::<Vec<_>>().join(" "),
            speaker_turn_after: false,
        })
        .collect();
    out.sort_by(|a, b| a.start.total_cmp(&b.start));
    out
}

/// The recording's transcript in Cadenze's `[mm:ss] Name: text` form.
pub async fn transcript(
    base: &str,
    recording: &Recording,
    me_label: &str,
    meeting_start: Option<&str>,
) -> AppResult<String> {
    if recording.state != "completed" || !recording.transcript_is_complete {
        return Err(AppError::Validation(
            "FluidVoice is still working on this recording. Try again when it's done.".into(),
        ));
    }
    let id = uuid::Uuid::parse_str(&recording.id)
        .map_err(|_| AppError::Validation("Not a FluidVoice recording".into()))?;
    let doc: TranscriptDoc = get_json(
        base,
        &format!("/v1/meetings/transcript?id={id}&format=json"),
        Duration::from_secs(60),
    )
    .await?;
    let segments = to_segments(doc, me_label, meeting_start);
    if segments.is_empty() {
        return Err(AppError::Validation(
            "That FluidVoice recording has no transcript text.".into(),
        ));
    }
    Ok(crate::transcribe::format(&segments))
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    use super::*;

    fn at(s: &str) -> DateTime<Utc> {
        time(Some(s)).unwrap()
    }

    fn rec(id: &str, start: &str, end: Option<&str>) -> Recording {
        Recording {
            id: id.into(),
            title: id.into(),
            started_at: Some(start.into()),
            ended_at: end.map(Into::into),
            duration_seconds: 0.0,
            state: "completed".into(),
            transcript_is_complete: true,
            overlap_seconds: 0.0,
        }
    }

    /// Serves canned replies, one per connection; returns the request lines it got.
    fn fake(replies: Vec<(u16, &'static str)>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let h = std::thread::spawn(move || {
            let mut got = Vec::new();
            for (code, body) in replies {
                let (stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut first = String::new();
                reader.read_line(&mut first).unwrap();
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" || line.is_empty() {
                        break;
                    }
                    assert!(
                        !line.to_ascii_lowercase().starts_with("origin:"),
                        "FluidVoice refuses requests with an Origin header"
                    );
                }
                got.push(first.trim().to_string());
                let mut out = stream;
                write!(out, "HTTP/1.1 {code} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
            got
        });
        (base, h)
    }

    #[test]
    fn the_recording_that_overlaps_the_meeting_comes_first() {
        let now = at("2026-12-16T18:00:00Z");
        let meeting = (
            Some("2026-12-16T14:20:00.000Z"),
            Some("2026-12-16T14:50:00.000Z"),
        );
        let ranked = rank(
            vec![
                rec(
                    "later",
                    "2026-12-16T16:00:00Z",
                    Some("2026-12-16T16:30:00Z"),
                ),
                rec(
                    "partial",
                    "2026-12-16T14:45:00Z",
                    Some("2026-12-16T15:30:00Z"),
                ),
                rec(
                    "match",
                    "2026-12-16T14:21:43Z",
                    Some("2026-12-16T14:29:38Z"),
                ),
                rec(
                    "earlier",
                    "2026-12-11T18:49:43Z",
                    Some("2026-12-11T18:54:27Z"),
                ),
            ],
            meeting,
            now,
        );
        let ids: Vec<_> = ranked.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, ["match", "partial", "later", "earlier"]);
        assert_eq!(ranked[0].overlap_seconds, 475.0);
        assert_eq!(ranked[1].overlap_seconds, 300.0);
        assert_eq!(ranked[2].overlap_seconds, 0.0);
    }

    #[test]
    fn open_ended_spans_run_to_now() {
        let now = at("2026-12-16T14:30:00Z");
        // A meeting still running, and a recording still going.
        let secs = overlap(
            (Some("2026-12-16T14:00:00Z"), None),
            (Some("2026-12-16T14:20:00Z"), None),
            now,
        );
        assert_eq!(secs, 600.0);
        // A meeting never started overlaps nothing.
        assert_eq!(
            overlap((None, None), (Some("2026-12-16T14:20:00Z"), None), now),
            0.0
        );
    }

    const TRANSCRIPT: &str = r#"{
        "startedAt": "2026-12-16T14:21:43Z",
        "speakers": [
            {"id": "a", "displayName": "Manny", "isLocalUser": true},
            {"id": "b", "displayName": "Dana Whitfield", "isLocalUser": false},
            {"id": "c", "displayName": "Speaker 3", "isLocalUser": false},
            {"id": "d", "displayName": "dr. ops: west", "isLocalUser": false}
        ],
        "segments": [
            {"startSeconds": 12.5, "speakerID": "b", "text": "The failover\nworked in the lab.", "isLikelyEcho": false},
            {"startSeconds": 0.96, "speakerID": "a", "text": "Let's get started.", "isLikelyEcho": false},
            {"startSeconds": 13.0, "speakerID": "a", "text": "The failover worked in the lab.", "isLikelyEcho": true},
            {"startSeconds": 20.0, "speakerID": "c", "text": "I'll book the window.", "isLikelyEcho": false},
            {"startSeconds": 25.0, "speakerID": "zzz", "text": "Sounds good.", "isLikelyEcho": false},
            {"startSeconds": 26.0, "speakerID": "d", "text": "Agreed.", "isLikelyEcho": false},
            {"startSeconds": 30.0, "speakerID": "b", "text": "   ", "isLikelyEcho": false}
        ]
    }"#;

    #[test]
    fn segments_get_names_in_order_without_echoes() {
        let doc: TranscriptDoc = serde_json::from_str(TRANSCRIPT).unwrap();
        // The meeting started 43 s before FluidVoice did.
        let text =
            crate::transcribe::format(&to_segments(doc, "Me", Some("2026-12-16T14:21:00.000Z")));
        assert_eq!(
            text,
            "[00:43] Me: Let's get started.\n\
             [00:55] Dana Whitfield: The failover worked in the lab.\n\
             [01:03] Speaker 3: I'll book the window.\n\
             [01:08] Unknown: Sounds good.\n\
             [01:09] Dr ops west: Agreed."
        );
        // Placeholders are what Who's who offers to name.
        let voices = speakers::voices(&text);
        let unmatched: Vec<_> = voices
            .iter()
            .filter(|v| v.unmatched)
            .map(|v| v.label.as_str())
            .collect();
        assert_eq!(unmatched, ["Speaker 3", "Unknown"]);
    }

    #[test]
    fn without_a_meeting_start_times_are_the_recordings_own() {
        let doc: TranscriptDoc = serde_json::from_str(TRANSCRIPT).unwrap();
        let segs = to_segments(doc, "Me", None);
        assert_eq!(segs[0].start, 0.96);
    }

    #[tokio::test]
    async fn imports_a_finished_recording() {
        let (base, server) = fake(vec![(200, TRANSCRIPT)]);
        let r = rec(
            "9a33f8fe-b936-47dd-9d1a-1bc05a4b845e",
            "2026-12-16T14:21:43Z",
            None,
        );
        let text = transcript(&base, &r, "Me", None).await.unwrap();
        assert!(text.starts_with("[00:00] Me: Let's get started."));
        let got = server.join().unwrap();
        assert_eq!(
            got,
            [
                "GET /v1/meetings/transcript?id=9a33f8fe-b936-47dd-9d1a-1bc05a4b845e&format=json HTTP/1.1"
            ]
        );
    }

    #[tokio::test]
    async fn an_unfinished_recording_is_refused_without_asking() {
        let mut r = rec(
            "9a33f8fe-b936-47dd-9d1a-1bc05a4b845e",
            "2026-12-16T14:21:43Z",
            None,
        );
        r.transcript_is_complete = false;
        let err = transcript("http://127.0.0.1:9", &r, "Me", None)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("still working"), "{err}");
        r.transcript_is_complete = true;
        r.id = "../../etc".into();
        assert!(
            transcript("http://127.0.0.1:9", &r, "Me", None)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn lists_ranked_recordings_and_reports_status() {
        let (base, server) = fake(vec![
            (200, r#"{"status":"ok","version":"1.6.15"}"#),
            (
                200,
                r#"{"count":2,"items":[
                    {"id":"5B37156D-3CEE-4B8E-89E4-7AEB01BBE83E","title":"app beta features","startedAt":"2026-12-11T18:49:43Z","endedAt":"2026-12-11T18:54:27Z","durationSeconds":284,"state":"completed","transcriptIsComplete":true,"segmentCount":87,"hasNotes":true},
                    {"id":"9A33F8FE-B936-47DD-9D1A-1BC05A4B845E","title":"renewal challenges","startedAt":"2026-12-16T14:21:43Z","endedAt":"2026-12-16T14:29:38Z","durationSeconds":475,"state":"completed","transcriptIsComplete":true}
                ]}"#,
            ),
        ]);
        let s = status(&base).await;
        assert_eq!(
            s,
            Status {
                running: true,
                version: Some("1.6.15".into())
            }
        );
        let list = recordings(
            &base,
            (
                Some("2026-12-16T14:20:00.000Z"),
                Some("2026-12-16T14:40:00.000Z"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(list[0].title, "renewal challenges");
        assert_eq!(list[0].duration_seconds, 475.0);
        assert_eq!(
            server.join().unwrap()[1],
            "GET /v1/meetings?limit=50 HTTP/1.1"
        );
    }

    #[tokio::test]
    async fn errors_say_what_fluidvoice_said_or_that_it_is_off() {
        let (base, server) = fake(vec![(503, r#"{"error":"Meetings are unavailable."}"#)]);
        let err = recordings(&base, (None, None)).await.unwrap_err();
        assert_eq!(err.to_string(), "FluidVoice: Meetings are unavailable.");
        server.join().unwrap();

        let closed = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", closed.local_addr().unwrap());
        drop(closed);
        let err = recordings(&base, (None, None)).await.unwrap_err();
        assert!(err.to_string().contains("turn on its Local API"), "{err}");
        assert_eq!(status(&base).await, Status::default());
    }

    /// Against the FluidVoice running on this Mac: `cargo test real_fluidvoice -- --ignored --nocapture`.
    /// Prints counts only, never transcript text.
    #[tokio::test]
    #[ignore]
    async fn real_fluidvoice() {
        let base = base_url(DEFAULT_PORT);
        assert!(status(&base).await.running, "FluidVoice's Local API is off");
        let list = recordings(&base, (None, None)).await.unwrap();
        let done = list
            .iter()
            .find(|r| r.transcript_is_complete)
            .expect("a finished recording");
        let text = transcript(&base, done, "Me", None).await.unwrap();
        let voices = speakers::voices(&text);
        println!(
            "{} recordings; imported {} lines, {} voices ({} unmatched)",
            list.len(),
            text.lines().count(),
            voices.len(),
            voices.iter().filter(|v| v.unmatched).count()
        );
        assert!(voices.len() > 1);
    }
}
