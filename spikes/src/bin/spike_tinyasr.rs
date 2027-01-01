use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result, bail};
use flate2::read::GzDecoder;
use futures_util::StreamExt;
use serde::Deserialize;
use tinyasr::{DEFAULT_BEAM, Models, Transcription, Word};

const MODELS_JSON_URL: &str =
    "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models.json";

#[derive(Debug, Clone, Deserialize)]
struct ManifestEntry {
    languages: Vec<String>,
    model: String,
    version: u32,
}

fn norm_code(code: &str) -> String {
    code.trim().to_ascii_lowercase().replace('_', "-")
}

fn resolve(entries: &[ManifestEntry], lib_version: u32) -> HashMap<String, ManifestEntry> {
    let mut best: HashMap<String, ManifestEntry> = HashMap::new();
    for entry in entries {
        if entry.version > lib_version {
            continue;
        }
        for code in &entry.languages {
            let key = norm_code(code);
            let replace = match best.get(&key) {
                None => true,
                Some(prev) => entry.version > prev.version,
            };
            if replace {
                best.insert(key, entry.clone());
            }
        }
    }
    best
}

fn cache_dir() -> Result<PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .context("could not determine cache directory")?;
    let dir = base.join("govor-spike").join("models");
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

async fn ensure_model(
    client: &reqwest::Client,
    dir: &Path,
    entry: &ManifestEntry,
) -> Result<PathBuf> {
    let gz_name = entry
        .model
        .rsplit('/')
        .next()
        .context("model URL missing filename")?;
    let out_name = gz_name.strip_suffix(".gz").unwrap_or(gz_name);
    let out_path = dir.join(out_name);
    let meta_path = dir.join(format!("{out_name}.meta.json"));

    if out_path.exists()
        && let Ok(raw) = fs::read_to_string(&meta_path)
        && let Ok(meta) = serde_json::from_str::<serde_json::Value>(&raw)
        && meta.get("model").and_then(|v| v.as_str()) == Some(entry.model.as_str())
        && meta.get("version").and_then(|v| v.as_u64()) == Some(u64::from(entry.version))
    {
        return Ok(out_path);
    }

    println!("  downloading {} ...", entry.model);
    let gz_tmp = dir.join(format!("{gz_name}.tmp"));
    let out_tmp = dir.join(format!("{out_name}.tmp"));

    let resp = client.get(&entry.model).send().await?.error_for_status()?;
    let total = resp.content_length().unwrap_or(0);
    let mut downloaded = 0u64;
    let mut file = File::create(&gz_tmp)?;
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk?;
        file.write_all(&bytes)?;
        downloaded += bytes.len() as u64;
    }
    file.flush()?;
    drop(file);
    println!(
        "  downloaded {:.2} MiB (expected {:.2} MiB)",
        downloaded as f64 / 1_048_576.0,
        total as f64 / 1_048_576.0
    );

    let gz_file = File::open(&gz_tmp)?;
    let mut decoder = GzDecoder::new(gz_file);
    let mut out_file = File::create(&out_tmp)?;
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = decoder.read(&mut buf)?;
        if n == 0 {
            break;
        }
        out_file.write_all(&buf[..n])?;
    }
    out_file.flush()?;
    drop(out_file);

    fs::rename(&out_tmp, &out_path)?;
    let _ = fs::remove_file(&gz_tmp);
    fs::write(
        &meta_path,
        serde_json::json!({
            "model": entry.model,
            "version": entry.version,
        })
        .to_string(),
    )?;
    Ok(out_path)
}

fn read_vm_hwm_kb() -> Option<u64> {
    let status = fs::read_to_string("/proc/self/status").ok()?;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmHWM:") {
            return rest.split_whitespace().next()?.parse().ok();
        }
    }
    None
}

fn join_words(words: &[Word]) -> String {
    let mut s = String::new();
    for w in words {
        if !s.is_empty() && !w.join {
            s.push(' ');
        }
        s.push_str(&w.text);
    }
    s
}

fn run_transcription(m: &Models, lang: &str, samples: &[f32]) -> Result<(String, f64, f64)> {
    let mut t = Transcription::new(m, lang, DEFAULT_BEAM).map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut words = Vec::new();
    let chunk_size = 1600; // 100 ms at 16 kHz

    let start = Instant::now();
    for chunk in samples.chunks(chunk_size) {
        t.push(chunk);
        for piece in t.by_ref() {
            words.extend(piece);
        }
    }
    // 250 ms trailing silence
    let tail = vec![0.0f32; 4000];
    let release_start = Instant::now();
    t.push(&tail);
    t.finish();
    for piece in t {
        words.extend(piece);
    }
    let post_release_ms = release_start.elapsed().as_secs_f64() * 1000.0;
    let total_ms = start.elapsed().as_secs_f64() * 1000.0;
    Ok((join_words(&words), total_ms, post_release_ms))
}

