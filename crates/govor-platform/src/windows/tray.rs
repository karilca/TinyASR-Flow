use std::sync::{Arc, Mutex};
use std::thread;

use crossbeam_channel::{Receiver, unbounded};
use govor_core::APP_NAME;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, MSG, PostThreadMessageW, TranslateMessage, WM_APP,
};

use crate::TrayCommand;

const WM_TRAY_REFRESH: u32 = WM_APP + 1;

#[derive(Clone)]
struct TrayStatusState {
    recording: bool,
    active_lang: String,
    selected_langs: Vec<String>,
}

pub struct WindowsTrayHandle {
    rx: Receiver<TrayCommand>,
    state: Arc<Mutex<TrayStatusState>>,
    thread_id: u32,
}

fn build_menu(st: &TrayStatusState) -> Menu {
    let menu = Menu::new();
    let show = MenuItem::with_id("show", format!("Show {APP_NAME}"), true, None);
    let toggle_label = if st.recording {
        "Stop Dictation"
    } else {
        "Start Dictation"
    };
    let toggle = MenuItem::with_id("toggle", toggle_label, true, None);
    let sep1 = PredefinedMenuItem::separator();
    let _ = menu.append(&show);
    let _ = menu.append(&toggle);
    let _ = menu.append(&sep1);

    for lang in &st.selected_langs {
        let checked = lang.eq_ignore_ascii_case(&st.active_lang);
        let item = CheckMenuItem::with_id(
            format!("lang:{lang}"),
            lang.to_ascii_uppercase(),
            true,
            checked,
            None,
        );
        let _ = menu.append(&item);
    }

    let sep2 = PredefinedMenuItem::separator();
    let quit = MenuItem::with_id("quit", "Quit", true, None);
    let _ = menu.append(&sep2);
    let _ = menu.append(&quit);
    menu
}

fn make_icon(recording: bool) -> Option<Icon> {
    let mut rgba = Vec::with_capacity(24 * 24 * 4);
    let color = if recording {
        [235, 92, 92, 255]
    } else {
        [45, 190, 152, 255]
    };
    for _ in 0..(24 * 24) {
        rgba.extend_from_slice(&color);
    }
    Icon::from_rgba(rgba, 24, 24).ok()
}

impl WindowsTrayHandle {
    pub fn spawn(active_lang: String, selected_langs: Vec<String>) -> Option<Self> {
        let (tx, rx) = unbounded::<TrayCommand>();
        let (tid_tx, tid_rx) = unbounded::<u32>();
        let state = Arc::new(Mutex::new(TrayStatusState {
            recording: false,
            active_lang,
            selected_langs,
        }));
        let state_bg = Arc::clone(&state);

        let menu_tx = tx.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |ev: tray_icon::menu::MenuEvent| {
            let id = ev.id.0.as_str();
            if id == "show" {
                let _ = menu_tx.send(TrayCommand::ShowWindow);
            } else if id == "toggle" {
                let _ = menu_tx.send(TrayCommand::ToggleDictation);
            } else if id == "quit" {
                let _ = menu_tx.send(TrayCommand::Quit);
            } else if let Some(lang) = id.strip_prefix("lang:") {
                let _ = menu_tx.send(TrayCommand::SwitchLanguage(lang.to_string()));
            }
        })));

        let click_tx = tx;
        TrayIconEvent::set_event_handler(Some(move |ev: TrayIconEvent| match ev {
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
            | TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } => {
                let _ = click_tx.send(TrayCommand::ShowWindow);
            }
            _ => {}
        }));

        thread::Builder::new()
            .name("govor-win-tray".to_string())
            .spawn(move || {
                let icon = match make_icon(false) {
                    Some(i) => i,
                    None => {
                        let _ = tid_tx.send(0);
                        return;
                    }
                };
                let initial = state_bg.lock().unwrap_or_else(|e| e.into_inner()).clone();
                let menu = build_menu(&initial);
                let Ok(tray) = TrayIconBuilder::new()
                    .with_tooltip(format!(
                        "{APP_NAME} ({})",
                        initial.active_lang.to_ascii_uppercase()
                    ))
                    .with_menu(Box::new(menu))
                    .with_menu_on_left_click(false)
                    .with_icon(icon)
                    .build()
                else {
                    let _ = tid_tx.send(0);
                    return;
                };
                // SAFETY: GetCurrentThreadId has no preconditions.
                let tid = unsafe { GetCurrentThreadId() };
                let _ = tid_tx.send(tid);
                run_tray_loop(tray, state_bg);
            })
            .ok()?;

        let thread_id = tid_rx.recv().ok().filter(|&id| id != 0)?;
        Some(Self {
            rx,
            state,
            thread_id,
        })
    }

    pub fn set_status(&self, recording: bool, active_lang: &str, selected_langs: &[String]) {
        if let Ok(mut st) = self.state.lock() {
            st.recording = recording;
            st.active_lang = active_lang.to_string();
            st.selected_langs = selected_langs.to_vec();
        }
        // SAFETY: Posts a lightweight custom message to the dedicated tray thread message loop.
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, WM_TRAY_REFRESH, WPARAM(0), LPARAM(0));
        }
    }

    pub fn receiver(&self) -> &Receiver<TrayCommand> {
        &self.rx
    }
}

fn run_tray_loop(tray: TrayIcon, state: Arc<Mutex<TrayStatusState>>) {
    let mut msg = MSG::default();
    // SAFETY: Runs a standard Win32 message loop for the tray icon owned by this thread.
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message == WM_TRAY_REFRESH {
                let st = state.lock().unwrap_or_else(|e| e.into_inner()).clone();
                let menu = build_menu(&st);
                tray.set_menu(Some(Box::new(menu)));
                let state_txt = if st.recording { "Recording" } else { "Ready" };
                let _ = tray.set_tooltip(Some(format!(
                    "{APP_NAME} — {state_txt} ({})",
                    st.active_lang.to_ascii_uppercase()
                )));
                if let Some(icon) = make_icon(st.recording) {
                    let _ = tray.set_icon(Some(icon));
                }
            } else {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}
