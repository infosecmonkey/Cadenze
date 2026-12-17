//! Ogg Opus files (RFC 7845), 16 kHz mono speech at 24 kbit/s.

use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;

use audiopus::coder::{Decoder, Encoder};
use audiopus::{Application, Bitrate, Channels, SampleRate, Signal};
use ogg::{PacketReader, PacketWriteEndInfo, PacketWriter};

use super::RATE;
use crate::error::{AppError, AppResult};

/// 20 ms frames.
const FRAME: usize = (RATE as usize) / 50;
/// Ogg Opus granule positions always count 48 kHz samples.
const GRANULE_PER_SAMPLE: u64 = 48_000 / RATE as u64;
/// Encoder look-ahead to skip on playback (RFC 7845 recommends ~6.5 ms).
const PRE_SKIP: u16 = 312;
const SERIAL: u32 = 0x464d_4545; // "FMEE"

fn opus_error(e: audiopus::Error) -> AppError {
    AppError::Validation(format!("Audio encoding failed: {e}"))
}

fn head() -> Vec<u8> {
    let mut h = b"OpusHead".to_vec();
    h.push(1); // version
    h.push(1); // channels
    h.extend(PRE_SKIP.to_le_bytes());
    h.extend(RATE.to_le_bytes()); // original input rate
    h.extend(0i16.to_le_bytes()); // output gain
    h.push(0); // channel mapping family
    h
}

fn tags() -> Vec<u8> {
    let vendor = b"Cadenze";
    let mut t = b"OpusTags".to_vec();
    t.extend((vendor.len() as u32).to_le_bytes());
    t.extend(vendor);
    t.extend(0u32.to_le_bytes()); // no user comments
    t
}

pub fn encode_file(samples: &[f32], path: &Path) -> AppResult<()> {
    let mut enc =
        Encoder::new(SampleRate::Hz16000, Channels::Mono, Application::Voip).map_err(opus_error)?;
    enc.set_bitrate(Bitrate::BitsPerSecond(24_000))
        .map_err(opus_error)?;
    enc.set_signal(Signal::Voice).map_err(opus_error)?;

    let mut w = PacketWriter::new(BufWriter::new(File::create(path)?));
    w.write_packet(head(), SERIAL, PacketWriteEndInfo::EndPage, 0)?;
    w.write_packet(tags(), SERIAL, PacketWriteEndInfo::EndPage, 0)?;

    let frames = samples.len().div_ceil(FRAME).max(1);
    let mut out = vec![0u8; 4000];
    let mut frame = vec![0f32; FRAME];
    for i in 0..frames {
        let start = i * FRAME;
        let end = (start + FRAME).min(samples.len());
        frame.fill(0.0);
        frame[..end.saturating_sub(start)].copy_from_slice(&samples[start.min(end)..end]);
        let len = enc.encode_float(&frame, &mut out).map_err(opus_error)?;
        let last = i + 1 == frames;
        // The final granule is the true length, so padding is trimmed on decode.
        let granule = if last {
            samples.len() as u64 * GRANULE_PER_SAMPLE + u64::from(PRE_SKIP)
        } else {
            ((i + 1) * FRAME) as u64 * GRANULE_PER_SAMPLE + u64::from(PRE_SKIP)
        };
        let info = if last {
            PacketWriteEndInfo::EndStream
        } else {
            PacketWriteEndInfo::NormalPacket
        };
        w.write_packet(out[..len].to_vec(), SERIAL, info, granule)?;
    }
    Ok(())
}

/// Packets decoded before a range, so the decoder has settled by its start.
const PREROLL_PACKETS: usize = 5;