#[tokio::main]
async fn main() -> Result<()> {
    let lib_ver = tinyasr::version();
    println!("tinyasr::version() = {lib_ver}");
    if lib_ver != 10 {
        bail!("expected tinyasr version 10, got {lib_ver}");
    }

    let panic_res = std::panic::catch_unwind(|| {
        panic!("simulated asr panic");
    });
    println!("catch_unwind recovery check: caught={}", panic_res.is_err());
    if panic_res.is_ok() {
        bail!("panic was not caught — check panic profile!");
    }

    let client = reqwest::Client::builder()
        .user_agent("govor-spike/0.1")
        .build()?;
    println!("fetching models.json ...");
    let entries: Vec<ManifestEntry> = client
        .get(MODELS_JSON_URL)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let resolved = resolve(&entries, lib_ver);
    println!("resolved {} codes for version <= {lib_ver}", resolved.len());

    let dir = cache_dir()?;
    let vad_path = ensure_model(
        &client,
        &dir,
        resolved.get("silero-vad").context("silero-vad missing")?,
    )
    .await?;
    let par_path = ensure_model(
        &client,
        &dir,
        resolved.get("tinypar").context("tinypar missing")?,
    )
    .await?;
    let hr_path = ensure_model(&client, &dir, resolved.get("hr").context("hr missing")?).await?;
    let en_path = ensure_model(&client, &dir, resolved.get("en").context("en missing")?).await?;

    let load_t0 = Instant::now();
    let mut m_hr = Models::load_file(&hr_path, &vad_path).map_err(|e| anyhow::anyhow!("{e}"))?;
    m_hr.set_para_file(Some(&par_path))
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    m_hr.set_threads(4);
    let hr_load_ms = load_t0.elapsed().as_secs_f64() * 1000.0;
    println!("loaded hr model ({:?}) in {hr_load_ms:.1} ms", m_hr.langs());

    let load_t1 = Instant::now();
    let mut m_en = Models::load_file(&en_path, &vad_path).map_err(|e| anyhow::anyhow!("{e}"))?;
    m_en.set_para_file(Some(&par_path))
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    m_en.set_threads(4);
    let en_load_ms = load_t1.elapsed().as_secs_f64() * 1000.0;
    println!("loaded en model ({:?}) in {en_load_ms:.1} ms", m_en.langs());

    // Synthetic 2s tone/silence smoke input (NOT a speech accuracy test; real WAVs pending from user)
    let synthetic: Vec<f32> = (0..32_000)
        .map(|i| {
            let t = i as f32 / 16_000.0;
            if (0.3..1.4).contains(&t) {
                (t * 220.0 * std::f32::consts::TAU).sin() * 0.1
            } else {
                0.0
            }
        })
        .collect();

    let (hr_text, hr_total, hr_post) = run_transcription(&m_hr, "hr", &synthetic)?;
    println!(
        "synthetic hr smoke: total={hr_total:.1} ms, post_release={hr_post:.1} ms, chars={}",
        hr_text.len()
    );
    let (en_text, en_total, en_post) = run_transcription(&m_en, "en", &synthetic)?;
    println!(
        "synthetic en smoke: total={en_total:.1} ms, post_release={en_post:.1} ms, chars={}",
        en_text.len()
    );

    // Verify optional real WAV argument
    if let Some(wav_arg) = std::env::args().nth(1) {
        let lang = std::env::args().nth(2).unwrap_or_else(|| "hr".to_string());
        let mut reader = hound::WavReader::open(&wav_arg)?;
        let spec = reader.spec();
        let pcm: Vec<f32> = match spec.sample_format {
            hound::SampleFormat::Float => reader
                .samples::<f32>()
                .collect::<std::result::Result<_, _>>()?,
            hound::SampleFormat::Int => reader
                .samples::<i32>()
                .map(|s| s.map(|v| v as f32 / (1i64 << (spec.bits_per_sample - 1)) as f32))
                .collect::<std::result::Result<_, _>>()?,
        };
        let model = if norm_code(&lang) == "en" {
            &m_en
        } else {
            &m_hr
        };
        let (text, total, post) = run_transcription(model, &lang, &pcm)?;
        println!(
            "wav({wav_arg}, lang={lang}): total={total:.1} ms, post_release={post:.1} ms, text={text:?}"
        );
    } else {
        println!("note: no user WAV supplied; real-speech transcription awaits user WAV files");
    }

    if let Some(hwm_kb) = read_vm_hwm_kb() {
        println!(
            "peak RSS (VmHWM, 2 models loaded simultaneously) = {:.1} MiB",
            hwm_kb as f64 / 1024.0
        );
    }
    Ok(())
}
