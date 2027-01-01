use serde::{Deserialize, Serialize};

/// Text cleanup level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CleanupLevel {
    None,
    #[default]
    Light,
    Medium,
    High,
}

/// History retention duration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum RetentionPolicy {
    Never,
    Hours24,
    #[default]
    Days30,
    Forever,
}

/// Writing style preset for AI cleanup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AppStyle {
    Plain,
    Formal,
    #[default]
    Casual,
    VeryCasual,
}

/// Maps an application class/name pattern to an app group style.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppStyleRule {
    pub pattern: String,
    pub group_name: String,
    pub style: AppStyle,
}

/// Keyboard or mouse shortcut specification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShortcutBinding {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
    /// Key name (e.g. "Space", "C", "Z") or mouse button (e.g. "Mouse4", "Mouse5").
    pub key: String,
}

impl ShortcutBinding {
    pub fn display(&self) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl");
        }
        if self.meta {
            #[cfg(target_os = "windows")]
            parts.push("Win");
            #[cfg(not(target_os = "windows"))]
            parts.push("Super");
        }
        if self.alt {
            parts.push("Alt");
        }
        if self.shift {
            parts.push("Shift");
        }
        if !self.key.is_empty() {
            parts.push(&self.key);
        }
        parts.join("+")
    }

    pub fn is_mouse_button(&self) -> bool {
        self.key.to_ascii_lowercase().starts_with("mouse")
    }

    pub fn conflicts_with(&self, other: &Self) -> bool {
        self.ctrl == other.ctrl
            && self.alt == other.alt
            && self.shift == other.shift
            && self.meta == other.meta
            && self.key.eq_ignore_ascii_case(&other.key)
    }
}

/// Theme preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

/// Complete persistent user settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub ui_language: String,
    pub selected_languages: Vec<String>,
    pub active_language: String,
    pub last_confident_language: String,
    pub auto_detect_language: bool,
    pub microphone_id: Option<String>,
    pub push_to_talk: ShortcutBinding,
    pub hands_free: Option<ShortcutBinding>,
    pub double_tap_hands_free: bool,
    pub command_mode: ShortcutBinding,
    pub paste_last: ShortcutBinding,
    pub switch_language: Option<ShortcutBinding>,
    pub cleanup_level: CleanupLevel,
    pub allow_press_enter_command: bool,
    pub live_preview_enabled: bool,
    pub live_preview_low_cpu: bool,
    pub play_sounds: bool,
    pub show_idle_bar: bool,
    pub idle_unload_minutes: u32,
    pub retention: RetentionPolicy,
    pub keep_audio_on_success: bool,
    pub ai_enabled: bool,
    pub ai_endpoint: String,
    pub ai_model: String,
    pub allow_remote_ai: bool,
    pub style_rules: Vec<AppStyleRule>,
    pub default_style: AppStyle,
    pub autostart: bool,
    pub check_updates: bool,
    pub theme: ThemeMode,
    pub first_run_completed: bool,
    pub overlay_x: Option<i32>,
    pub overlay_y: Option<i32>,
    pub wayland_restore_token: Option<String>,
    pub evdev_opt_in: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        #[cfg(target_os = "windows")]
        let (ptt, hands_free, double_tap, cmd) = (
            ShortcutBinding {
                ctrl: true,
                alt: false,
                shift: false,
                meta: true,
                key: String::new(),
            },
            Some(ShortcutBinding {
                ctrl: true,
                alt: false,
                shift: false,
                meta: true,
                key: "Space".to_string(),
            }),
            false,
            ShortcutBinding {
                ctrl: true,
                alt: true,
                shift: false,
                meta: true,
                key: String::new(),
            },
        );
        #[cfg(not(target_os = "windows"))]
        let (ptt, hands_free, double_tap, cmd) = (
            ShortcutBinding {
                ctrl: true,
                alt: true,
                shift: false,
                meta: false,
                key: "Space".to_string(),
            },
            None,
            true,
            ShortcutBinding {
                ctrl: true,
                alt: true,
                shift: false,
                meta: false,
                key: "C".to_string(),
            },
        );

        Self {
            ui_language: "en".to_string(),
            selected_languages: vec!["hr".to_string(), "en".to_string()],
            active_language: "hr".to_string(),
            last_confident_language: "hr".to_string(),
            auto_detect_language: false,
            microphone_id: None,
            push_to_talk: ptt,
            hands_free,
            double_tap_hands_free: double_tap,
            command_mode: cmd,
            paste_last: ShortcutBinding {
                ctrl: false,
                alt: true,
                shift: true,
                meta: false,
                key: "Z".to_string(),
            },
            switch_language: None,
            cleanup_level: CleanupLevel::Light,
            allow_press_enter_command: false,
            live_preview_enabled: false,
            live_preview_low_cpu: false,
            play_sounds: true,
            show_idle_bar: true,
            idle_unload_minutes: 10,
            retention: RetentionPolicy::Days30,
            keep_audio_on_success: false,
            ai_enabled: false,
            ai_endpoint: "http://127.0.0.1:11434/v1".to_string(),
            ai_model: String::new(),
            allow_remote_ai: false,
            style_rules: default_style_rules(),
            default_style: AppStyle::Casual,
            autostart: false,
            check_updates: true,
            theme: ThemeMode::System,
            first_run_completed: false,
            overlay_x: None,
            overlay_y: None,
            wayland_restore_token: None,
            evdev_opt_in: false,
        }
    }
}

