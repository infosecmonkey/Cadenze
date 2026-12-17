//! System audio on macOS through ScreenCaptureKit: what the Mac plays, i.e.
//! the remote side of a Teams/Zoom call, without a loopback driver.
//! Cadenze's own sounds are excluded. Needs the "Screen & System Audio
//! Recording" permission; video is captured at a token 2×2 pixels, 1 fps,
//! only because ScreenCaptureKit requires a display filter.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;

use screencapturekit::prelude::*;

use super::{AlignedWriter, Downmixer, RATE};
use crate::error::{AppError, AppResult};

const CAPTURE_RATE: u32 = 48_000;

pub struct SystemCapture {
    stop: mpsc::Sender<()>,
    thread: Option<JoinHandle<AppResult<()>>>,
    level: Arc<AtomicU32>,
    written: Arc<AtomicU64>,
}

fn permission_error(e: impl std::fmt::Display) -> AppError {
    AppError::Validation(format!(
        "System audio isn't available ({e}). Allow Cadenze under System Settings → \
         Privacy & Security → Screen & System Audio Recording, then restart the app. \
         Recording continues with the microphone only."
    ))
}

struct AudioOut {
    tx: mpsc::SyncSender<Vec<f32>>,
    mixer: Mutex<Downmixer>,
}

impl SCStreamOutputTrait for AudioOut {
    fn did_output_sample_buffer(&self, sample: CMSampleBuffer, kind: SCStreamOutputType) {
        if kind != SCStreamOutputType::Audio {
            return;
        }
        let Ok(list) = sample.audio_buffer_list() else {
            return;
        };
        // Float32, one buffer per channel (we ask for mono; average if not).
        let channels: Vec<Vec<f32>> = list
            .iter()
            .map(|b| {
                b.data()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|c| f32::from_ne_bytes(*c))
                    .collect()
            })
            .collect();
        let Some(len) = channels.iter().map(Vec::len).min() else {
            return;
        };
        let mono: Vec<f32> = (0..len)
            .map(|i| channels.iter().map(|c| c[i]).sum::<f32>() / channels.len() as f32)
            .collect();
        let mut out = Vec::with_capacity(mono.len() / 3 + 1);
        if let Ok(mut m) = self.mixer.lock() {
            m.process(&mono, &mut out);
        }
        let _ = self.tx.try_send(out);
    }
}

/// ScreenCaptureKit drops (and logs) frames with no handler; take them quietly.
struct IgnoreVideo;

impl SCStreamOutputTrait for IgnoreVideo {
    fn did_output_sample_buffer(&self, _sample: CMSampleBuffer, _kind: SCStreamOutputType) {}
}

impl SystemCapture {
    pub fn start(pcm: PathBuf) -> AppResult<SystemCapture> {
        let (stop_tx, stop_rx) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::channel::<AppResult<()>>();
        let level = Arc::new(AtomicU32::new(0));
        let written = Arc::new(AtomicU64::new(0));
        let (lvl, wr) = (level.clone(), written.clone());
        let thread = std::thread::spawn(move || run(pcm, stop_rx, ready_tx, lvl, wr));
        ready_rx.recv().map_err(|_| {
            AppError::Validation("System audio capture stopped unexpectedly".into())
        })??;
        Ok(SystemCapture {
            stop: stop_tx,
            thread: Some(thread),
            level,
            written,
        })
    }

    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }

    pub fn seconds(&self) -> f64 {
        self.written.load(Ordering::Relaxed) as f64 / f64::from(RATE)
    }

    pub fn stop(mut self) -> AppResult<()> {
        let _ = self.stop.send(());
        match self.thread.take().map(JoinHandle::join) {
            Some(Ok(result)) => result,
            Some(Err(_)) => Err(AppError::Validation("System audio capture crashed".into())),
            None => Ok(()),
        }
    }
}

