use crate::overlay_renderer::{OverlayTheme, OverlayView};

/// Windows non-focus overlay handle placeholder compiled on Windows targets.
#[derive(Clone, Default)]
pub struct WindowsOverlayHandle;

impl WindowsOverlayHandle {
    pub fn spawn(_initial_pos: Option<(i32, i32)>) -> Self {
        Self
    }

    pub fn update(&self, _view: OverlayView, _theme: OverlayTheme) {}

    pub fn shutdown(&self) {}
}
