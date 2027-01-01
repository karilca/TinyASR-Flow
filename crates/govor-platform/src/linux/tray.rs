use std::sync::{Arc, Mutex};

use crossbeam_channel::{Receiver, Sender, unbounded};
use govor_core::APP_NAME;
use ksni::blocking::TrayMethods;
use ksni::{Icon, MenuItem, Tray, menu::StandardItem};

use crate::TrayCommand;

struct GovorTray {
    tx: Sender<TrayCommand>,
    state: Arc<Mutex<TrayState>>,
}

#[derive(Default)]
struct TrayState {
    recording: bool,
    active_lang: String,
    languages: Vec<String>,
}

impl Tray for GovorTray {
    fn id(&self) -> String {
        govor_core::APP_ID.to_string()
    }

    fn title(&self) -> String {
        APP_NAME.to_string()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        let size = 24i32;
        let mut data = Vec::with_capacity((size * size * 4) as usize);
        let active = self
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .recording;
        let (r, g, b) = if active {
            (235u8, 87u8, 87u8)
        } else {
            (45u8, 190u8, 152u8)
        };
        let cx = size as f32 / 2.0;
        for y in 0..size {
            for x in 0..size {
                let dx = x as f32 + 0.5 - cx;
                let dy = y as f32 + 0.5 - cx;
                let d = (dx * dx + dy * dy).sqrt();
                let a = if d <= 9.5 { 255u8 } else { 0u8 };
                // ARGB32 network byte order for StatusNotifierItem.
                data.extend_from_slice(&[a, r, g, b]);
            }
        }
        vec![Icon {
            width: size,
            height: size,
            data,
        }]
    }

    fn activate(&mut self, _x: i32, _y: i32, _xdg_token: Option<String>) {
        let _ = self.tx.send(TrayCommand::ShowWindow);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let mut items: Vec<MenuItem<Self>> = vec![
            StandardItem {
                label: format!("Open {APP_NAME}"),
                activate: Box::new(|this: &mut Self, _| {
                    let _ = this.tx.send(TrayCommand::ShowWindow);
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: if st.recording {
                    "Stop Dictation".to_string()
                } else {
                    "Start Dictation".to_string()
                },
                activate: Box::new(|this: &mut Self, _| {
                    let _ = this.tx.send(TrayCommand::ToggleDictation);
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
        ];

        for lang in &st.languages {
            let l = lang.clone();
            let active = st.active_lang.eq_ignore_ascii_case(lang);
            let label = if active {
                format!("● Language: {}", lang.to_ascii_uppercase())
            } else {
                format!("  Language: {}", lang.to_ascii_uppercase())
            };
            items.push(
                StandardItem {
                    label,
                    activate: Box::new(move |this: &mut Self, _| {
                        let _ = this.tx.send(TrayCommand::SwitchLanguage(l.clone()));
                    }),
                    ..Default::default()
                }
                .into(),
            );
        }

        items.push(MenuItem::Separator);
        items.push(
            StandardItem {
                label: "Quit".to_string(),
                activate: Box::new(|this: &mut Self, _| {
                    let _ = this.tx.send(TrayCommand::Quit);
                }),
                ..Default::default()
            }
            .into(),
        );
        items
    }
}

pub struct LinuxTrayHandle {
    rx: Receiver<TrayCommand>,
    state: Arc<Mutex<TrayState>>,
}

impl LinuxTrayHandle {
    pub fn spawn(active_lang: String, languages: Vec<String>) -> Option<Self> {
        let (tx, rx) = unbounded();
        let state = Arc::new(Mutex::new(TrayState {
            recording: false,
            active_lang,
            languages,
        }));
        let tray = GovorTray {
            tx,
            state: Arc::clone(&state),
        };
        let _handle = tray.spawn().ok()?;
        Some(Self { rx, state })
    }

    pub fn receiver(&self) -> &Receiver<TrayCommand> {
        &self.rx
    }

    pub fn set_status(&self, recording: bool, active_lang: &str, languages: &[String]) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.recording = recording;
        st.active_lang = active_lang.to_string();
        st.languages = languages.to_vec();
    }
}