fn run(
    pcm: PathBuf,
    stop: mpsc::Receiver<()>,
    ready: mpsc::Sender<AppResult<()>>,
    level: Arc<AtomicU32>,
    written: Arc<AtomicU64>,
) -> AppResult<()> {
    let (tx, rx) = mpsc::sync_channel::<Vec<f32>>(128);
    let setup = (|| -> AppResult<(SCStream, AlignedWriter)> {
        let content = SCShareableContent::get().map_err(permission_error)?;
        let display = content
            .displays()
            .into_iter()
            .next()
            .ok_or_else(|| permission_error("no display"))?;
        let filter = SCContentFilter::create()
            .with_display(&display)
            .with_excluding_windows(&[])
            .build()
            .map_err(permission_error)?;
        let config = SCStreamConfiguration::new()
            .with_width(2)
            .with_height(2)
            .with_minimum_frame_interval(&CMTime::new(1, 1))
            .with_shows_cursor(false)
            .with_captures_audio(true)
            .with_excludes_current_process_audio(true)
            .with_sample_rate(CAPTURE_RATE as i32)
            .with_channel_count(1);
        let mut stream = SCStream::new(&filter, &config).map_err(permission_error)?;
        stream
            .add_output_handler(IgnoreVideo, SCStreamOutputType::Screen)
            .map_err(permission_error)?;
        stream
            .add_output_handler(
                AudioOut {
                    tx,
                    mixer: Mutex::new(Downmixer::new(CAPTURE_RATE, 1)),
                },
                SCStreamOutputType::Audio,
            )
            .map_err(permission_error)?;
        let file = AlignedWriter::open(&pcm)?;
        stream.start_capture().map_err(permission_error)?;
        Ok((stream, file))
    })();
    let (stream, mut file) = match setup {
        Ok(v) => v,
        Err(e) => {
            let _ = ready.send(Err(e));
            return Ok(());
        }
    };
    let _ = ready.send(Ok(()));

    let mut result = Ok(());
    loop {
        if stop.try_recv().is_ok() {
            break;
        }
        match rx.recv_timeout(std::time::Duration::from_millis(100)) {
            Ok(chunk) => {
                if !chunk.is_empty() {
                    let rms =
                        (chunk.iter().map(|s| s * s).sum::<f32>() / chunk.len() as f32).sqrt();
                    level.store(rms.min(1.0).to_bits(), Ordering::Relaxed);
                }
                if let Err(e) = file.write(&chunk) {
                    result = Err(e.into());
                    break;
                }
                written.store(file.samples(), Ordering::Relaxed);
            }
            // Nothing playing: no buffers arrive. The writer pads the gap later.
            Err(mpsc::RecvTimeoutError::Timeout) => level.store(0, Ordering::Relaxed),
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    let _ = stream.stop_capture();
    drop(stream);
    while let Ok(chunk) = rx.try_recv() {
        file.write(&chunk)?;
    }
    written.store(file.samples(), Ordering::Relaxed);
    file.finish()?;
    level.store(0, Ordering::Relaxed);
    result
}

#[cfg(test)]
mod tests {
    /// Needs the Screen & System Audio Recording permission for the process
    /// running the test. Plays a phrase with `say` while capturing:
    /// `cargo test -- --ignored captures_system_audio`
    #[test]
    #[ignore]
    fn captures_system_audio() {
        let pcm = std::env::temp_dir().join(format!("fm-sys-{}.pcm", crate::util::new_id()));
        let cap = super::SystemCapture::start(pcm.clone()).unwrap();
        std::process::Command::new("say")
            .arg("System audio check")
            .status()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        let secs = cap.seconds();
        cap.stop().unwrap();
        assert!(secs > 0.5, "{secs}");
        let audio = super::super::from_i16(&std::fs::read(&pcm).unwrap());
        let peak = audio.iter().fold(0f32, |m, s| m.max(s.abs()));
        assert!(peak > 0.01, "captured only silence (peak {peak})");
    }
}
