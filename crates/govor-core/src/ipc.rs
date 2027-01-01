use serde::{Deserialize, Serialize};

/// Local IPC command sent from `govor-cli` to the running `govor` app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum IpcCommand {
    Toggle,
    Start,
    Stop,
    Cancel,
    Status,
}

/// Reply returned by the running `govor` app over local IPC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IpcResponse {
    pub ok: bool,
    pub state: String,
    pub message: String,
}

/// Socket/pipe name for single-instance local control.
pub fn ipc_socket_name() -> String {
    #[cfg(windows)]
    {
        "govor-ipc-v1".to_string()
    }
    #[cfg(not(windows))]
    {
        if let Ok(runtime) = std::env::var("XDG_RUNTIME_DIR")
            && !runtime.is_empty()
        {
            return format!("{runtime}/govor-ipc-v1.sock");
        }
        let user = std::env::var("USER").unwrap_or_else(|_| "user".to_string());
        std::env::temp_dir()
            .join(format!("govor-ipc-{user}.sock"))
            .to_string_lossy()
            .to_string()
    }
}
