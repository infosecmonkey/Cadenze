//! Who's who in a transcript. Transcript lines look like
//! `[01:05] Speaker 2: We'll book the window.`; these functions list the
//! voices with samples to recognize them by, and swap labels for real names.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::transcribe::{self, Segment};

const MAX_LABEL_CHARS: usize = 50;
const MAX_LABEL_WORDS: usize = 5;
/// Sample lines shown per voice, and how much of each.
const SAMPLES: usize = 3;
const SAMPLE_CHARS: usize = 140;
/// How long a played sample lasts: up to the next line, within these limits.
const MIN_CLIP: f64 = 3.0;
const MAX_CLIP: f64 = 12.0;

/// For lines the speaker detection couldn't place, so they can still be named.
pub const UNKNOWN: &str = "Unknown";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Voice {
    pub label: String,
    /// Still a placeholder ("Speaker 2", "Remote") rather than a person.
    pub unmatched: bool,
    pub lines: usize,
    /// The longest things they said: the easiest to recognize.
    pub samples: Vec<Sample>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Sample {
    pub text: String,
    /// Where it is in the recording, to play it: None if the stamp can't be read.
    pub start: Option<f64>,
    pub seconds: f64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Rename {
    pub from: String,
    pub to: String,
}

/// Splits `[01:05] Speaker 2: text` into its stamp, label and text. A label
/// is short and name-like; a colon in the middle of a sentence isn't one.
fn parse(line: &str) -> Option<(&str, &str, &str)> {
    let end = line.strip_prefix('[')?.find("] ")? + 2;
    let (stamp, rest) = line.split_at(end + 1);
    let (label, text) = rest.split_once(": ")?;
    let name_like = label.chars().next().is_some_and(char::is_uppercase)
        && label.chars().count() <= MAX_LABEL_CHARS
        && label.split_whitespace().count() <= MAX_LABEL_WORDS
        && !label.contains(['.', ',', '?', '!', ';']);
    name_like.then_some((stamp, label, text))
}

/// A name from elsewhere (another app's speaker list) as a label `parse`
/// accepts: no punctuation, a capital first letter, and short enough. `None`
/// when nothing usable is left.
pub fn label_from(name: &str) -> Option<String> {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if matches!(c, '.' | ',' | '?' | '!' | ';' | ':' | '[' | ']') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let mut label = cleaned
        .split_whitespace()
        .take(MAX_LABEL_WORDS)
        .collect::<Vec<_>>()
        .join(" ");
    if let Some((cut, _)) = label.char_indices().nth(MAX_LABEL_CHARS) {
        label.truncate(cut);
        label = label.trim_end().to_string();
    }
    let mut chars = label.chars();
    let first = chars.next()?;
    let label = first.to_uppercase().chain(chars).collect::<String>();
    parse(&format!("[00:00] {label}: x")).map(|_| label)
}

/// `[01:05] ` or `[1:02:03] ` as seconds.
pub(crate) fn seconds(stamp: &str) -> Option<f64> {
    let inner = stamp.trim().strip_prefix('[')?.strip_suffix(']')?;
    inner.split(':').try_fold(0.0, |total, part| {
        Some(total * 60.0 + part.parse::<u32>().ok()? as f64)
    })
}

fn is_placeholder(label: &str) -> bool {
    label == "Remote"
        || label == UNKNOWN
        || label
            .strip_prefix("Speaker ")
            .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

fn is_stamped(line: &str) -> bool {
    line.starts_with('[') && line.contains("] ")
}

fn shorten(text: &str) -> String {
    if text.chars().count() <= SAMPLE_CHARS {
        return text.to_string();
    }
    let cut: String = text.chars().take(SAMPLE_CHARS).collect();
    format!("{}…", cut.trim_end())
}

/// The voices in a transcript, first to speak first. Empty unless most lines
/// are labelled: a transcript without speakers can still contain a colon.
pub fn voices(transcript: &str) -> Vec<Voice> {
    let stamps: Vec<Option<f64>> = transcript
        .lines()
        .filter(|l| is_stamped(l))
        .map(|l| seconds(l.split_inclusive("] ").next().unwrap_or(l)))
        .collect();
    let labelled = transcript
        .lines()
        .filter(|l| is_stamped(l))
        .enumerate()
        .filter_map(|(i, l)| parse(l).map(|(_, label, text)| (i, label, text)))
        .collect::<Vec<_>>();
    if labelled.len() * 2 <= stamps.len() {
        return vec![];
    }
    let mut order: Vec<&str> = vec![];
    let mut said: HashMap<&str, Vec<Sample>> = HashMap::new();
    for (i, label, text) in labelled {
        if !said.contains_key(label) {
            order.push(label);
        }
        let start = stamps[i];
        let next = stamps.get(i + 1).copied().flatten();
        let seconds = match (start, next) {
            (Some(a), Some(b)) => (b - a).clamp(MIN_CLIP, MAX_CLIP),
            _ => MAX_CLIP,
        };
        said.entry(label).or_default().push(Sample {
            text: text.to_string(),
            start,
            seconds,
        });
    }
    order
        .into_iter()
        .map(|label| {
            let all = &said[label];
            let mut longest = all.clone();
            longest.sort_by_key(|s| std::cmp::Reverse(s.text.chars().count()));
            longest.truncate(SAMPLES);
            for s in &mut longest {
                s.text = shorten(&s.text);
            }
            Voice {
                label: label.to_string(),
                unmatched: is_placeholder(label),
                lines: all.len(),
                samples: longest,
            }
        })
        .collect()
}

/// Swaps labels for names. All at once, so 1 ↔ 2 can be swapped, and two
/// voices given one name are merged. Only the label is touched, never what
/// was said.
pub fn rename(transcript: &str, renames: &[Rename]) -> AppResult<String> {
    let mut map: HashMap<&str, &str> = HashMap::new();
    for r in renames {
        let to = r.to.trim();
        if to.is_empty() {
            continue;
        }
        if to.contains(':') || to.contains('\n') || to.chars().count() > MAX_LABEL_CHARS {
            return Err(AppError::Validation(format!(
                "\"{to}\" can't be used as a speaker name"
            )));
        }
        map.insert(r.from.as_str(), to);
    }
    let mut out: Vec<String> = vec![];
    for line in transcript.lines() {
        match parse(line).and_then(|(stamp, label, text)| Some((stamp, map.get(label)?, text))) {
            Some((stamp, to, text)) => out.push(format!("{stamp}{to}: {text}")),
            None => out.push(line.to_string()),
        }
    }
    let mut text = out.join("\n");
    if transcript.ends_with('\n') {
        text.push('\n');
    }
    Ok(text)
}

fn speaker_number(label: &str) -> Option<u32> {
    label.strip_prefix("Speaker ")?.parse().ok()
}

/// Adds what was recorded later to the end of a transcript, leaving every
/// existing line alone. `offset` is where the new audio starts, in seconds.
/// Speaker detection numbers each run from 1, and a new "Speaker 1" needn't
/// be the earlier one, so numbering continues from the highest in use.
pub fn append(existing: &str, mut segments: Vec<Segment>, offset: f64) -> String {
    let highest = existing
        .lines()
        .filter_map(parse)
        .filter_map(|(_, label, _)| speaker_number(label))
        .max()
        .unwrap_or(0);
    for s in &mut segments {
        s.start += offset;
        if let Some(n) = s.speaker.as_deref().and_then(speaker_number) {
            s.speaker = Some(format!("Speaker {}", n + highest));
        }
    }
    let added = transcribe::format(&segments);
    let added = added.trim_end();
    match (existing.trim_end(), added) {
        ("", _) => added.to_string(),
        (kept, "") => kept.to_string(),
        (kept, _) => format!("{kept}\n{added}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outside_names_become_labels() {
        assert_eq!(
            label_from("Dana Whitfield").as_deref(),
            Some("Dana Whitfield")
        );
        assert_eq!(label_from("dana").as_deref(), Some("Dana"));
        assert_eq!(label_from("Dr. Lee: Ops").as_deref(), Some("Dr Lee Ops"));
        assert_eq!(
            label_from("one two three four five six").as_deref(),
            Some("One two three four five")
        );
        assert_eq!(
            label_from(&"x".repeat(80)).map(|l| l.chars().count()),
            Some(MAX_LABEL_CHARS)
        );
        assert_eq!(label_from(" .:; "), None);
        // Not a letter first: `parse` wouldn't see it as a name.
        assert_eq!(label_from("42"), None);
    }

    const TALK: &str = "[00:01] Manny: Thanks for joining.\n\
        [00:05] Speaker 1: We finished lab testing yesterday: the failover worked.\n\
        [00:09] Speaker 2: Great.\n\
        [00:11] Speaker 2: I will book the change window for December 12.\n\
        [01:02:03] Speaker 1: Rollback is ready.\n";

    fn to(from: &str, to: &str) -> Rename {
        Rename {
            from: from.into(),
            to: to.into(),
        }
    }

    #[test]
    fn lists_voices_with_their_longest_lines() {
        let v = voices(TALK);
        let labels: Vec<&str> = v.iter().map(|x| x.label.as_str()).collect();
        assert_eq!(labels, ["Manny", "Speaker 1", "Speaker 2"]);
        assert!(!v[0].unmatched && v[1].unmatched);
        assert_eq!(v[2].lines, 2);
        assert_eq!(
            v[2].samples[0].text,
            "I will book the change window for December 12."
        );
        assert_eq!(v[2].samples[1].text, "Great.");
        assert!(voices(TALK.replace("Speaker 1", "Remote").as_str())[1].unmatched);
        assert!(voices(TALK.replace("Speaker 1", UNKNOWN).as_str())[1].unmatched);
    }

    #[test]
    fn samples_know_where_they_are_in_the_recording() {
        let v = voices(TALK);
        // Up to the next line, at least long enough to recognize someone.
        let great = &v[2].samples[1];
        assert_eq!((great.start, great.seconds), (Some(9.0), MIN_CLIP));
        let booking = &v[2].samples[0];
        assert_eq!((booking.start, booking.seconds), (Some(11.0), MAX_CLIP));
        // Hours, and the last line.
        let rollback = v[1]
            .samples
            .iter()
            .find(|s| s.text.starts_with("Rollback"))
            .unwrap();
        assert_eq!((rollback.start, rollback.seconds), (Some(3723.0), MAX_CLIP));
        assert_eq!(seconds("[nope] "), None);
    }

    #[test]
    fn long_samples_are_shortened() {
        let v = voices(&format!("[00:01] Speaker 1: {}", "word ".repeat(100)));
        assert!(v[0].samples[0].text.ends_with('…'));
        assert!(v[0].samples[0].text.chars().count() <= SAMPLE_CHARS + 1);
    }

    #[test]
    fn a_transcript_without_speakers_has_no_voices() {
        assert!(voices("").is_empty());
        let plain =
            "[00:01] Let us begin.\n[00:04] One note: the window moved.\n[00:09] Thanks all.\n";
        assert!(voices(plain).is_empty());
        assert!(voices("— speaker change —\nJust pasted text\n").is_empty());
    }

    #[test]
    fn colons_in_sentences_are_not_labels() {
        assert_eq!(parse("[00:01] So, the plan: ship it"), None);
        assert_eq!(parse("[00:01] the plan: ship it"), None);
        assert_eq!(parse("not stamped: at all"), None);
        assert_eq!(
            parse("[00:01] Mary O'Brien: Hello"),
            Some(("[00:01] ", "Mary O'Brien", "Hello"))
        );
    }

    #[test]
    fn renames_only_labels() {
        let text = "[00:05] Speaker 1: Speaker 2 will call Speaker 1 back.\n";
        assert_eq!(
            rename(text, &[to("Speaker 1", "Dana Whitfield")]).unwrap(),
            "[00:05] Dana Whitfield: Speaker 2 will call Speaker 1 back.\n"
        );
    }

    #[test]
    fn swapping_and_merging_voices_work() {
        let swapped = rename(
            TALK,
            &[to("Speaker 1", "Speaker 2"), to("Speaker 2", "Speaker 1")],
        )
        .unwrap();
        assert!(swapped.contains("[00:05] Speaker 2: We finished"));
        assert!(swapped.contains("[00:09] Speaker 1: Great."));
        let merged = rename(TALK, &[to("Speaker 2", "Speaker 1")]).unwrap();
        let v = voices(&merged);
        assert_eq!(v.len(), 2);
        assert_eq!(v[1].lines, 4);
    }

    #[test]
    fn keeps_other_lines_and_skips_blank_names() {
        let text =
            "[00:01] Speaker 1: Hi.\n— speaker change —\nedited by hand\n[00:04] Speaker 2: Hello.";
        assert_eq!(
            rename(text, &[to("Speaker 1", " Ravi "), to("Speaker 2", "  ")]).unwrap(),
            "[00:01] Ravi: Hi.\n— speaker change —\nedited by hand\n[00:04] Speaker 2: Hello."
        );
    }

    #[test]
    fn a_renamed_person_can_be_corrected() {
        let once = rename(TALK, &[to("Speaker 1", "Dana Whitfield")]).unwrap();
        assert!(!voices(&once)[1].unmatched);
        let again = rename(&once, &[to("Dana Whitfield", "Ravi Menon")]).unwrap();
        assert_eq!(voices(&again)[1].label, "Ravi Menon");
    }

    #[test]
    fn names_that_would_break_the_format_are_refused() {
        assert!(rename(TALK, &[to("Speaker 1", "Dana: IT")]).is_err());
        assert!(rename(TALK, &[to("Speaker 1", "Dana\nWhitfield")]).is_err());
        assert!(rename(TALK, &[to("Speaker 1", &"x".repeat(51))]).is_err());
    }

    fn seg(start: f64, speaker: &str, text: &str) -> Segment {
        Segment {
            start,
            speaker: Some(speaker.into()),
            text: text.into(),
            speaker_turn_after: false,
        }
    }

    #[test]
    fn appended_lines_follow_on_and_keep_earlier_work() {
        let kept = "[00:01] Dana Whitfield: Hello.\n[00:30] Speaker 2: Thanks.\n";
        let text = append(
            kept,
            vec![
                seg(2.0, "Speaker 1", "We're back."),
                seg(5.0, "Speaker 2", "Good."),
                seg(8.0, "Manny", "Right."),
            ],
            60.0,
        );
        assert_eq!(
            text,
            "[00:01] Dana Whitfield: Hello.\n[00:30] Speaker 2: Thanks.\n\
             [01:02] Speaker 3: We're back.\n[01:05] Speaker 4: Good.\n[01:08] Manny: Right."
        );
    }

    #[test]
    fn nothing_new_changes_nothing() {
        assert_eq!(
            append("[00:01] Dana: Hello.\n", vec![], 60.0),
            "[00:01] Dana: Hello."
        );
        assert_eq!(
            append("", vec![seg(1.0, "Speaker 1", "Hi.")], 0.0),
            "[00:01] Speaker 1: Hi."
        );
    }
}
