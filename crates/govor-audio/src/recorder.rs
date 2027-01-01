use std::fs::{self, File};
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// Crash-safe incremental 16-bit PCM mono WAV writer.
/// Periodically rewrites the RIFF/data headers so killing the process mid-recording
/// still leaves a valid readable WAV file on disk.
pub struct CrashSafeWavWriter {
    path: PathBuf,
    writer: BufWriter<File>,
    sample_rate: u32,
    samples_written: u32,
    since_last_flush: u32,
}

impl CrashSafeWavWriter {
    pub fn create(path: impl AsRef<Path>, sample_rate: u32) -> std::io::Result<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut writer = BufWriter::new(File::create(&path)?);
        Self::write_header(&mut writer, sample_rate, 0)?;
        writer.flush()?;
        Ok(Self {
            path,
            writer,
            sample_rate,
            samples_written: 0,
            since_last_flush: 0,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn samples_written(&self) -> u32 {
        self.samples_written
    }

    fn write_header(
        w: &mut (impl Write + Seek),
        sample_rate: u32,
        samples: u32,
    ) -> std::io::Result<()> {
        let data_bytes = samples.saturating_mul(2);
        let riff_size = data_bytes.saturating_add(36);
        w.seek(SeekFrom::Start(0))?;
        w.write_all(b"RIFF")?;
        w.write_all(&riff_size.to_le_bytes())?;
        w.write_all(b"WAVEfmt ")?;
        w.write_all(&16u32.to_le_bytes())?;
        w.write_all(&1u16.to_le_bytes())?; // PCM
        w.write_all(&1u16.to_le_bytes())?; // mono
        w.write_all(&sample_rate.to_le_bytes())?;
        w.write_all(&(sample_rate.saturating_mul(2)).to_le_bytes())?;
        w.write_all(&2u16.to_le_bytes())?; // block align
        w.write_all(&16u16.to_le_bytes())?; // bits per sample
        w.write_all(b"data")?;
        w.write_all(&data_bytes.to_le_bytes())?;
        w.seek(SeekFrom::End(0))?;
        Ok(())
    }

    pub fn append(&mut self, samples: &[f32]) -> std::io::Result<()> {
        for &s in samples {
            let clamped = s.clamp(-1.0, 1.0);
            let i = (clamped * i16::MAX as f32) as i16;
            self.writer.write_all(&i.to_le_bytes())?;
        }
        self.samples_written = self.samples_written.saturating_add(samples.len() as u32);
        self.since_last_flush = self.since_last_flush.saturating_add(samples.len() as u32);
        // Flush and update WAV header every ~250 ms at 16 kHz (4000 samples).
        if self.since_last_flush >= self.sample_rate / 4 {
            self.sync_header()?;
        }
        Ok(())
    }

    pub fn sync_header(&mut self) -> std::io::Result<()> {
        self.writer.flush()?;
        Self::write_header(&mut self.writer, self.sample_rate, self.samples_written)?;
        self.writer.flush()?;
        self.since_last_flush = 0;
        Ok(())
    }

    pub fn finish(mut self) -> std::io::Result<PathBuf> {
        self.sync_header()?;
        Ok(self.path.clone())
    }
}

impl Drop for CrashSafeWavWriter {
    fn drop(&mut self) {
        let _ = self.sync_header();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incremental_wav_is_readable_after_partial_writes() {
        let dir = std::env::temp_dir().join(format!("govor-wav-test-{}", std::process::id()));
        let path = dir.join("rec.wav");
        {
            let mut w = CrashSafeWavWriter::create(&path, 16_000).unwrap();
            let chunk = vec![0.1f32; 4000];
            w.append(&chunk).unwrap();
            // Drop without calling finish (simulating crash after header flush).
        }
        let r = hound::WavReader::open(&path).unwrap();
        assert_eq!(r.len(), 4000);
        let _ = fs::remove_dir_all(&dir);
    }
}