/// Decodes `seconds` of audio from `start`, without decoding what's before it,
/// so playing a moment from a long meeting stays quick. Past the end, it
/// simply returns what there is.
pub fn decode_range(path: &Path, start: f64, seconds: f64) -> AppResult<Vec<f32>> {
    let mut reader = PacketReader::new(BufReader::new(File::open(path)?));
    let mut dec = Decoder::new(SampleRate::Hz16000, Channels::Mono).map_err(opus_error)?;
    let bad = |m: &str| AppError::Validation(format!("The recording is unreadable: {m}"));
    let skip = usize::from(PRE_SKIP) / GRANULE_PER_SAMPLE as usize;
    let first_sample = (start.max(0.0) * f64::from(RATE)) as usize + skip;
    let len = (seconds.max(0.0) * f64::from(RATE)) as usize;
    let first_packet = first_sample / FRAME;
    let last_packet = (first_sample + len).div_ceil(FRAME);
    let mut samples = Vec::with_capacity(len + FRAME);
    let mut buf = vec![0f32; 5760];
    let mut index = 0;
    while let Some(packet) = reader.read_packet().map_err(|e| bad(&e.to_string()))? {
        index += 1;
        if index <= 2 {
            continue; // OpusHead, OpusTags
        }
        let n = index - 3;
        if n + PREROLL_PACKETS < first_packet {
            continue;
        }
        if n >= last_packet {
            break;
        }
        let decoded = dec
            .decode_float(
                Some(packet.data.as_slice().try_into().map_err(opus_error)?),
                buf.as_mut_slice().try_into().map_err(opus_error)?,
                false,
            )
            .map_err(opus_error)?;
        if n >= first_packet {
            samples.extend_from_slice(&buf[..decoded]);
        }
    }
    let offset = first_sample - first_packet * FRAME;
    Ok(samples
        .get(offset.min(samples.len())..)
        .map(|s| s[..len.min(s.len())].to_vec())
        .unwrap_or_default())
}

/// Decodes a file written by `encode_file` back to 16 kHz mono samples.
pub fn decode_file(path: &Path) -> AppResult<Vec<f32>> {
    let mut reader = PacketReader::new(BufReader::new(File::open(path)?));
    let mut dec = Decoder::new(SampleRate::Hz16000, Channels::Mono).map_err(opus_error)?;
    let bad = |m: &str| AppError::Validation(format!("The recording is unreadable: {m}"));
    let mut samples = Vec::new();
    let mut buf = vec![0f32; 5760];
    let mut index = 0;
    let mut final_granule = 0;
    while let Some(packet) = reader.read_packet().map_err(|e| bad(&e.to_string()))? {
        index += 1;
        if index <= 2 {
            continue; // OpusHead, OpusTags
        }
        final_granule = packet.absgp_page();
        let n = dec
            .decode_float(
                Some(packet.data.as_slice().try_into().map_err(opus_error)?),
                buf.as_mut_slice().try_into().map_err(opus_error)?,
                false,
            )
            .map_err(opus_error)?;
        samples.extend_from_slice(&buf[..n]);
    }
    // Trim the encoder delay at the start and the padding at the end.
    let skip = usize::from(PRE_SKIP) / GRANULE_PER_SAMPLE as usize;
    let total = (final_granule.saturating_sub(u64::from(PRE_SKIP)) / GRANULE_PER_SAMPLE) as usize;
    let end = (skip + total).min(samples.len());
    Ok(samples
        .get(skip..end)
        .map(<[f32]>::to_vec)
        .unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_range_matches_the_same_stretch_of_the_whole_file() {
        let path = std::env::temp_dir().join(format!("fm-range-{}.opus", crate::util::new_id()));
        let tone: Vec<f32> = (0..16_000 * 6)
            .map(|i| (i as f32 * 0.05).sin() * 0.4)
            .collect();
        encode_file(&tone, &path).unwrap();
        let whole = decode_file(&path).unwrap();
        let range = decode_range(&path, 2.5, 1.0).unwrap();
        assert_eq!(range.len(), 16_000);
        let from = 40_000;
        let error: f32 = range
            .iter()
            .zip(&whole[from..])
            .map(|(a, b)| (a - b).abs())
            .sum::<f32>()
            / range.len() as f32;
        assert!(error < 0.02, "{error}");
        // Near the end: what there is. Past the end: nothing.
        assert!(decode_range(&path, 5.5, 3.0).unwrap().len() <= 8_400);
        assert!(decode_range(&path, 60.0, 3.0).unwrap().is_empty());
        std::fs::remove_file(path).unwrap();
    }
}
