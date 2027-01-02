//! Shortcut section of Settings: shows key caps and records new combinations.

use egui::{Event, Key, Modifiers, PointerButton, Ui};
use govor_core::config::{AppConfig, ShortcutBinding};
use govor_platform::HotkeyEvent;

use crate::orchestrator::UiCommand;
use crate::ui::Cx;
use crate::ui::widgets::{self as w, Btn, Field, Rows, Tone, ph};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Hold,
    HandsFree,
    Command,
    PasteLast,
    SwitchLanguage,
}

impl Action {
    const ALL: [Self; 5] = [
        Self::Hold,
        Self::HandsFree,
        Self::Command,
        Self::PasteLast,
        Self::SwitchLanguage,
    ];

    fn binding(self, c: &AppConfig) -> Option<&ShortcutBinding> {
        match self {
            Self::Hold => Some(&c.push_to_talk),
            Self::HandsFree => c.hands_free.as_ref(),
            Self::Command => Some(&c.command_mode),
            Self::PasteLast => Some(&c.paste_last),
            Self::SwitchLanguage => c.switch_language.as_ref(),
        }
    }

    fn set(self, c: &mut AppConfig, b: ShortcutBinding) {
        match self {
            Self::Hold => c.push_to_talk = b,
            Self::HandsFree => c.hands_free = Some(b),
            Self::Command => c.command_mode = b,
            Self::PasteLast => c.paste_last = b,
            Self::SwitchLanguage => c.switch_language = Some(b),
        }
    }

    fn name(self, cx: &Cx<'_>) -> String {
        match self {
            Self::Hold => cx.t("shortcut-hold"),
            Self::HandsFree => cx.t("shortcut-hands-free"),
            Self::Command => cx.t("shortcut-command"),
            Self::PasteLast => cx.t("shortcut-paste"),
            Self::SwitchLanguage => cx.t("shortcut-language"),
        }
    }

    fn note(self, cx: &Cx<'_>) -> String {
        match self {
            Self::Hold => cx.t("shortcut-hold-note"),
            Self::HandsFree => cx.t("shortcut-hands-free-note"),
            Self::Command => cx.t("shortcut-command-note"),
            Self::PasteLast | Self::SwitchLanguage => String::new(),
        }
    }

    fn from_event(ev: &HotkeyEvent) -> Option<Self> {
        match ev {
            HotkeyEvent::PushToTalkDown => Some(Self::Hold),
            HotkeyEvent::HandsFreeToggle => Some(Self::HandsFree),
            HotkeyEvent::CommandModeDown => Some(Self::Command),
            HotkeyEvent::PasteLast => Some(Self::PasteLast),
            HotkeyEvent::SwitchLanguage => Some(Self::SwitchLanguage),
            _ => None,
        }
    }
}

enum Problem {
    Taken(ShortcutBinding, Action),
    Unsupported(String),
}

#[derive(Default)]
pub struct ShortcutsUiState {
    recording: Option<Action>,
    /// Typed combination; `Some` once the user prefers the keyboard-free way.
    typed: Option<String>,
    problem: Option<Problem>,
}

impl ShortcutsUiState {
    pub fn stop(&mut self, handle: &crate::orchestrator::OrchestratorHandle) {
        if self.recording.take().is_some() {
            handle.send(UiCommand::SuspendHotkeys(false));
        }
        self.typed = None;
        self.problem = None;
    }

    fn start(&mut self, cx: &Cx<'_>, ui: &Ui, action: Action) {
        self.stop(cx.handle);
        self.recording = Some(action);
        cx.send(UiCommand::SuspendHotkeys(true));
        // Otherwise Space would press the focused button instead of being recorded.
        ui.memory_mut(|m| {
            if let Some(id) = m.focused() {
                m.surrender_focus(id);
            }
        });
    }

    fn try_set(&mut self, cx: &mut Cx<'_>, action: Action, b: ShortcutBinding) {
        let clash = Action::ALL
            .into_iter()
            .find(|a| *a != action && a.binding(cx.config).is_some_and(|o| o.conflicts_with(&b)));
        if let Some(other) = clash {
            self.problem = Some(Problem::Taken(b, other));
            return;
        }
        action.set(cx.config, b);
        cx.dirty = true;
        self.stop(cx.handle);
    }
}

