use crate::state::AppState;
use serde::{Deserialize, Serialize};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

#[cfg(target_os = "macos")]
#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventSourceKeyState(state_id: i32, key: u16) -> bool;
}

#[cfg(target_os = "windows")]
#[link(name = "user32")]
extern "system" {
    fn GetAsyncKeyState(vkey: i32) -> i16;
}

#[allow(dead_code)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WakePayload {
    pub wake: bool,
    #[serde(default)]
    pub command: String,
}

fn is_ptt_key_down(ptt_key: &str) -> bool {
    if ptt_key == "disabled" || ptt_key.is_empty() {
        return false;
    }

    #[cfg(target_os = "macos")]
    unsafe {
        // HIDSystemState = 0
        let code: u16 = match ptt_key {
            "right_alt" => 61,  // 0x3D Right Option
            "right_meta" => 54, // 0x36 Right Command
            _ => 60,            // 0x3C Right Shift
        };
        CGEventSourceKeyState(0, code)
    }

    #[cfg(target_os = "windows")]
    unsafe {
        let vk: i32 = match ptt_key {
            "right_alt" => 0xA5,  // VK_RMENU
            "right_meta" => 0xA3, // VK_RCONTROL
            _ => 0xA1,            // VK_RSHIFT
        };
        (GetAsyncKeyState(vk) as u16 & 0x8000) != 0
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        false
    }
}

/// Polls global hold-to-talk modifier key every 35ms (<0.01% CPU).
/// Holding >= 180ms prevents accidental triggers while typing uppercase letters with Right Shift.
pub fn spawn_ptt_monitor(app: AppHandle, state: Arc<AppState>) {
    tauri::async_runtime::spawn(async move {
        let mut press_started: Option<Instant> = None;
        let mut active_hold = false;

        loop {
            tokio::time::sleep(Duration::from_millis(35)).await;
            let key_pref = state
                .settings
                .lock()
                .map(|s| s.ptt_key.clone())
                .unwrap_or_else(|_| "right_shift".to_string());

            let down = is_ptt_key_down(&key_pref);
            if down {
                if press_started.is_none() {
                    press_started = Some(Instant::now());
                } else if !active_hold {
                    if let Some(t0) = press_started {
                        if t0.elapsed() >= Duration::from_millis(180) {
                            active_hold = true;
                            state.ptt_active.store(true, Ordering::SeqCst);
                            if let Some(win) = app.get_webview_window("main") {
                                let _ = win.show();
                                let _ = win.set_focus();
                            }
                            let _ = app.emit("jarvis://ptt-start", key_pref);
                        }
                    }
                }
            } else {
                press_started = None;
                if active_hold {
                    active_hold = false;
                    state.ptt_active.store(false, Ordering::SeqCst);
                    let _ = app.emit("jarvis://ptt-release", true);
                }
            }
        }
    });
}

/// Starts or restarts the native macOS on-device wake-word helper (`jarvis-wake`)
/// whenever `assistant_name` or `wake_word_enabled` changes.
pub fn sync_wake_word_listener(app: &AppHandle, state: &Arc<AppState>) {
    state.stop_wake_process();

    #[cfg(target_os = "macos")]
    {
        let (enabled, assistant_name) = state
            .settings
            .lock()
            .map(|s| (s.wake_word_enabled, s.assistant_name.clone()))
            .unwrap_or((true, "Jarvis".to_string()));

        if !enabled {
            return;
        }

        let Some(helper_path) = find_wake_helper_binary() else {
            return;
        };

        let name_arg = if assistant_name.trim().is_empty() {
            "Jarvis".to_string()
        } else {
            assistant_name.trim().to_string()
        };

        let app_clone = app.clone();
        let state_clone = Arc::clone(state);
        tauri::async_runtime::spawn(async move {
            use tokio::io::{AsyncBufReadExt, BufReader};
            let mut cmd = tokio::process::Command::new(helper_path);
            cmd.args(["--name", &name_arg])
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::null());

            if let Ok(mut child) = cmd.spawn() {
                if let Some(pid) = child.id() {
                    if let Ok(mut guard) = state_clone.wake_pid.lock() {
                        *guard = Some(pid);
                    }
                }

                if let Some(stdout) = child.stdout.take() {
                    let mut lines = BufReader::new(stdout).lines();
                    while let Ok(Some(line)) = lines.next_line().await {
                        if let Ok(payload) = serde_json::from_str::<WakePayload>(line.trim()) {
                            if payload.wake && !state_clone.ptt_active.load(Ordering::SeqCst) {
                                if let Some(win) = app_clone.get_webview_window("main") {
                                    let _ = win.show();
                                    let _ = win.set_focus();
                                }
                                let _ = app_clone.emit("jarvis://wake-triggered", payload);
                            }
                        }
                    }
                }

                let _ = child.wait().await;
                if let Ok(mut guard) = state_clone.wake_pid.lock() {
                    *guard = None;
                }
            }
        });
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, state);
    }
}

#[cfg(target_os = "macos")]
fn find_wake_helper_binary() -> Option<std::path::PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join("jarvis-wake");
            if sibling.exists() {
                return Some(sibling);
            }
        }
    }
    let dev_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target/release/jarvis-wake");
    if dev_path.exists() {
        return Some(dev_path);
    }
    None
}
