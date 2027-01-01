use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use directories::ProjectDirs;
use flate2::read::GzDecoder;
use futures_util::StreamExt;
use govor_core::models_manifest::{
    ManifestEntry, ResolvedModel, normalize_lang_code, resolve, unpacked_filename,
};
use reqwest::header::RANGE;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tracing::{info, warn};

pub const MODELS_JSON_URL: &str =
    "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models.json";
const MANIFEST_REFRESH_SECS: u64 = 24 * 60 * 60;
const MAX_DOWNLOAD_RETRIES: u32 = 3;

#[derive(Debug, Error)]
pub enum ManagerError {
    #[error("could not determine model storage directory")]
    NoDataDir,
    #[error("network error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("model code `{0}` is not available for TinyASR version {1}")]
    ModelUnavailable(String, u32),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedManifest {
    fetched_unix_secs: u64,
    app_lib_version: u32,
    entries: Vec<ManifestEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelMeta {
    pub model: String,
    pub version: u32,
    pub size_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct DownloadProgress {
    pub filename: String,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub phase: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelStatus {
    Ready(PathBuf),
    UpdateAvailable {
        current: PathBuf,
        target_url: String,
    },
    Missing,
}

/// Manages fetching/caching `models.json`, resolving per-code models for
/// `tinyasr::version()`, resumable HTTPS downloads, atomic unpacking, and GC.
#[derive(Debug, Clone)]
pub struct ModelManager {
    models_dir: PathBuf,
    manifest_path: PathBuf,
}

impl ModelManager {
    pub fn default_location() -> Result<Self, ManagerError> {
        let dirs = ProjectDirs::from("dev", "govor", "Govor").ok_or(ManagerError::NoDataDir)?;
        let models_dir = dirs.data_local_dir().join("models");
        Self::new(models_dir)
    }

    pub fn new(models_dir: PathBuf) -> Result<Self, ManagerError> {
        fs::create_dir_all(&models_dir)?;
        let manifest_path = models_dir.join("models.json");
        Ok(Self {
            models_dir,
            manifest_path,
        })
    }

    pub fn models_dir(&self) -> &Path {
        &self.models_dir
    }

    fn now_secs() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }

    pub fn load_cached_manifest(&self) -> Option<Vec<ManifestEntry>> {
        let raw = fs::read_to_string(&self.manifest_path).ok()?;
        let cached: CachedManifest = serde_json::from_str(&raw).ok()?;
        Some(cached.entries)
    }

    pub fn manifest_needs_refresh(&self) -> bool {
        let Ok(raw) = fs::read_to_string(&self.manifest_path) else {
            return true;
        };
        let Ok(cached) = serde_json::from_str::<CachedManifest>(&raw) else {
            return true;
        };
        let age = Self::now_secs().saturating_sub(cached.fetched_unix_secs);
        age >= MANIFEST_REFRESH_SECS || cached.app_lib_version != tinyasr::version()
    }

    /// Fetches `models.json` when missing/stale (or forced), falling back to cache on error.
    pub async fn fetch_manifest(&self, force: bool) -> Result<Vec<ManifestEntry>, ManagerError> {
        if !force
            && !self.manifest_needs_refresh()
            && let Some(entries) = self.load_cached_manifest()
        {
            return Ok(entries);
        }

        let client = reqwest::Client::builder()
            .user_agent(concat!("govor/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(30))
            .build()?;

        match client.get(MODELS_JSON_URL).send().await {
            Ok(resp) => {
                let entries: Vec<ManifestEntry> = resp.error_for_status()?.json().await?;
                let cached = CachedManifest {
                    fetched_unix_secs: Self::now_secs(),
                    app_lib_version: tinyasr::version(),
                    entries: entries.clone(),
                };
                let tmp = self.models_dir.join("models.json.tmp");
                fs::write(&tmp, serde_json::to_vec_pretty(&cached)?)?;
                fs::rename(&tmp, &self.manifest_path)?;
                Ok(entries)
            }
            Err(err) => {
                if let Some(entries) = self.load_cached_manifest() {
                    warn!(%err, "manifest fetch failed; using cached manifest");
                    Ok(entries)
                } else {
                    Err(ManagerError::Http(err))
                }
            }
        }
    }

    /// Resolves all codes compatible with the vendored `tinyasr::version()`.
    pub fn resolve_entries(&self, entries: &[ManifestEntry]) -> HashMap<String, ResolvedModel> {
        resolve(entries, tinyasr::version())
    }

    fn meta_path(&self, unpacked_path: &Path) -> PathBuf {
        let name = unpacked_path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        self.models_dir.join(format!("{name}.meta.json"))
    }

    pub fn read_meta(&self, unpacked_path: &Path) -> Option<ModelMeta> {
        let raw = fs::read_to_string(self.meta_path(unpacked_path)).ok()?;
        serde_json::from_str(&raw).ok()
    }

    pub fn local_path_for_url(&self, url: &str) -> PathBuf {
        self.models_dir.join(unpacked_filename(url))
    }

    /// Returns whether a resolved model file is ready, needs update, or is missing.
    /// Enforces `saved.version <= tinyasr::version()` to guard against downgrades.
    pub fn status_for(&self, model: &ResolvedModel) -> ModelStatus {
        let path = self.local_path_for_url(&model.url);
        if !path.exists() {
            return ModelStatus::Missing;
        }
        let Some(meta) = self.read_meta(&path) else {
            return ModelStatus::Missing;
        };
        if meta.version > tinyasr::version() {
            return ModelStatus::Missing;
        }
        if meta.model == model.url && meta.version == model.version {
            ModelStatus::Ready(path)
        } else {
            ModelStatus::UpdateAvailable {
                current: path,
                target_url: model.url.clone(),
            }
        }
    }

    /// Lists all downloaded model files present on disk with sizes.
    pub fn local_files_summary(&self) -> Vec<(String, u64, Option<u32>)> {
        let mut out = Vec::new();
        let Ok(rd) = fs::read_dir(&self.models_dir) else {
            return out;
        };
        for entry in rd.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if name.ends_with(".meta.json") || name.ends_with(".tmp") || name == "models.json" {
                continue;
            }
            if !path.is_file() {
                continue;
            }
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            let ver = self.read_meta(&path).map(|m| m.version);
            out.push((name, size, ver));
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    /// Downloads and atomically unpacks a resolved model with HTTP `Range` resume and retries.
    pub async fn ensure_model(
        &self,
        model: &ResolvedModel,
        progress: &(dyn Fn(DownloadProgress) + Send + Sync),
    ) -> Result<PathBuf, ManagerError> {
        let out_path = self.local_path_for_url(&model.url);
        if matches!(self.status_for(model), ModelStatus::Ready(_)) {
            return Ok(out_path);
        }

        let gz_name = model.url.rsplit('/').next().unwrap_or("model.gz");
        let gz_partial = self.models_dir.join(format!("{gz_name}.partial"));
        let out_tmp = self
            .models_dir
            .join(format!("{}.tmp", unpacked_filename(&model.url)));

        let client = reqwest::Client::builder()
            .user_agent(concat!("govor/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(120))
            .build()?;

        let mut last_err: Option<ManagerError> = None;
        for attempt in 0..MAX_DOWNLOAD_RETRIES {
            match self
                .download_with_resume(&client, &model.url, &gz_partial, gz_name, progress)
                .await
            {
                Ok(()) => {
                    last_err = None;
                    break;
                }
                Err(e) => {
                    warn!(attempt, %e, "model download attempt failed");
                    last_err = Some(e);
                    if attempt + 1 < MAX_DOWNLOAD_RETRIES {
                        let backoff = Duration::from_secs(1u64 << attempt);
                        tokio::time::sleep(backoff).await;
                    }
                }
            }
        }
        if let Some(err) = last_err {
            return Err(err);
        }

        progress(DownloadProgress {
            filename: unpacked_filename(&model.url),
            downloaded_bytes: 0,
            total_bytes: None,
            phase: "unpacking".to_string(),
        });

        let unpacked_size = self.gunzip_atomic(&gz_partial, &out_tmp, &out_path)?;
        let _ = fs::remove_file(&gz_partial);
        let meta = ModelMeta {
            model: model.url.clone(),
            version: model.version,
            size_bytes: unpacked_size,
        };
        let meta_tmp = self.meta_path(&out_path).with_extension("json.tmp");
        fs::write(&meta_tmp, serde_json::to_vec_pretty(&meta)?)?;
        fs::rename(&meta_tmp, self.meta_path(&out_path))?;

        info!(
            file = %unpacked_filename(&model.url),
            version = model.version,
            bytes = unpacked_size,
            "model installed"
        );
        Ok(out_path)
    }

    async fn download_with_resume(
        &self,
        client: &reqwest::Client,
        url: &str,
        partial_path: &Path,
        label: &str,
        progress: &(dyn Fn(DownloadProgress) + Send + Sync),
    ) -> Result<(), ManagerError> {
        let existing = fs::metadata(partial_path).map(|m| m.len()).unwrap_or(0);
        let mut req = client.get(url);
        if existing > 0 {
            req = req.header(RANGE, format!("bytes={existing}-"));
        }
        let resp = req.send().await?;

        let (mut downloaded, mut file, total_bytes) =
            if resp.status() == reqwest::StatusCode::PARTIAL_CONTENT {
                let content_len = resp.content_length().map(|l| existing + l);
                let f = OpenOptions::new().append(true).open(partial_path)?;
                (existing, f, content_len)
            } else if resp.status() == reqwest::StatusCode::RANGE_NOT_SATISFIABLE && existing > 0 {
                return Ok(());
            } else {
                let resp = resp.error_for_status()?;
                let total = resp.content_length();
                let f = File::create(partial_path)?;
                let mut stream = resp.bytes_stream();
                let mut written = 0u64;
                let mut file = f;
                while let Some(item) = stream.next().await {
                    let bytes = item?;
                    file.write_all(&bytes)?;
                    written += bytes.len() as u64;
                    progress(DownloadProgress {
                        filename: label.to_string(),
                        downloaded_bytes: written,
                        total_bytes: total,
                        phase: "downloading".to_string(),
                    });
                }
                file.flush()?;
                return Ok(());
            };

        let mut stream = resp.bytes_stream();
        while let Some(item) = stream.next().await {
            let bytes = item?;
            file.write_all(&bytes)?;
            downloaded += bytes.len() as u64;
            progress(DownloadProgress {
                filename: label.to_string(),
                downloaded_bytes: downloaded,
                total_bytes,
                phase: "downloading".to_string(),
            });
        }
        file.flush()?;
        Ok(())
    }

    fn gunzip_atomic(
        &self,
        gz_path: &Path,
        tmp_path: &Path,
        final_path: &Path,
    ) -> Result<u64, ManagerError> {
        let gz_file = File::open(gz_path)?;
        let mut decoder = GzDecoder::new(gz_file);
        let mut out_file = File::create(tmp_path)?;
        let mut buf = vec![0u8; 64 * 1024];
        let mut total = 0u64;
        loop {
            let n = decoder.read(&mut buf)?;
            if n == 0 {
                break;
            }
            out_file.write_all(&buf[..n])?;
            total += n as u64;
        }
        out_file.flush()?;
        drop(out_file);
        fs::rename(tmp_path, final_path)?;
        Ok(total)
    }

    /// Removes a corrupt model file and its sidecar metadata so it will be re-downloaded.
    pub fn delete_model_file(&self, path: &Path) {
        let _ = fs::remove_file(path);
        let _ = fs::remove_file(self.meta_path(path));
    }

    /// Deletes all unpacked model files no longer referenced by `resolve()`.
    pub fn gc_unreferenced(&self, resolved: &HashMap<String, ResolvedModel>) -> usize {
        let keep: HashSet<String> = resolved
            .values()
            .map(|r| unpacked_filename(&r.url))
            .collect();
        let mut removed = 0usize;
        let Ok(rd) = fs::read_dir(&self.models_dir) else {
            return 0;
        };
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name == "models.json" || name.ends_with(".meta.json") || name.ends_with(".partial") {
                continue;
            }
            if !keep.contains(&name) && entry.path().is_file() {
                self.delete_model_file(&entry.path());
                removed += 1;
            }
        }
        removed
    }

    /// Resolves local paths required for a language code (plus `silero-vad` and optional `tinypar`).
    pub fn resolve_local_paths(
        &self,
        entries: &[ManifestEntry],
        lang: &str,
    ) -> Result<(PathBuf, PathBuf, Option<PathBuf>), ManagerError> {
        let resolved = self.resolve_entries(entries);
        let norm = normalize_lang_code(lang);
        let asr_entry = resolved
            .get(&norm)
            .ok_or_else(|| ManagerError::ModelUnavailable(lang.to_string(), tinyasr::version()))?;
        let vad_entry = resolved.get("silero-vad").ok_or_else(|| {
            ManagerError::ModelUnavailable("silero-vad".to_string(), tinyasr::version())
        })?;
        let asr_path = match self.status_for(asr_entry) {
            ModelStatus::Ready(p) | ModelStatus::UpdateAvailable { current: p, .. } => p,
            ModelStatus::Missing => {
                return Err(ManagerError::ModelUnavailable(
                    lang.to_string(),
                    tinyasr::version(),
                ));
            }
        };
        let vad_path = match self.status_for(vad_entry) {
            ModelStatus::Ready(p) | ModelStatus::UpdateAvailable { current: p, .. } => p,
            ModelStatus::Missing => {
                return Err(ManagerError::ModelUnavailable(
                    "silero-vad".to_string(),
                    tinyasr::version(),
                ));
            }
        };
        let par_path = resolved
            .get("tinypar")
            .and_then(|e| match self.status_for(e) {
                ModelStatus::Ready(p) | ModelStatus::UpdateAvailable { current: p, .. } => Some(p),
                ModelStatus::Missing => None,
            });
        Ok((asr_path, vad_path, par_path))
    }

    /// Ensures `silero-vad`, optional `tinypar`, and `lang` are downloaded and ready.
    pub async fn ensure_language_ready(
        &self,
        entries: &[ManifestEntry],
        lang: &str,
        progress: &(dyn Fn(DownloadProgress) + Send + Sync),
    ) -> Result<(PathBuf, PathBuf, Option<PathBuf>), ManagerError> {
        let resolved = self.resolve_entries(entries);
        let vad_entry = resolved.get("silero-vad").ok_or_else(|| {
            ManagerError::ModelUnavailable("silero-vad".to_string(), tinyasr::version())
        })?;
        let norm = normalize_lang_code(lang);
        let asr_entry = resolved
            .get(&norm)
            .ok_or_else(|| ManagerError::ModelUnavailable(lang.to_string(), tinyasr::version()))?;

        let vad_path = self.ensure_model(vad_entry, progress).await?;
        let par_path = if let Some(par_entry) = resolved.get("tinypar") {
            self.ensure_model(par_entry, progress).await.ok()
        } else {
            None
        };
        let asr_path = self.ensure_model(asr_entry, progress).await?;
        Ok((asr_path, vad_path, par_path))
    }

    /// Resolves local paths for `tinylid` and `silero-vad` if both are already downloaded.
    pub fn resolve_lid_local_paths(
        &self,
        entries: &[ManifestEntry],
    ) -> Result<(PathBuf, PathBuf), ManagerError> {
        let resolved = self.resolve_entries(entries);
        let lid_entry = resolved.get("tinylid").ok_or_else(|| {
            ManagerError::ModelUnavailable("tinylid".to_string(), tinyasr::version())
        })?;
        let vad_entry = resolved.get("silero-vad").ok_or_else(|| {
            ManagerError::ModelUnavailable("silero-vad".to_string(), tinyasr::version())
        })?;
        let lid_path = match self.status_for(lid_entry) {
            ModelStatus::Ready(p) | ModelStatus::UpdateAvailable { current: p, .. } => p,
            ModelStatus::Missing => {
                return Err(ManagerError::ModelUnavailable(
                    "tinylid".to_string(),
                    tinyasr::version(),
                ));
            }
        };
        let vad_path = match self.status_for(vad_entry) {
            ModelStatus::Ready(p) | ModelStatus::UpdateAvailable { current: p, .. } => p,
            ModelStatus::Missing => {
                return Err(ManagerError::ModelUnavailable(
                    "silero-vad".to_string(),
                    tinyasr::version(),
                ));
            }
        };
        Ok((lid_path, vad_path))
    }

    /// Ensures `tinylid` and `silero-vad` are downloaded for automatic language detection.
    pub async fn ensure_lid_ready(
        &self,
        entries: &[ManifestEntry],
        progress: &(dyn Fn(DownloadProgress) + Send + Sync),
    ) -> Result<(PathBuf, PathBuf), ManagerError> {
        let resolved = self.resolve_entries(entries);
        let lid_entry = resolved.get("tinylid").ok_or_else(|| {
            ManagerError::ModelUnavailable("tinylid".to_string(), tinyasr::version())
        })?;
        let vad_entry = resolved.get("silero-vad").ok_or_else(|| {
            ManagerError::ModelUnavailable("silero-vad".to_string(), tinyasr::version())
        })?;
        let vad_path = self.ensure_model(vad_entry, progress).await?;
        let lid_path = self.ensure_model(lid_entry, progress).await?;
        Ok((lid_path, vad_path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::GzEncoder;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn gzip_bytes(raw: &[u8]) -> Vec<u8> {
        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        enc.write_all(raw).unwrap();
        enc.finish().unwrap()
    }

    async fn spawn_range_server(payload: Vec<u8>) -> (String, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            for _ in 0..4 {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let mut req_buf = vec![0u8; 2048];
                let n = sock.read(&mut req_buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&req_buf[..n]);
                let start = req
                    .lines()
                    .find_map(|l| {
                        let lower = l.to_ascii_lowercase();
                        lower
                            .strip_prefix("range: bytes=")
                            .and_then(|r| r.split('-').next())
                            .and_then(|s| s.trim().parse::<usize>().ok())
                    })
                    .unwrap_or(0);
                if start > 0 && start < payload.len() {
                    let body = &payload[start..];
                    let hdr = format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nConnection: close\r\n\r\n",
                        body.len(),
                        start,
                        payload.len() - 1,
                        payload.len()
                    );
                    let _ = sock.write_all(hdr.as_bytes()).await;
                    let _ = sock.write_all(body).await;
                } else {
                    let hdr = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        payload.len()
                    );
                    let _ = sock.write_all(hdr.as_bytes()).await;
                    let _ = sock.write_all(&payload).await;
                }
            }
        });
        (format!("http://{addr}/test-model.bin.gz"), handle)
    }

    #[test]
    fn model_cache_status_and_gc_work() {
        let stamp = ModelManager::now_secs();
        let dir =
            std::env::temp_dir().join(format!("govor-mgr-cache-{stamp}-{}", std::process::id()));
        let mgr = ModelManager::new(dir.clone()).unwrap();
        let entry = ResolvedModel {
            code: "hr".into(),
            url: "https://example.invalid/hr.tzf.gz".into(),
            version: 1,
            shared_languages: vec!["hr".into()],
        };
        assert_eq!(mgr.status_for(&entry), ModelStatus::Missing);

        // Write unpacked file + matching sidecar metadata.
        let path = dir.join("hr.tzf");
        fs::write(&path, b"dummy").unwrap();
        let meta = ModelMeta {
            model: entry.url.clone(),
            version: 1,
            size_bytes: 5,
        };
        fs::write(mgr.meta_path(&path), serde_json::to_string(&meta).unwrap()).unwrap();
        assert_eq!(mgr.status_for(&entry), ModelStatus::Ready(path.clone()));

        // Newer version reports UpdateAvailable.
        let newer = ResolvedModel {
            version: 2,
            ..entry.clone()
        };
        assert!(matches!(
            mgr.status_for(&newer),
            ModelStatus::UpdateAvailable { .. }
        ));

        // Unreferenced file is cleaned by gc_unreferenced.
        let stale = dir.join("old.tzf");
        fs::write(&stale, b"stale").unwrap();
        let mut map = HashMap::new();
        map.insert("hr".to_string(), entry);
        assert_eq!(mgr.gc_unreferenced(&map), 1);
        assert!(!stale.exists());
        assert!(path.exists());

        mgr.delete_model_file(&path);
        assert!(!path.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn download_unpacks_and_resumes_from_partial_file() {
        let stamp = ModelManager::now_secs();
        let dir = std::env::temp_dir().join(format!("govor-mgr-dl-{stamp}-{}", std::process::id()));
        let mgr = ModelManager::new(dir.clone()).unwrap();
        let raw = b"hello-tinyasr-model-payload-0123456789".repeat(64);
        let gz = gzip_bytes(&raw);
        let (url, server) = spawn_range_server(gz.clone()).await;

        let entry = ResolvedModel {
            code: "test".into(),
            url: url.clone(),
            version: 1,
            shared_languages: vec!["test".into()],
        };

        // Pre-seed partial file with first half to verify HTTP Range resume.
        let partial = dir.join("test-model.bin.gz.partial");
        fs::write(&partial, &gz[..gz.len() / 2]).unwrap();

        let out = mgr.ensure_model(&entry, &|_| {}).await.unwrap();
        assert!(out.exists());
        assert_eq!(fs::read(&out).unwrap(), raw);
        assert!(!partial.exists());
        assert_eq!(mgr.status_for(&entry), ModelStatus::Ready(out));

        server.abort();
        let _ = fs::remove_dir_all(&dir);
    }
}