pub fn default_style_rules() -> Vec<AppStyleRule> {
    vec![
        AppStyleRule {
            pattern: "code,vscode,neovim,nvim,vim,jetbrains,cursor,zed,sublime".into(),
            group_name: "Code editors".into(),
            style: AppStyle::Plain,
        },
        AppStyleRule {
            pattern: "konsole,kitty,alacritty,gnome-terminal,xterm,wezterm,foot,powershell,windowsterminal".into(),
            group_name: "Terminals".into(),
            style: AppStyle::Plain,
        },
        AppStyleRule {
            pattern: "chatgpt,claude,gemini,ollama,lmstudio".into(),
            group_name: "AI chats".into(),
            style: AppStyle::Plain,
        },
        AppStyleRule {
            pattern: "thunderbird,outlook,gmail,mail".into(),
            group_name: "Email".into(),
            style: AppStyle::Formal,
        },
        AppStyleRule {
            pattern: "slack,teams,mattermost,zulip".into(),
            group_name: "Work chat".into(),
            style: AppStyle::Casual,
        },
        AppStyleRule {
            pattern: "whatsapp,telegram,signal,discord,messenger".into(),
            group_name: "Personal messages".into(),
            style: AppStyle::VeryCasual,
        },
    ]
}

impl AppConfig {
    /// Picks the writing style for the given active app class/title.
    pub fn style_for_app(&self, app_id: Option<&str>) -> AppStyle {
        let Some(id) = app_id else {
            return self.default_style;
        };
        let lower = id.to_ascii_lowercase();
        for rule in &self.style_rules {
            if rule
                .pattern
                .split(',')
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty())
                .any(|pat| lower.contains(&pat))
            {
                return rule.style;
            }
        }
        self.default_style
    }

    /// Detects duplicate shortcut bindings across active actions.
    pub fn shortcut_conflicts(&self) -> Vec<(String, String)> {
        let mut active: Vec<(&str, &ShortcutBinding)> = vec![
            ("Push-to-talk", &self.push_to_talk),
            ("Command Mode", &self.command_mode),
            ("Paste last", &self.paste_last),
        ];
        if let Some(ref hf) = self.hands_free {
            active.push(("Hands-free", hf));
        }
        if let Some(ref sl) = self.switch_language {
            active.push(("Switch language", sl));
        }
        let mut conflicts = Vec::new();
        for i in 0..active.len() {
            for j in (i + 1)..active.len() {
                if active[i].1.conflicts_with(active[j].1) {
                    conflicts.push((active[i].0.to_string(), active[j].0.to_string()));
                }
            }
        }
        conflicts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn style_rules_give_plain_text_for_code_and_terminals() {
        let cfg = AppConfig::default();
        assert_eq!(cfg.style_for_app(Some("code / Code")), AppStyle::Plain);
        assert_eq!(cfg.style_for_app(Some("konsole")), AppStyle::Plain);
        assert_eq!(cfg.style_for_app(Some("Thunderbird")), AppStyle::Formal);
        assert_eq!(cfg.style_for_app(Some("Slack")), AppStyle::Casual);
        assert_eq!(cfg.style_for_app(Some("Signal")), AppStyle::VeryCasual);
        assert_eq!(cfg.style_for_app(None), cfg.default_style);
    }

    #[test]
    fn shortcut_conflict_detection_works() {
        let mut cfg = AppConfig::default();
        assert!(cfg.shortcut_conflicts().is_empty());
        cfg.command_mode = cfg.push_to_talk.clone();
        let conflicts = cfg.shortcut_conflicts();
        assert_eq!(conflicts.len(), 1);
    }
}
