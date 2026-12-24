use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OverlaySettings {
    pub pos_x: f32,
    pub pos_y: f32,
    pub width: f32,
    pub height: f32,
    pub visible: bool,
    pub toggle_hotkey: String,
    pub output_root: String,
    pub selected_match: Option<String>,
    pub selected_round: Option<String>,
    pub panel_alpha: u8,
}

impl Default for OverlaySettings {
    fn default() -> Self {
        Self {
            pos_x: 24.0,
            pos_y: 24.0,
            width: 560.0,
            height: 520.0,
            visible: true,
            toggle_hotkey: "F9".to_string(),
            output_root: "processed_output".to_string(),
            selected_match: None,
            selected_round: None,
            panel_alpha: 215,
        }
    }
}

impl OverlaySettings {
    pub fn load(path: &Path) -> Self {
        if path.exists() {
            if let Ok(content) = std::fs::read_to_string(path) {
                if let Ok(cfg) = serde_json::from_str::<OverlaySettings>(&content) {
                    return cfg;
                }
            }
        }
        Self::default()
    }

    pub fn save(&self, path: &Path) {
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, json);
        }
    }
}
