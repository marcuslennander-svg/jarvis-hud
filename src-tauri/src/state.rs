use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn default_assistant_name() -> String {
    "Jarvis".to_string()
}
fn default_true() -> bool {
    true
}
fn default_ptt_key() -> String {
    "right_shift".to_string()
}
fn default_auto_retract_secs() -> u64 {
    5
}
fn default_provider() -> String {
    "gemini".to_string()
}
fn default_model() -> String {
    "gemini-3.5-flash-lite".to_string()
}
fn default_ollama_url() -> String {
    "http://127.0.0.1:11434".to_string()
}
fn default_voice_name() -> String {
    if cfg!(target_os = "windows") {
        "George".to_string()
    } else {
        "Daniel".to_string()
    }
}
fn default_speech_rate() -> u32 {
    192
}
fn default_widget_mode() -> String {
    "orb".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JarvisSettings {
    #[serde(default = "default_provider")]
    pub provider: String, // "gemini", "auto", "openai", "anthropic", "ollama"
    #[serde(default)]
    pub api_key: String,
    #[serde(default = "default_model")]
    pub model: String,
    #[serde(default = "default_ollama_url")]
    pub ollama_url: String,
    #[serde(default = "default_true")]
    pub voice_enabled: bool,
    #[serde(default = "default_voice_name")]
    pub voice_name: String,
    #[serde(default = "default_speech_rate")]
    pub speech_rate: u32,
    #[serde(default = "default_true")]
    pub always_on_top: bool,
    #[serde(default = "default_true")]
    pub image_notifications: bool,
    #[serde(default = "default_true")]
    pub allow_shell_commands: bool,
    #[serde(default = "default_widget_mode")]
    pub widget_mode: String,
    #[serde(default = "default_assistant_name")]
    pub assistant_name: String,
    #[serde(default = "default_true")]
    pub wake_word_enabled: bool,
    #[serde(default = "default_ptt_key")]
    pub ptt_key: String, // "right_shift" | "right_alt" | "right_meta" | "disabled"
    #[serde(default = "default_auto_retract_secs")]
    pub auto_retract_secs: u64,
}

impl Default for JarvisSettings {
    fn default() -> Self {
        Self {
            provider: default_provider(),
            api_key: String::new(),
            model: default_model(),
            ollama_url: default_ollama_url(),
            voice_enabled: true,
            voice_name: default_voice_name(),
            speech_rate: default_speech_rate(),
            always_on_top: true,
            image_notifications: true,
            allow_shell_commands: true,
            widget_mode: default_widget_mode(),
            assistant_name: default_assistant_name(),
            wake_word_enabled: true,
            ptt_key: default_ptt_key(),
            auto_retract_secs: default_auto_retract_secs(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProtocolStep {
    pub kind: String,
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
    pub wake_pid: Mutex<Option<u32>>,
    pub ptt_active: AtomicBool,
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
            .user_agent("JARVIS-StarkHUD/8.0 (CrossPlatform; Tauri Rust Assistant)")
            .timeout(std::time::Duration::from_secs(20))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        Self {
            settings: Mutex::new(settings),
            protocols: Mutex::new(protocols),
            history: Mutex::new(Vec::new()),
            abort_generation: AtomicU64::new(0),
            speech_pid: Mutex::new(None),
            wake_pid: Mutex::new(None),
            ptt_active: AtomicBool::new(false),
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

    pub fn stop_wake_process(&self) {
        if let Ok(mut guard) = self.wake_pid.lock() {
            if let Some(pid) = guard.take() {
                kill_process_by_pid(pid);
            }
        }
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
            name: "Workshop Protocol".to_string(),
            trigger_phrase: "workshop protocol".to_string(),
            description: "Engages Dark Mode, calibrates audio to 35%, and scans active dev ports.".to_string(),
            category: "Protocols".to_string(),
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
            jarvis_reply: "Workshop Protocol engaged, sir. Dark mode active, audio at 35%, and local listening ports scanned.".to_string(),
        },
        CustomProtocol {
            id: "stealth-protocol".to_string(),
            name: "Stealth Protocol".to_string(),
            trigger_phrase: "stealth protocol".to_string(),
            description: "Mutes system audio immediately and enables Dark Mode.".to_string(),
            category: "Protocols".to_string(),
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
            jarvis_reply: "Stealth Protocol active. Audio muted and dark mode enabled, sir.".to_string(),
        },
        CustomProtocol {
            id: "clean-slate".to_string(),
            name: "Clean Slate Desktop".to_string(),
            trigger_phrase: "clean slate protocol".to_string(),
            description: "Minimizes background application clutter for a clean workspace.".to_string(),
            category: "Protocols".to_string(),
            steps: vec![ProtocolStep {
                kind: "show_desktop".to_string(),
                value: "".to_string(),
            }],
            jarvis_reply: "Clean Slate complete, sir. Workspace cleared.".to_string(),
        },
        CustomProtocol {
            id: "aerospace-recon".to_string(),
            name: "Jet Propulsion Visual Recon".to_string(),
            trigger_phrase: "jet turbine schematics".to_string(),
            description: "Searches high-resolution jet propulsion imagery and dispatches a notification.".to_string(),
            category: "Protocols".to_string(),
            steps: vec![ProtocolStep {
                kind: "image_search".to_string(),
                value: "jet engine turbine".to_string(),
            }],
            jarvis_reply: "Pulling high-resolution jet turbine references now, sir.".to_string(),
        },
    ]
}
