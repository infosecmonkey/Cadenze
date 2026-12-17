//! Captures the default microphone on its own thread (CoreAudio streams can't
//! move between threads) and appends 16 kHz mono PCM to a file.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, SizedSample};

use super::{AlignedWriter, Downmixer, RATE};
use crate::error::{AppError, AppResult};

pub struct Recorder {
    stop: mpsc::Sender<()>,
    thread: Option<JoinHandle<AppResult<()>>>,
    /// Latest input level (RMS, 0–1) as f32 bits.
    level: Arc<AtomicU32>,
    /// 16 kHz samples written this session.
    written: Arc<AtomicU64>,
    pub device: String,
}

impl Recorder {
    /// Starts recording, appending to `pcm`. Fails fast if no microphone is
    /// available or access is denied.
    pub fn start(pcm: PathBuf) -> AppResult<Recorder> {
        let (stop_tx, stop_rx) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::channel::<AppResult<String>>();
        let level = Arc::new(AtomicU32::new(0));
        let written = Arc::new(AtomicU64::new(0));
        let (lvl, wr) = (level.clone(), written.clone());
        let thread = std::thread::spawn(move || run(pcm, stop_rx, ready_tx, lvl, wr));
        let device = ready_rx
            .recv()
            .map_err(|_| AppError::Validation("The recorder stopped unexpectedly".into()))??;
        Ok(Recorder {
            stop: stop_tx,
            thread: Some(thread),
            level,
            written,
            device,
        })
    }

    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }

    pub fn seconds(&self) -> f64 {
        self.written.load(Ordering::Relaxed) as f64 / f64::from(RATE)
    }

    /// Stops capture and waits until everything is on disk.
    pub fn stop(mut self) -> AppResult<()> {
        let _ = self.stop.send(());
        match self.thread.take().map(JoinHandle::join) {
            Some(Ok(result)) => result,
            Some(Err(_)) => Err(AppError::Validation("The recorder crashed".into())),
            None => Ok(()),
        }
    }
}

fn mic_error(e: impl std::fmt::Display) -> AppError {
    AppError::Validation(format!(
        "Couldn't use the microphone ({e}). Check System Settings → Privacy & Security → Microphone."
    ))
}

fn run(
    pcm: PathBuf,
    stop: mpsc::Receiver<()>,
    ready: mpsc::Sender<AppResult<String>>,
    level: Arc<AtomicU32>,
    written: Arc<AtomicU64>,
) -> AppResult<()> {
    let setup = (|| -> AppResult<_> {
        let host = cpal::default_host();
        let device = host
            .default_input_device()
            .ok_or_else(|| mic_error("no input device"))?;
        let name = device
            .description()
            .map(|d| d.to_string())
            .unwrap_or_else(|_| "Microphone".into());
        let supported = device.default_input_config().map_err(mic_error)?;
        let format = supported.sample_format();
        let config = supported.config();
        let file = AlignedWriter::open(&pcm)?;
        Ok((device, name, format, config, file))
    })();
    let (device, name, format, config, mut file) = match setup {
        Ok(v) => v,
        Err(e) => {
            let _ = ready.send(Err(e));
            return Ok(());
        }
    };

    // The audio callback only converts and hands off; the file is written here.
    let (tx, rx) = mpsc::sync_channel::<Vec<f32>>(64);
    let mut mixer = Downmixer::new(config.sample_rate, config.channels);
    let on_data = move |data: &[f32]| {
        let mut out = Vec::with_capacity(data.len() / 2);
        mixer.process(data, &mut out);
        let _ = tx.try_send(out);
    };
    let built = match format {
        SampleFormat::F32 => build::<f32>(&device, &config, on_data),
        SampleFormat::I16 => build::<i16>(&device, &config, on_data),
        SampleFormat::U16 => build::<u16>(&device, &config, on_data),
        SampleFormat::I32 => build::<i32>(&device, &config, on_data),
        other => Err(mic_error(format!("unsupported sample format {other:?}"))),
    };
    let stream = match built.and_then(|s| s.play().map_err(mic_error).map(|_| s)) {
        Ok(s) => s,
        Err(e) => {
            let _ = ready.send(Err(e));
            return Ok(());
        }
    };
    let _ = ready.send(Ok(name));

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
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    drop(stream);
    // Drain what the callback produced before the stream stopped.
    while let Ok(chunk) = rx.try_recv() {
        file.write(&chunk)?;
    }
    written.store(file.samples(), Ordering::Relaxed);
    file.finish()?;
    level.store(0, Ordering::Relaxed);
    result
}

fn build<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    mut on_data: impl FnMut(&[f32]) + Send + 'static,
) -> AppResult<cpal::Stream>
where
    T: SizedSample,
    f32: cpal::FromSample<T>,
{
    device
        .build_input_stream::<T, _, _>(
            *config,
            move |data: &[T], _| {
                let floats: Vec<f32> = data
                    .iter()
                    .map(|s| <f32 as cpal::FromSample<T>>::from_sample_(*s))
                    .collect();
                on_data(&floats);
            },
            |e| eprintln!("microphone error: {e}"),
            None,
        )
        .map_err(mic_error)
}

#[cfg(test)]
mod tests {
    /// Needs a real microphone: `cargo test -- --ignored record_one_second`.
    #[test]
    #[ignore]
    fn record_one_second() {
        let pcm = std::env::temp_dir().join(format!("fm-mic-{}.pcm", crate::util::new_id()));
        let r = super::Recorder::start(pcm.clone()).unwrap();
        std::thread::sleep(std::time::Duration::from_secs(1));
        let secs = r.seconds();
        r.stop().unwrap();
        assert!(secs > 0.5, "{secs}");
        assert!(std::fs::metadata(&pcm).unwrap().len() > 16_000);
    }
}
