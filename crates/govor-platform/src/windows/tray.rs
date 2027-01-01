use crossbeam_channel::{Receiver, unbounded};
use govor_core::APP_NAME;
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::TrayCommand;

pub struct WindowsTrayHandle {
    _tray: TrayIcon,
    rx: Receiver<TrayCommand>,
}

impl WindowsTrayHandle {
    pub fn spawn() -> Option<Self> {
        let mut rgba = Vec::with_capacity(24 * 24 * 4);
        for _ in 0..(24 * 24) {
            rgba.extend_from_slice(&[45, 190, 152, 255]);
        }
        let icon = Icon::from_rgba(rgba, 24, 24).ok()?;
        let tray = TrayIconBuilder::new()
            .with_tooltip(APP_NAME)
            .with_icon(icon)
            .build()
            .ok()?;
        let (_tx, rx) = unbounded();
        Some(Self { _tray: tray, rx })
    }

    pub fn receiver(&self) -> &Receiver<TrayCommand> {
        &self.rx
    }
}