pub fn render(ui: &mut Ui, cx: &mut Cx<'_>, st: &mut ShortcutsUiState) {
    if let Some(action) = st.recording
        && st.typed.is_none()
    {
        record(ui, cx, st, action);
    }
    Rows::card(ui, "shortcuts", |ui, rows| {
        for action in Action::ALL {
            let Some(binding) = action.binding(cx.config).cloned() else {
                continue;
            };
            let (name, note) = (action.name(cx), action.note(cx));
            if st.recording == Some(action) {
                rows.row(ui, &name, &note, |ui| recorder(ui, cx, st, action));
            } else {
                rows.row(ui, &name, &note, |ui| {
                    if Btn::new(cx.t("action-change")).small().clicked(ui) {
                        st.start(cx, ui, action);
                    }
                    ui.add_space(6.0);
                    w::keys_rtl(ui, &binding.display());
                });
            }
            if action == Action::Hold {
                let (name, note) = (cx.t("shortcut-double"), cx.t("shortcut-double-note"));
                cx.dirty |= rows.toggle(ui, &name, &note, &mut cx.config.double_tap_hands_free);
            }
        }
    });
    let clash = Action::ALL.into_iter().enumerate().find_map(|(i, a)| {
        let b = a.binding(cx.config)?;
        Action::ALL[i + 1..]
            .iter()
            .find(|o| o.binding(cx.config).is_some_and(|o| o.conflicts_with(b)))
            .map(|o| Problem::Taken(b.clone(), *o))
    });
    if let Some(problem) = st.problem.as_ref().or(clash.as_ref()) {
        ui.add_space(6.0);
        let (lead, rest) = match problem {
            Problem::Taken(b, other) => (
                b.display().replace('+', " "),
                cx.i18n
                    .t_args("shortcut-taken", &[("name", &other.name(cx))]),
            ),
            Problem::Unsupported(text) => (text.clone(), cx.t("shortcut-unsupported")),
        };
        w::notice(
            ui,
            "shortcut",
            Tone::Danger,
            ph::WARNING_CIRCLE,
            &lead,
            &rest,
            |_| {},
        );
    }
    ui.add_space(6.0);
    w::small(ui, cx.t("shortcut-mouse-note"));
}

fn recorder(ui: &mut Ui, cx: &mut Cx<'_>, st: &mut ShortcutsUiState, action: Action) {
    if Btn::new(cx.t("action-cancel")).small().quiet().clicked(ui) {
        st.stop(cx.handle);
        return;
    }
    if let Some(typed) = st.typed.as_mut() {
        let save = Btn::new(cx.t("action-save")).small().clicked(ui);
        let r = Field::new(typed, cx.t("shortcut-type-hint"))
            .width(170.0)
            .show(ui, "shortcut-typed");
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if save || enter {
            let text = typed.trim().to_owned();
            match parse(&text) {
                Some(b) => st.try_set(cx, action, b),
                None => st.problem = Some(Problem::Unsupported(text)),
            }
        }
    } else {
        if Btn::new(cx.t("action-type-shortcut"))
            .small()
            .quiet()
            .clicked(ui)
        {
            st.typed = Some(
                action
                    .binding(cx.config)
                    .map(ShortcutBinding::display)
                    .unwrap_or_default(),
            );
            return;
        }
        w::listening_field(ui, &cx.t("shortcut-press"), 190.0);
    }
}

/// Takes the next key or mouse combination out of the input before any widget sees it.
fn record(ui: &Ui, cx: &mut Cx<'_>, st: &mut ShortcutsUiState, action: Action) {
    if let Some(used) = cx.snap.suspended_hit.as_ref().and_then(Action::from_event) {
        if used == action {
            st.stop(cx.handle);
        } else if let Some(b) = used.binding(cx.config) {
            st.problem = Some(Problem::Taken(b.clone(), used));
        }
        // Read once, so the message does not outlive the next key press.
        cx.send(UiCommand::SuspendHotkeys(st.recording.is_some()));
    }
    let (pressed, escape) = ui.input_mut(|i| {
        let mods = i.modifiers;
        let mut pressed = None;
        let mut escape = false;
        i.events.retain(|e| {
            let key = match e {
                Event::Key {
                    key: Key::Escape,
                    pressed: true,
                    ..
                } => {
                    escape = true;
                    return false;
                }
                Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => key_name(*key).map(|k| (k, *modifiers)),
                // egui turns these combinations into clipboard events.
                Event::Copy => Some(("C".to_owned(), mods)),
                Event::Cut => Some(("X".to_owned(), mods)),
                Event::Paste(_) => Some(("V".to_owned(), mods)),
                Event::PointerButton {
                    button,
                    pressed: true,
                    modifiers,
                    ..
                } => mouse_name(*button).map(|k| (k.to_owned(), *modifiers)),
                Event::Text(_) => return false,
                _ => None,
            };
            let Some((key, mods)) = key else {
                return true;
            };
            pressed = Some((key, mods));
            false
        });
        (pressed, escape)
    });
    if escape {
        st.stop(cx.handle);
        return;
    }
    if let Some((key, m)) = pressed {
        let b = binding(key, m);
        if usable(&b) {
            st.try_set(cx, action, b);
        } else {
            let shown = b.display().replace('+', " ");
            st.problem = Some(Problem::Unsupported(shown));
        }
    }
}

