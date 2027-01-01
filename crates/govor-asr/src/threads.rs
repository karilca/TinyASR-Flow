/// Returns the recommended TinyASR thread count: physical cores capped at 4.
pub fn recommended_threads() -> usize {
    #[cfg(target_os = "linux")]
    {
        if let Some(cores) = detect_linux_physical_cores() {
            return cores.clamp(1, 4);
        }
    }
    let logical = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(2);
    // Conservative half-logical heuristic for SMT/Hyper-Threading machines.
    (logical / 2).clamp(1, 4)
}

#[cfg(target_os = "linux")]
fn detect_linux_physical_cores() -> Option<usize> {
    use std::collections::HashSet;
    let mut ids = HashSet::new();
    let entries = std::fs::read_dir("/sys/devices/system/cpu").ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let s = name.to_string_lossy();
        if !s.starts_with("cpu") || !s[3..].bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let topo = entry.path().join("topology");
        let pkg = std::fs::read_to_string(topo.join("physical_package_id")).ok();
        let core = std::fs::read_to_string(topo.join("core_id")).ok();
        if let (Some(p), Some(c)) = (pkg, core) {
            ids.insert((p.trim().to_string(), c.trim().to_string()));
        }
    }
    (!ids.is_empty()).then_some(ids.len())
}
