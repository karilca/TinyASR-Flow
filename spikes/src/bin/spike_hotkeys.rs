use std::collections::HashMap;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xinput::{self, ConnectionExt as _, EventMask, XIEventMask};

const MOD1_ALT_L_MASK: u16 = 1 << 3;
const MOD5_ALTGR_MASK: u16 = 1 << 7;

#[derive(Default)]
struct RepeatTracker {
    last_release: HashMap<u32, Instant>,
    suppressed: usize,
}

impl RepeatTracker {
    fn on_release(&mut self, detail: u32, now: Instant) {
        self.last_release.insert(detail, now);
    }

    fn is_autorepeat_press(&mut self, detail: u32, now: Instant) -> bool {
        if let Some(prev) = self.last_release.get(&detail)
            && now.duration_since(*prev) < Duration::from_millis(8)
        {
            self.suppressed += 1;
            return true;
        }
        false
    }
}

fn is_altgr_chord(mods: u16) -> bool {
    (mods & MOD5_ALTGR_MASK) != 0
}

fn is_left_alt_chord(mods: u16) -> bool {
    (mods & MOD1_ALT_L_MASK) != 0 && !is_altgr_chord(mods)
}

async fn probe_global_shortcuts_portal() -> String {
    match ashpd::desktop::global_shortcuts::GlobalShortcuts::new().await {
        Ok(proxy) => {
            let ver = proxy.version();
            format!("available (interface version {ver})")
        }
        Err(e) => format!("unavailable ({e})"),
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let smoke_ms: u64 = std::env::args()
        .skip_while(|a| a != "--smoke-ms")
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(500);

    // Quick logical check for AltGr vs Alt_L
    assert!(is_altgr_chord(MOD5_ALTGR_MASK));
    assert!(!is_left_alt_chord(MOD5_ALTGR_MASK));
    assert!(is_left_alt_chord(MOD1_ALT_L_MASK));
    println!("AltGr vs Alt_L mask checks: PASS");

    let (conn, screen_num) = x11rb::connect(None).context("failed to connect to X11 display")?;
    let screen = &conn.setup().roots[screen_num];
    let root = screen.root;

    let xi_ver = conn.xinput_xi_query_version(2, 2)?.reply()?;
    println!(
        "XInput2 version: {}.{}",
        xi_ver.major_version, xi_ver.minor_version
    );

    let mask = XIEventMask::RAW_KEY_PRESS
        | XIEventMask::RAW_KEY_RELEASE
        | XIEventMask::RAW_BUTTON_PRESS
        | XIEventMask::RAW_BUTTON_RELEASE;
    conn.xinput_xi_select_events(
        root,
        &[EventMask {
            deviceid: xinput::Device::ALL_MASTER.into(),
            mask: vec![mask],
        }],
    )?;
    conn.flush()?;
    println!("XInput2 raw key+mouse listener active for {smoke_ms} ms ...");

    let deadline = Instant::now() + Duration::from_millis(smoke_ms);
    let mut tracker = RepeatTracker::default();
    let mut key_events = 0usize;
    let mut btn_events = 0usize;

    while Instant::now() < deadline {
        while let Some(event) = conn.poll_for_event()? {
            let now = Instant::now();
            match event {
                Event::XinputRawKeyPress(e) => {
                    if !tracker.is_autorepeat_press(e.detail, now) {
                        key_events += 1;
                        println!("  RawKeyPress detail={}", e.detail);
                    }
                }
                Event::XinputRawKeyRelease(e) => {
                    tracker.on_release(e.detail, now);
                    key_events += 1;
                }
                Event::XinputRawButtonPress(e) => {
                    btn_events += 1;
                    println!("  RawButtonPress detail={}", e.detail);
                }
                Event::XinputRawButtonRelease(_) => {
                    btn_events += 1;
                }
                _ => {}
            }
        }
        tokio::time::sleep(Duration::from_millis(15)).await;
    }

    println!(
        "XInput2 smoke finished: key_events={key_events}, button_events={btn_events}, suppressed_repeats={}",
        tracker.suppressed
    );
    let portal_status = probe_global_shortcuts_portal().await;
    println!("GlobalShortcuts portal probe: {portal_status}");
    Ok(())
}
