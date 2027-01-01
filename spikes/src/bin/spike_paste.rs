use anyhow::{Context, Result};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, Window};
use x11rb::protocol::xtest::ConnectionExt as _;

const TERMINAL_CLASSES: &[&str] = &[
    "konsole",
    "kitty",
    "alacritty",
    "gnome-terminal",
    "gnome-terminal-server",
    "xterm",
    "urxvt",
    "wezterm",
    "foot",
    "terminator",
    "tilix",
];

fn is_terminal_class(wm_class: &str) -> bool {
    let lower = wm_class.to_ascii_lowercase();
    TERMINAL_CLASSES.iter().any(|t| lower.contains(t))
}

fn intern(conn: &impl Connection, name: &str) -> Result<u32> {
    Ok(conn.intern_atom(false, name.as_bytes())?.reply()?.atom)
}

fn get_active_window(conn: &impl Connection, root: Window) -> Result<Option<Window>> {
    let atom = intern(conn, "_NET_ACTIVE_WINDOW")?;
    let reply = conn
        .get_property(false, root, atom, AtomEnum::WINDOW, 0, 1)?
        .reply()?;
    let win = reply.value32().and_then(|mut it| it.next()).unwrap_or(0);
    Ok((win != 0).then_some(win))
}

fn get_wm_class(conn: &impl Connection, win: Window) -> Result<String> {
    let reply = conn
        .get_property(false, win, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 1024)?
        .reply()?;
    let raw = String::from_utf8_lossy(&reply.value);
    Ok(raw
        .split('\0')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" / "))
}

fn main() -> Result<()> {
    let (conn, screen_num) = x11rb::connect(None).context("failed to connect to X11 display")?;
    let root = conn.setup().roots[screen_num].root;

    let xtest_ver = conn.xtest_get_version(2, 2)?.reply()?;
    println!(
        "XTEST extension version: {}.{}",
        xtest_ver.major_version, xtest_ver.minor_version
    );

    let clipboard_atom = intern(&conn, "CLIPBOARD")?;
    let utf8_atom = intern(&conn, "UTF8_STRING")?;
    let targets_atom = intern(&conn, "TARGETS")?;
    println!("atoms: CLIPBOARD={clipboard_atom}, UTF8_STRING={utf8_atom}, TARGETS={targets_atom}");

    match get_active_window(&conn, root)? {
        Some(win) => {
            let wm_class = get_wm_class(&conn, win)?;
            let terminal = is_terminal_class(&wm_class);
            println!("active window: 0x{win:x}, WM_CLASS={wm_class:?}, is_terminal={terminal}");
            println!(
                "paste chord selected: {}",
                if terminal { "Ctrl+Shift+V" } else { "Ctrl+V" }
            );
        }
        None => println!("no active window reported by _NET_ACTIVE_WINDOW"),
    }

    // Verify Croatian UTF-8 string integrity and terminal classifier
    let sample = "Govor test: č ć ž š đ Č Ć Ž Š Đ — @{}[]€";
    assert!(is_terminal_class("konsole / konsole"));
    assert!(is_terminal_class("Alacritty"));
    assert!(!is_terminal_class("google-chrome / Google-chrome"));
    assert!(!is_terminal_class("code / Code"));
    assert_eq!(sample.chars().count(), 40);
    println!("terminal classifier + Croatian UTF-8 payload check: PASS ({sample})");

    // Verify X11 clipboard owner query
    let owner = conn.get_selection_owner(clipboard_atom)?.reply()?.owner;
    println!("current CLIPBOARD owner window: 0x{owner:x}");

    Ok(())
}
