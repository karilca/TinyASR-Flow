use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use pulseaudio::{Client, protocol};

struct IncrementalWav {
    file: BufWriter<File>,
    samples_written: u32,
    sample_rate: u32,
}

impl IncrementalWav {
    fn create(path: &str, sample_rate: u32) -> Result<Self> {
        let mut f = BufWriter::new(File::create(path)?);
        Self::write_header(&mut f, sample_rate, 0)?;
        Ok(Self {
            file: f,
            samples_written: 0,
            sample_rate,
        })
    }

    fn write_header(w: &mut (impl Write + Seek), sample_rate: u32, samples: u32) -> Result<()> {
        let data_bytes = samples * 2;
        let riff_size = 36 + data_bytes;
        w.seek(SeekFrom::Start(0))?;
        w.write_all(b"RIFF")?;
        w.write_all(&riff_size.to_le_bytes())?;
        w.write_all(b"WAVEfmt ")?;
        w.write_all(&16u32.to_le_bytes())?;
        w.write_all(&1u16.to_le_bytes())?; // PCM
        w.write_all(&1u16.to_le_bytes())?; // mono
        w.write_all(&sample_rate.to_le_bytes())?;
        w.write_all(&(sample_rate * 2).to_le_bytes())?; // byte rate
        w.write_all(&2u16.to_le_bytes())?; // block align
        w.write_all(&16u16.to_le_bytes())?; // bits per sample
        w.write_all(b"data")?;
        w.write_all(&data_bytes.to_le_bytes())?;
        w.seek(SeekFrom::End(0))?;
        Ok(())
    }

    fn append_f32(&mut self, samples: &[f32]) -> Result<()> {
        for &s in samples {
            let clamped = s.clamp(-1.0, 1.0);
            let i = (clamped * i16::MAX as f32) as i16;
            self.file.write_all(&i.to_le_bytes())?;
        }
        self.samples_written += samples.len() as u32;
        Ok(())
    }

    fn sync_header(&mut self) -> Result<()> {
        self.file.flush()?;
        Self::write_header(&mut self.file, self.sample_rate, self.samples_written)?;
        self.file.flush()?;
        Ok(())
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let client = Client::from_env(c"govor-spike-audio")
        .context("failed to connect to PulseAudio/PipeWire-Pulse")?;
    let info = client.server_info().await?;
    println!(
        "connected audio server: {:?} (default source: {:?})",
        info.server_name, info.default_source_name
    );

    let sources = client.list_sources().await?;
    println!("found {} sources:", sources.len());
    for s in &sources {
        println!(
            "  [{}] {:?} ({} Hz, {} ch)",
            s.index, s.name, s.sample_spec.sample_rate, s.sample_spec.channels
        );
    }

    let sample_rate = 16_000u32;
    let params = protocol::RecordStreamParams {
        sample_spec: protocol::SampleSpec {
            format: protocol::SampleFormat::Float32Le,
            sample_rate,
            channels: 1,
        },
        channel_map: protocol::ChannelMap::new([protocol::ChannelPosition::Mono]),
        buffer_attr: protocol::stream::BufferAttr {
            fragment_size: 1600, // 25 ms at 16 kHz mono f32le
            ..Default::default()
        },
        flags: protocol::stream::StreamFlags {
            adjust_latency: true,
            ..Default::default()
        },
        ..Default::default()
    };

    let captured = Arc::new(Mutex::new(Vec::<f32>::new()));
    let captured_cb = Arc::clone(&captured);
    let first_sample_at = Arc::new(Mutex::new(None::<Instant>));
    let first_cb = Arc::clone(&first_sample_at);

    let t0 = Instant::now();
    let stream = client
        .create_record_stream(params, move |bytes: &[u8]| {
            let mut guard = first_cb.lock().unwrap_or_else(|e| e.into_inner());
            if guard.is_none() {
                *guard = Some(Instant::now());
            }
            drop(guard);
            let mut out = captured_cb.lock().unwrap_or_else(|e| e.into_inner());
            for chunk in bytes.chunks_exact(4) {
                out.push(f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
            }
        })
        .await?;

    tokio::time::timeout(Duration::from_secs(3), stream.started())
        .await
        .context("timed out waiting for stream start")??;
    let start_ms = t0.elapsed().as_secs_f64() * 1000.0;
    println!("record stream started in {start_ms:.1} ms");

    tokio::time::sleep(Duration::from_millis(1000)).await;
    stream.delete().await?;

    let first_ms = first_sample_at
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .map(|t| t.duration_since(t0).as_secs_f64() * 1000.0)
        .unwrap_or(-1.0);
    let samples = captured.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let rms = if samples.is_empty() {
        0.0
    } else {
        (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
    };

    let wav_path = "/tmp/govor-spike-audio.wav";
    let mut wav = IncrementalWav::create(wav_path, sample_rate)?;
    wav.append_f32(&samples)?;
    wav.sync_header()?;
    drop(wav);

    let verified = hound::WavReader::open(wav_path)?;
    println!(
        "captured {} samples ({:.2} s), first_audio={first_ms:.1} ms, rms={rms:.5}, hound_verified_len={}",
        samples.len(),
        samples.len() as f64 / sample_rate as f64,
        verified.len()
    );
    Ok(())
}
