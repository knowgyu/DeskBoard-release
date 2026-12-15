use std::{fs, path::PathBuf};
pub struct Probe(pub Option<PathBuf>);
#[tauri::command]
pub fn metric(window: tauri::WebviewWindow, probe: tauri::State<Probe>, name: String, value: f64) {
    if let Some(root) = &probe.0 {
        if name.chars().all(|c| c.is_ascii_alphanumeric()) {
            let _ = fs::write(
                root.join(format!("{}-{}-{name}", std::process::id(), window.label())),
                value.to_string(),
            );
        }
    }
}
