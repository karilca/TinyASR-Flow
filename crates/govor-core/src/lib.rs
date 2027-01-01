//! Pure domain logic for Govor with zero OS calls and zero `unsafe` code.

pub mod config;
pub mod ipc;
pub mod models_manifest;
pub mod pipeline;
pub mod state;
pub mod timing;
pub mod window;

/// Single source of truth for the application display name.
pub const APP_NAME: &str = "Govor";

/// Reverse-DNS identifier used for desktop entries, portals, and D-Bus registration.
pub const APP_ID: &str = "dev.govor.app";

/// Target sample rate required by TinyASR and Silero VAD (mono f32 in `[-1, 1]`).
pub const ASR_SAMPLE_RATE: u32 = 16_000;

/// Trailing silence duration recorded after key release to help final word recognition.
pub const POST_RELEASE_TAIL_MS: u64 = 250;

/// Hard maximum recording duration (20 minutes).
pub const MAX_RECORDING_MS: u64 = 20 * 60 * 1000;

/// Warning threshold during long recordings (19 minutes).
pub const RECORDING_WARNING_MS: u64 = 19 * 60 * 1000;

/// Minimum press duration before an empty push-to-talk tap is ignored.
pub const MIN_TAP_DURATION_MS: u64 = 300;
