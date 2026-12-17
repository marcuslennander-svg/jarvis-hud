use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JarvisSettings {
    pub provider: String, // "auto", "gemini", "openai", "anthropic", "ollama"
    pub api_key: String,
    pub model: String,
    pub ollama_url: String,
    pub voice_enabled: bool,
    pub voice_name: String,
    pub speech_rate: u32,
    pub always_on_top: bool,
    pub image_notifications: bool,
    pub allow_shell_commands: bool,
    pub widget_mode: String, // "deck", "pill", "corner"
}

impl Default for JarvisSettings {
    fn default() -> Self {
        let default_voice = if cfg!(target_os = "windows") {
            "George".to_string()
        } else {
            "Daniel".to_string()
        };
        Self {
            provider: "gemini".to_string(),
            api_key: String::new(),
            model: "gemini-2.5-flash".to_string(),
            ollama_url: "http://127.0.0.1:11434".to_string(),
            voice_enabled: true,
            voice_name: default_voice,
            speech_rate: 192,
            always_on_top: true,
            image_notifications: true,
            allow_shell_commands: true,
            widget_mode: "orb".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProtocolStep {
    pub kind: String, // "open_app", "open_url", "shell", "applescript", "volume", "dark_mode", "image_search", "screen_guide", "show_desktop", "listening_ports"
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomProtocol {
    pub id: String,
    pub name: String,
    pub trigger_phrase: String,
    pub description: String,
    pub category: String,
    pub steps: Vec<ProtocolStep>,
    pub jarvis_reply: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatHistoryEntry {
    pub role: String,
    pub content: String,
}

pub struct AppState {
    pub settings: Mutex<JarvisSettings>,
    pub protocols: Mutex<Vec<CustomProtocol>>,
    pub history: Mutex<Vec<ChatHistoryEntry>>,
    pub abort_generation: AtomicU64,
    pub speech_pid: Mutex<Option<u32>>,
    pub http_client: reqwest::Client,
    pub config_dir: PathBuf,
}

impl AppState {
    pub fn new() -> Self {
        let config_dir = dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("jarvis-hud");
        let _ = fs::create_dir_all(&config_dir);

        let settings_path = config_dir.join("settings.json");
        let settings: JarvisSettings = fs::read_to_string(&settings_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();

        let protocols_path = config_dir.join("protocols.json");
        let protocols: Vec<CustomProtocol> = fs::read_to_string(&protocols_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(default_stark_protocols);

        let http_client = reqwest::Client::builder()
            .user_agent("JARVIS-StarkHUD/7.0 (CrossPlatform; Tauri Rust Assistant; +https://starkindustries.local)")
            .timeout(std::time::Duration::from_secs(20))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        Self {
            settings: Mutex::new(settings),
            protocols: Mutex::new(protocols),
            history: Mutex::new(Vec::new()),
            abort_generation: AtomicU64::new(0),
            speech_pid: Mutex::new(None),
            http_client,
            config_dir,
        }
    }

    pub fn save_settings(&self, updated: JarvisSettings) -> Result<(), String> {
        let path = self.config_dir.join("settings.json");
        let json = serde_json::to_string_pretty(&updated).map_err(|e| e.to_string())?;
        fs::write(path, json).map_err(|e| e.to_string())?;
        if let Ok(mut lock) = self.settings.lock() {
            *lock = updated;
        }
        Ok(())
    }

    pub fn save_protocols(&self, list: Vec<CustomProtocol>) -> Result<(), String> {
        let path = self.config_dir.join("protocols.json");
        let json = serde_json::to_string_pretty(&list).map_err(|e| e.to_string())?;
        fs::write(path, json).map_err(|e| e.to_string())?;
        if let Ok(mut lock) = self.protocols.lock() {
            *lock = list;
        }
        Ok(())
    }

    pub fn current_generation(&self) -> u64 {
        self.abort_generation.load(Ordering::SeqCst)
    }

    pub fn trigger_abort(&self) -> u64 {
        let next = self.abort_generation.fetch_add(1, Ordering::SeqCst) + 1;
        if let Ok(mut pid_guard) = self.speech_pid.lock() {
            if let Some(pid) = pid_guard.take() {
                kill_process_by_pid(pid);
            }
        }
        next
    }
}

pub fn kill_process_by_pid(pid: u32) {
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("taskkill")
            .args(["/F", "/T", "/PID", &pid.to_string()])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = std::process::Command::new("kill")
            .args(["-9", &pid.to_string()])
            .status();
    }
}

pub fn default_stark_protocols() -> Vec<CustomProtocol> {
    vec![
        CustomProtocol {
            id: "workshop-mode".to_string(),
            name: "Stark Workshop Protocol".to_string(),
            trigger_phrase: "workshop protocol".to_string(),
            description: "Engages Dark Mode, calibrates workshop audio to 35%, and scans active dev ports.".to_string(),
            category: "Stark Protocols".to_string(),
            steps: vec![
                ProtocolStep {
                    kind: "dark_mode".to_string(),
                    value: "true".to_string(),
                },
                ProtocolStep {
                    kind: "volume".to_string(),
                    value: "35".to_string(),
                },
                ProtocolStep {
                    kind: "listening_ports".to_string(),
                    value: "".to_string(),
                },
            ],
            jarvis_reply: "Workshop Protocol engaged, sir. Dark optics active, audio calibrated to 35%, and local listening ports scanned.".to_string(),
        },
        CustomProtocol {
            id: "stealth-protocol".to_string(),
            name: "Mark VII Stealth Protocol".to_string(),
            trigger_phrase: "stealth protocol".to_string(),
            description: "Mutes system audio immediately, enables Dark Mode, and drops signature.".to_string(),
            category: "Stark Protocols".to_string(),
            steps: vec![
                ProtocolStep {
                    kind: "volume".to_string(),
                    value: "0".to_string(),
                },
                ProtocolStep {
                    kind: "dark_mode".to_string(),
                    value: "true".to_string(),
                },
            ],
            jarvis_reply: "Stealth Protocol active. Acoustic output zeroed and optical signature minimized, sir.".to_string(),
        },
        CustomProtocol {
            id: "clean-slate".to_string(),
            name: "Clean Slate Desktop Protocol".to_string(),
            trigger_phrase: "clean slate protocol".to_string(),
            description: "Minimizes background application clutter so you have a clear workspace.".to_string(),
            category: "Stark Protocols".to_string(),
            steps: vec![ProtocolStep {
                kind: "show_desktop".to_string(),
                value: "".to_string(),
            }],
            jarvis_reply: "Clean Slate Protocol complete, sir. Background clutter cleared from your primary display.".to_string(),
        },
        CustomProtocol {
            id: "aerospace-recon".to_string(),
            name: "Jet Propulsion Visual Recon".to_string(),
            trigger_phrase: "jet turbine schematics".to_string(),
            description: "Searches live high-resolution jet propulsion imagery, pins to HUD widget, and fires recon notification.".to_string(),
            category: "Stark Protocols".to_string(),
            steps: vec![ProtocolStep {
                kind: "image_search".to_string(),
                value: "jet engine turbine".to_string(),
            }],
            jarvis_reply: "Pulling high-resolution jet turbine propulsion references into your Visual Recon Widget now, sir.".to_string(),
        },
    ]
}
