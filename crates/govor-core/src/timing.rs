use serde::{Deserialize, Serialize};

/// Per-stage latency metrics (never contains dictated text).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StageTimings {
    pub press_to_audio_ms: Option<u64>,
    pub recording_duration_ms: u64,
    pub release_to_asr_ms: Option<u64>,
    pub ai_cleanup_ms: Option<u64>,
    pub inject_ms: Option<u64>,
    pub total_release_to_paste_ms: Option<u64>,
}
