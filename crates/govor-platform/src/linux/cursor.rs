//! Best-effort Linux AT-SPI cursor context reader.
//! Queries the focused widget on the accessibility bus with a tight 80 ms timeout
//! and strictly skips password fields (`ROLE_PASSWORD_TEXT == 41`).

use std::time::Duration;

use govor_core::pipeline::CursorContext;
use zbus::OwnedObjectPath;

/// Reads up to 64 characters immediately before the cursor from the focused accessible widget.
/// Returns `None` when AT-SPI is disabled, unavailable, slow (> 80 ms), or on a password field.
pub fn read_cursor_context() -> Option<CursorContext> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()?;
    rt.block_on(async {
        tokio::time::timeout(Duration::from_millis(80), read_cursor_context_async())
            .await
            .ok()
            .flatten()
    })
}

async fn read_cursor_context_async() -> Option<CursorContext> {
    let session = zbus::Connection::session().await.ok()?;
    let bus_proxy = zbus::Proxy::new(&session, "org.a11y.Bus", "/org/a11y/bus", "org.a11y.Bus")
        .await
        .ok()?;
    let addr: String = bus_proxy.call("GetAddress", &()).await.ok()?;
    if addr.is_empty() {
        return None;
    }
    let a11y_conn = zbus::connection::Builder::address(addr.as_str())
        .build()
        .await
        .ok()?;

    // Query desktop root's currently focused descendant via org.a11y.atspi.Registry / Desktop.
    let root_proxy = zbus::Proxy::new(
        &a11y_conn,
        "org.a11y.atspi.Registry",
        "/org/a11y/atspi/accessible/root",
        "org.a11y.atspi.Accessible",
    )
    .await
    .ok()?;
    let child_count: i32 = root_proxy.get_property("ChildCount").await.ok()?;
    if child_count <= 0 {
        return None;
    }

    // Walk shallowly (max 6 apps, depth 4) looking for focused Text node.
    for i in 0..child_count.min(24) {
        let Ok((bus_name, path)) = root_proxy
            .call::<_, _, (String, OwnedObjectPath)>("GetChildAtIndex", &(i,))
            .await
        else {
            continue;
        };
        if let Some(ctx) = find_focused_text(&a11y_conn, &bus_name, path.as_str(), 0).await {
            return Some(ctx);
        }
    }
    None
}

const ROLE_PASSWORD_TEXT: u32 = 41;
const STATE_FOCUSED: u32 = 11;

async fn find_focused_text(
    conn: &zbus::Connection,
    dest: &str,
    path: &str,
    depth: usize,
) -> Option<CursorContext> {
    if depth > 4 {
        return None;
    }
    let acc = zbus::Proxy::new(conn, dest, path, "org.a11y.atspi.Accessible")
        .await
        .ok()?;
    let states: Vec<u32> = acc.call("GetState", &()).await.ok()?;
    let bit_idx = (STATE_FOCUSED / 32) as usize;
    let bit_mask = 1u32 << (STATE_FOCUSED % 32);
    let is_focused = states.get(bit_idx).is_some_and(|w| (w & bit_mask) != 0);

    if is_focused {
        let role: u32 = acc.call("GetRole", &()).await.ok()?;
        if role == ROLE_PASSWORD_TEXT {
            return None;
        }
        if let Ok(text_proxy) = zbus::Proxy::new(conn, dest, path, "org.a11y.atspi.Text").await
            && let Ok(caret) = text_proxy.get_property::<i32>("CaretOffset").await
            && caret > 0
        {
            let start = (caret - 64).max(0);
            if let Ok(before) = text_proxy
                .call::<_, _, String>("GetText", &(start, caret))
                .await
            {
                return Some(CursorContext {
                    before,
                    after: String::new(),
                });
            }
        }
        return None;
    }

    let count: i32 = acc.get_property("ChildCount").await.unwrap_or(0);
    for i in 0..count.min(32) {
        if let Ok((c_dest, c_path)) = acc
            .call::<_, _, (String, OwnedObjectPath)>("GetChildAtIndex", &(i,))
            .await
            && let Some(ctx) =
                Box::pin(find_focused_text(conn, &c_dest, c_path.as_str(), depth + 1)).await
        {
            return Some(ctx);
        }
    }
    None
}
