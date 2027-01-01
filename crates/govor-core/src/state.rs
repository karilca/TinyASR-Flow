use serde::{Deserialize, Serialize};

use crate::{MAX_RECORDING_MS, MIN_TAP_DURATION_MS, RECORDING_WARNING_MS};

/// Active dictation capture mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecordingMode {
    PushToTalk,
    HandsFree,
    Command,
}

/// Core finite-state machine states.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppState {
    Idle,
    Recording {
        mode: RecordingMode,
        elapsed_ms: u64,
        has_speech: bool,
        warned_limit: bool,
        first_audio_seen: bool,
    },
    Finalizing {
        mode: RecordingMode,
        tail_remaining_ms: u64,
    },
    Processing {
        mode: RecordingMode,
    },
    Injecting {
        mode: RecordingMode,
    },
    Error {
        message: String,
    },
}

/// Events fed into [`StateMachine::handle`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputEvent {
    HotkeyPressed { mode: RecordingMode },
    HotkeyReleased { mode: RecordingMode },
    ToggleHandsFree,
    AudioChunkReceived { duration_ms: u64, is_speech: bool },
    TailComplete,
    AsrCompleted { has_text: bool },
    InjectCompleted,
    Cancel,
    DismissError,
    ErrorOccurred { message: String },
}

/// Side effects emitted by the state machine for the orchestrator to execute.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    StartAudioCapture,
    PlayStartChime,
    PlayStopChime,
    StartFinalTail { tail_ms: u64 },
    StopAudioCapture,
    FinishAsr { mode: RecordingMode },
    AbortActiveWork { offer_undo: bool },
    BeginInject,
    WarnApproachingLimit,
    ShowError { message: String },
    ClearError,
    ReturnIdle,
}

/// Pure, hardware-free state machine controlling dictation lifecycle.
#[derive(Debug, Clone)]
pub struct StateMachine {
    state: AppState,
    tail_ms: u64,
    min_tap_ms: u64,
    warning_ms: u64,
    max_recording_ms: u64,
}

impl Default for StateMachine {
    fn default() -> Self {
        Self::new()
    }
}

impl StateMachine {
    pub fn new() -> Self {
        Self {
            state: AppState::Idle,
            tail_ms: crate::POST_RELEASE_TAIL_MS,
            min_tap_ms: MIN_TAP_DURATION_MS,
            warning_ms: RECORDING_WARNING_MS,
            max_recording_ms: MAX_RECORDING_MS,
        }
    }

    pub fn state(&self) -> &AppState {
        &self.state
    }

    pub fn is_active(&self) -> bool {
        !matches!(self.state, AppState::Idle | AppState::Error { .. })
    }

    /// Process a single event and return the ordered list of side effects.
    pub fn handle(&mut self, event: InputEvent) -> Vec<Effect> {
        match event {
            InputEvent::Cancel => {
                if matches!(self.state, AppState::Idle) {
                    return Vec::new();
                }
                let offer_undo = !matches!(self.state, AppState::Error { .. });
                self.state = AppState::Idle;
                vec![
                    Effect::StopAudioCapture,
                    Effect::AbortActiveWork { offer_undo },
                    Effect::ReturnIdle,
                ]
            }
            InputEvent::ErrorOccurred { message } => {
                let was_recording = matches!(
                    self.state,
                    AppState::Recording { .. } | AppState::Finalizing { .. }
                );
                self.state = AppState::Error {
                    message: message.clone(),
                };
                let mut effects = Vec::new();
                if was_recording {
                    effects.push(Effect::StopAudioCapture);
                }
                effects.push(Effect::ShowError { message });
                effects
            }
            InputEvent::DismissError => {
                if matches!(self.state, AppState::Error { .. }) {
                    self.state = AppState::Idle;
                    vec![Effect::ClearError, Effect::ReturnIdle]
                } else {
                    Vec::new()
                }
            }
            event => self.handle_normal(event),
        }
    }