fn binding(key: String, m: Modifiers) -> ShortcutBinding {
    ShortcutBinding {
        ctrl: m.ctrl,
        alt: m.alt,
        shift: m.shift,
        meta: false,
        key,
    }
}

fn key_name(key: Key) -> Option<String> {
    let name = key.name();
    supported_key(name).then(|| name.to_owned())
}

fn mouse_name(b: PointerButton) -> Option<&'static str> {
    match b {
        PointerButton::Extra1 => Some("Mouse4"),
        PointerButton::Extra2 => Some("Mouse5"),
        #[cfg(not(target_os = "windows"))]
        PointerButton::Middle => Some("MouseMiddle"),
        #[cfg(target_os = "windows")]
        PointerButton::Middle => Some("Mouse3"),
        _ => None,
    }
}

/// Keys the global listener of this system can recognise.
fn supported_key(name: &str) -> bool {
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        return c.is_ascii_uppercase() || (cfg!(target_os = "windows") && c.is_ascii_digit());
    }
    if let Some(n) = name.strip_prefix('F').and_then(|n| n.parse::<u8>().ok()) {
        let last = if cfg!(target_os = "windows") { 24 } else { 12 };
        return (1..=last).contains(&n);
    }
    match name {
        "Space" | "Mouse4" | "Mouse5" => true,
        "MouseMiddle" => cfg!(not(target_os = "windows")),
        "Mouse3" | "Return" | "Tab" => cfg!(target_os = "windows"),
        _ => false,
    }
}

/// A plain letter would fire while typing, so letters and Space need Ctrl, Alt or Super.
fn usable(b: &ShortcutBinding) -> bool {
    let strong = b.ctrl || b.alt || b.meta;
    if b.key.is_empty() {
        let count = [b.ctrl, b.alt, b.shift, b.meta]
            .iter()
            .filter(|on| **on)
            .count();
        return cfg!(target_os = "windows") && count >= 2;
    }
    let single = b.is_mouse_button() || (b.key.len() > 1 && b.key.starts_with('F'));
    supported_key(&b.key) && (strong || single)
}

/// Reads a typed combination such as `ctrl + super + K`.
fn parse(text: &str) -> Option<ShortcutBinding> {
    let mut b = binding(String::new(), Modifiers::NONE);
    for part in text.split('+').map(str::trim) {
        match part.to_lowercase().as_str() {
            "" => return None,
            "ctrl" | "control" => b.ctrl = true,
            "alt" => b.alt = true,
            "shift" => b.shift = true,
            "super" | "win" | "meta" => b.meta = true,
            _ if !b.key.is_empty() => return None,
            lower => {
                b.key = match lower {
                    "space" => "Space".to_owned(),
                    "mousemiddle" => "MouseMiddle".to_owned(),
                    "enter" | "return" => "Return".to_owned(),
                    _ => crate::ui::format::capitalized(lower),
                }
            }
        }
    }
    usable(&b).then_some(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_shortcuts_are_read_and_checked() {
        let b = parse("ctrl + super + k").unwrap();
        assert!(b.ctrl && b.meta && !b.alt);
        assert_eq!(b.key, "K");
        assert_eq!(parse("Ctrl+Alt+Space").unwrap().key, "Space");
        assert_eq!(parse("mouse4").unwrap().key, "Mouse4");
        assert_eq!(parse("F9").unwrap().key, "F9");
        for bad in [
            "", "K", "Shift+K", "Ctrl+Ž", "Ctrl+A+B", "Ctrl+F99", "Ctrl+",
        ] {
            assert!(parse(bad).is_none(), "{bad} should be refused");
        }
    }

    #[test]
    fn shown_shortcuts_can_be_typed_back() {
        let c = AppConfig::default();
        for a in Action::ALL {
            if let Some(b) = a.binding(&c) {
                assert_eq!(parse(&b.display()).as_ref(), Some(b));
            }
        }
    }

    #[test]
    fn recorded_keys_match_listener_names() {
        assert_eq!(key_name(Key::Space).as_deref(), Some("Space"));
        assert_eq!(key_name(Key::Z).as_deref(), Some("Z"));
        assert_eq!(key_name(Key::F5).as_deref(), Some("F5"));
        assert_eq!(key_name(Key::ArrowUp), None);
    }
}