    fn handle_normal(&mut self, event: InputEvent) -> Vec<Effect> {
        match (&self.state, event) {
            (AppState::Idle | AppState::Error { .. }, InputEvent::HotkeyPressed { mode }) => {
                self.state = AppState::Recording {
                    mode,
                    elapsed_ms: 0,
                    has_speech: false,
                    warned_limit: false,
                    first_audio_seen: false,
                };
                vec![Effect::ClearError, Effect::StartAudioCapture]
            }
            (AppState::Idle | AppState::Error { .. }, InputEvent::ToggleHandsFree) => {
                self.state = AppState::Recording {
                    mode: RecordingMode::HandsFree,
                    elapsed_ms: 0,
                    has_speech: false,
                    warned_limit: false,
                    first_audio_seen: false,
                };
                vec![Effect::ClearError, Effect::StartAudioCapture]
            }
            (
                AppState::Recording {
                    mode: RecordingMode::HandsFree,
                    ..
                },
                InputEvent::ToggleHandsFree | InputEvent::HotkeyPressed { .. },
            ) => {
                let mode = RecordingMode::HandsFree;
                self.state = AppState::Finalizing {
                    mode,
                    tail_remaining_ms: self.tail_ms,
                };
                vec![
                    Effect::PlayStopChime,
                    Effect::StartFinalTail {
                        tail_ms: self.tail_ms,
                    },
                ]
            }
            (
                AppState::Recording {
                    mode: active_mode,
                    elapsed_ms,
                    has_speech,
                    ..
                },
                InputEvent::HotkeyReleased { mode },
            ) if *active_mode == mode && mode != RecordingMode::HandsFree => {
                if *elapsed_ms < self.min_tap_ms && !*has_speech {
                    self.state = AppState::Idle;
                    vec![
                        Effect::StopAudioCapture,
                        Effect::AbortActiveWork { offer_undo: false },
                        Effect::ReturnIdle,
                    ]
                } else {
                    self.state = AppState::Finalizing {
                        mode,
                        tail_remaining_ms: self.tail_ms,
                    };
                    vec![
                        Effect::PlayStopChime,
                        Effect::StartFinalTail {
                            tail_ms: self.tail_ms,
                        },
                    ]
                }
            }
            (
                AppState::Recording {
                    mode,
                    elapsed_ms,
                    has_speech,
                    warned_limit,
                    first_audio_seen,
                },
                InputEvent::AudioChunkReceived {
                    duration_ms,
                    is_speech,
                },
            ) => {
                let new_elapsed = elapsed_ms.saturating_add(duration_ms);
                let new_speech = *has_speech || is_speech;
                let mut effects = Vec::new();
                let new_first = if !*first_audio_seen {
                    effects.push(Effect::PlayStartChime);
                    true
                } else {
                    true
                };
                let mut new_warned = *warned_limit;
                let current_mode = *mode;

                if new_elapsed >= self.max_recording_ms {
                    self.state = AppState::Processing { mode: current_mode };
                    effects.push(Effect::StopAudioCapture);
                    effects.push(Effect::PlayStopChime);
                    effects.push(Effect::FinishAsr { mode: current_mode });
                } else {
                    if !new_warned && new_elapsed >= self.warning_ms {
                        new_warned = true;
                        effects.push(Effect::WarnApproachingLimit);
                    }
                    self.state = AppState::Recording {
                        mode: current_mode,
                        elapsed_ms: new_elapsed,
                        has_speech: new_speech,
                        warned_limit: new_warned,
                        first_audio_seen: new_first,
                    };
                }
                effects
            }
            (AppState::Finalizing { mode, .. }, InputEvent::TailComplete) => {
                let mode = *mode;
                self.state = AppState::Processing { mode };
                vec![Effect::StopAudioCapture, Effect::FinishAsr { mode }]
            }
            (AppState::Processing { mode }, InputEvent::AsrCompleted { has_text }) => {
                if has_text {
                    let mode = *mode;
                    self.state = AppState::Injecting { mode };
                    vec![Effect::BeginInject]
                } else {
                    self.state = AppState::Idle;
                    vec![Effect::ReturnIdle]
                }
            }
            (AppState::Injecting { .. }, InputEvent::InjectCompleted) => {
                self.state = AppState::Idle;
                vec![Effect::ReturnIdle]
            }
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_to_talk_full_cycle() {
        let mut sm = StateMachine::new();
        assert_eq!(sm.state(), &AppState::Idle);

        let e = sm.handle(InputEvent::HotkeyPressed {
            mode: RecordingMode::PushToTalk,
        });
        assert!(e.contains(&Effect::StartAudioCapture));
        assert!(!e.contains(&Effect::PlayStartChime));

        let e = sm.handle(InputEvent::AudioChunkReceived {
            duration_ms: 400,
            is_speech: true,
        });
        assert_eq!(e, vec![Effect::PlayStartChime]);

        let e = sm.handle(InputEvent::HotkeyReleased {
            mode: RecordingMode::PushToTalk,
        });
        assert!(e.contains(&Effect::StartFinalTail {
            tail_ms: crate::POST_RELEASE_TAIL_MS
        }));
        assert_eq!(
            sm.state(),
            &AppState::Finalizing {
                mode: RecordingMode::PushToTalk,
                tail_remaining_ms: crate::POST_RELEASE_TAIL_MS,
            }
        );

        let e = sm.handle(InputEvent::TailComplete);
        assert_eq!(
            e,
            vec![
                Effect::StopAudioCapture,
                Effect::FinishAsr {
                    mode: RecordingMode::PushToTalk
                }
            ]
        );

        let e = sm.handle(InputEvent::AsrCompleted { has_text: true });
        assert_eq!(e, vec![Effect::BeginInject]);

        let e = sm.handle(InputEvent::InjectCompleted);
        assert_eq!(e, vec![Effect::ReturnIdle]);
        assert_eq!(sm.state(), &AppState::Idle);
    }

    #[test]
    fn short_silent_tap_is_ignored() {
        let mut sm = StateMachine::new();
        sm.handle(InputEvent::HotkeyPressed {
            mode: RecordingMode::PushToTalk,
        });
        sm.handle(InputEvent::AudioChunkReceived {
            duration_ms: 120,
            is_speech: false,
        });
        let e = sm.handle(InputEvent::HotkeyReleased {
            mode: RecordingMode::PushToTalk,
        });
        assert_eq!(sm.state(), &AppState::Idle);
        assert!(e.contains(&Effect::AbortActiveWork { offer_undo: false }));
    }

    #[test]
    fn short_tap_with_speech_still_transcribes() {
        let mut sm = StateMachine::new();
        sm.handle(InputEvent::HotkeyPressed {
            mode: RecordingMode::PushToTalk,
        });
        sm.handle(InputEvent::AudioChunkReceived {
            duration_ms: 200,
            is_speech: true,
        });
        sm.handle(InputEvent::HotkeyReleased {
            mode: RecordingMode::PushToTalk,
        });
        assert!(matches!(sm.state(), AppState::Finalizing { .. }));
    }

    #[test]
    fn hands_free_toggle_starts_and_stops() {
        let mut sm = StateMachine::new();
        sm.handle(InputEvent::ToggleHandsFree);
        assert!(matches!(
            sm.state(),
            AppState::Recording {
                mode: RecordingMode::HandsFree,
                ..
            }
        ));
        sm.handle(InputEvent::AudioChunkReceived {
            duration_ms: 500,
            is_speech: true,
        });
        let e = sm.handle(InputEvent::ToggleHandsFree);
        assert!(e.contains(&Effect::PlayStopChime));
        assert!(matches!(sm.state(), AppState::Finalizing { .. }));
    }

    #[test]
    fn cancel_and_error_work_from_every_state() {
        let states = [
            InputEvent::HotkeyPressed {
                mode: RecordingMode::PushToTalk,
            },
            InputEvent::HotkeyPressed {
                mode: RecordingMode::Command,
            },
            InputEvent::ToggleHandsFree,
        ];
        for start in states {
            let mut sm = StateMachine::new();
            sm.handle(start.clone());
            let c = sm.handle(InputEvent::Cancel);
            assert_eq!(sm.state(), &AppState::Idle);
            assert!(c.contains(&Effect::AbortActiveWork { offer_undo: true }));

            sm.handle(start);
            let err = sm.handle(InputEvent::ErrorOccurred {
                message: "mic lost".to_string(),
            });
            assert!(matches!(sm.state(), AppState::Error { .. }));
            assert!(err.contains(&Effect::StopAudioCapture));
            sm.handle(InputEvent::DismissError);
            assert_eq!(sm.state(), &AppState::Idle);
        }
    }

    #[test]
    fn recording_limit_warns_at_19_min_and_stops_at_20_min() {
        let mut sm = StateMachine::new();
        sm.handle(InputEvent::ToggleHandsFree);

        let e = sm.handle(InputEvent::AudioChunkReceived {
            duration_ms: RECORDING_WARNING_MS,
            is_speech: true,
        });
        assert!(e.contains(&Effect::PlayStartChime));
        assert!(e.contains(&Effect::WarnApproachingLimit));

        let e = sm.handle(InputEvent::AudioChunkReceived {
            duration_ms: MAX_RECORDING_MS - RECORDING_WARNING_MS,
            is_speech: true,
        });
        assert!(e.contains(&Effect::StopAudioCapture));
        assert!(e.contains(&Effect::FinishAsr {
            mode: RecordingMode::HandsFree
        }));
        assert!(matches!(sm.state(), AppState::Processing { .. }));
    }

    #[test]
    fn empty_asr_returns_idle_without_injecting() {
        let mut sm = StateMachine::new();
        sm.handle(InputEvent::HotkeyPressed {
            mode: RecordingMode::PushToTalk,
        });
        sm.handle(InputEvent::AudioChunkReceived {
            duration_ms: 500,
            is_speech: true,
        });
        sm.handle(InputEvent::HotkeyReleased {
            mode: RecordingMode::PushToTalk,
        });
        sm.handle(InputEvent::TailComplete);
        let e = sm.handle(InputEvent::AsrCompleted { has_text: false });
        assert_eq!(e, vec![Effect::ReturnIdle]);
        assert_eq!(sm.state(), &AppState::Idle);
    }
}
