use crate::image_search::{self, ImageResult};
use crate::link_embeds::LinkEmbed;
use crate::notifications;
use crate::state::{self, AppState, CustomProtocol};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandCatalogItem {
    pub id: String,
    pub title: String,
    pub prompt: String,
    pub category: String,
    pub badge: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionExecutionTrace {
    pub tool: String,
    pub summary: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssistantTurnResult {
    pub reply: String,
    pub transcript: Option<String>,
    pub mode_used: String,
    pub asked_for_image: bool,
    pub notification_sent: bool,
    pub images: Vec<ImageResult>,
    pub embeds: Vec<LinkEmbed>,
    pub elapsed_ms: u64,
    pub screen_capture_data_url: Option<String>,
    pub files_found: Vec<String>,
    pub traces: Vec<ActionExecutionTrace>,
}

/// Scans standard OS Application directories (macOS /Applications or Windows Start Menu + core utilities)
/// to dynamically expose installed applications as voice/text commands.
pub fn scan_installed_apps() -> Vec<String> {
    let mut apps = BTreeSet::new();

    #[cfg(target_os = "macos")]
    {
        let mut dirs_to_scan = vec![
            PathBuf::from("/Applications"),
            PathBuf::from("/System/Applications"),
            PathBuf::from("/System/Applications/Utilities"),
        ];
        if let Some(home) = dirs::home_dir() {
            dirs_to_scan.push(home.join("Applications"));
        }
        for dir in dirs_to_scan {
            if let Ok(entries) = fs::read_dir(dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.extension().and_then(|e| e.to_str()) == Some("app") {
                        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                            apps.insert(stem.to_string());
                        }
                    }
                }
            }
        }
    }

    #[cfg(target_os = "windows")]
    {
        for builtin in [
            "File Explorer",
            "Notepad",
            "Calculator",
            "Task Manager",
            "Microsoft Edge",
            "Windows Terminal",
            "PowerShell",
            "Command Prompt",
            "Paint",
            "Settings",
        ] {
            apps.insert(builtin.to_string());
        }
        let mut roots = Vec::new();
        if let Ok(pd) = std::env::var("ProgramData") {
            roots.push(PathBuf::from(pd).join(r"Microsoft\Windows\Start Menu\Programs"));
        }
        if let Ok(ad) = std::env::var("APPDATA") {
            roots.push(PathBuf::from(ad).join(r"Microsoft\Windows\Start Menu\Programs"));
        }
        for root in roots {
            collect_windows_shortcuts(&root, 0, &mut apps);
        }
    }

    apps.into_iter().collect()
}

#[cfg(target_os = "windows")]
fn collect_windows_shortcuts(dir: &PathBuf, depth: usize, out: &mut BTreeSet<String>) {
    if depth > 2 || out.len() > 80 {
        return;
    }
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                collect_windows_shortcuts(&p, depth + 1, out);
            } else if p.extension().and_then(|e| e.to_str()).map(|s| s.eq_ignore_ascii_case("lnk")).unwrap_or(false) {
                if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                    let lower = stem.to_lowercase();
                    if !lower.contains("uninstall") && !lower.contains("readme") && !lower.contains("help") {
                        out.insert(stem.to_string());
                    }
                }
            }
        }
    }
}

pub fn build_command_catalog(protocols: &[CustomProtocol]) -> Vec<CommandCatalogItem> {
    let os_badge = if cfg!(target_os = "windows") { "Windows" } else { "macOS" };
    let file_mgr = if cfg!(target_os = "windows") { "Explorer" } else { "Finder" };
    let search_badge = if cfg!(target_os = "windows") { "File Index" } else { "Spotlight" };
    let overview_title = if cfg!(target_os = "windows") {
        "Open Windows Task View"
    } else {
        "Launch Mission Control"
    };
    let overview_prompt = if cfg!(target_os = "windows") {
        "Open Task View"
    } else {
        "Open Mission Control"
    };

    let mut items = vec![
        // 1. Visual Recon & Image Search (with Native OS Notification)
        CommandCatalogItem {
            id: "img-jwst".into(),
            title: "Image Recon: James Webb Nebula".into(),
            prompt: "Search for an image of Carina Nebula James Webb".into(),
            category: "Visual Recon".into(),
            badge: "Notifies + Widget".into(),
            description: "Searches high-res space imagery, pins to HUD Widget, and sends native desktop notification.".into(),
        },
        CommandCatalogItem {
            id: "img-jet".into(),
            title: "Image Recon: F-22 Raptor Aerospace".into(),
            prompt: "Search for an image of F-22 Raptor aircraft".into(),
            category: "Visual Recon".into(),
            badge: "Notifies + Widget".into(),
            description: "Acquires aerospace reference photos and fires Visual Recon notification.".into(),
        },
        CommandCatalogItem {
            id: "img-supercar".into(),
            title: "Image Recon: Porsche 911 GT3 RS".into(),
            prompt: "Search for an image of Porsche 911 GT3".into(),
            category: "Visual Recon".into(),
            badge: "Notifies + Widget".into(),
            description: "Fetches automotive engineering visuals into the Recon Widget.".into(),
        },
        CommandCatalogItem {
            id: "img-fusion".into(),
            title: "Image Recon: Tokamak Fusion Reactor".into(),
            prompt: "Search for an image of Tokamak fusion plasma".into(),
            category: "Visual Recon".into(),
            badge: "Notifies + Widget".into(),
            description: "Pulls real arc/fusion reactor plasma photography with desktop notification.".into(),
        },
        // 2. Skydive Screen Vision & Overlay Guide
        CommandCatalogItem {
            id: "sky-capture".into(),
            title: "Skydive: Capture & Inspect My Screen".into(),
            prompt: "Capture my screen and inspect active workspace".into(),
            category: "Skydive Vision".into(),
            badge: "Live Vision".into(),
            description: "Captures live desktop feed into HUD Vision Widget + reports active app context.".into(),
        },
        CommandCatalogItem {
            id: "sky-guide-cc".into(),
            title: "Skydive Overlay: Point to Top-Right Controls".into(),
            prompt: "Show screen guide at top right for System Controls".into(),
            category: "Skydive Vision".into(),
            badge: "HUD Overlay".into(),
            description: "Projects a click-through holographic Stark targeting reticle onto top-right screen.".into(),
        },
        CommandCatalogItem {
            id: "sky-guide-tl".into(),
            title: "Skydive Overlay: Point to Top-Left Corner".into(),
            prompt: "Show screen guide at top left for System Menu".into(),
            category: "Skydive Vision".into(),
            badge: "HUD Overlay".into(),
            description: "Projects a holographic screen pointer onto top-left display corner.".into(),
        },
        CommandCatalogItem {
            id: "sky-guide-dock".into(),
            title: "Skydive Overlay: Highlight Taskbar / Dock".into(),
            prompt: "Show screen guide at bottom center for Taskbar / Dock".into(),
            category: "Skydive Vision".into(),
            badge: "HUD Overlay".into(),
            description: "Draws a click-through holographic HUD reticle above the bottom Taskbar/Dock.".into(),
        },
        // 3. Window Management & Computer Use
        CommandCatalogItem {
            id: "win-left".into(),
            title: "Tile Active Window Left 50%".into(),
            prompt: "Tile window left".into(),
            category: "Window & Desktop".into(),
            badge: "Computer Use".into(),
            description: "Snaps the active application window to the left half of your screen.".into(),
        },
        CommandCatalogItem {
            id: "win-right".into(),
            title: "Tile Active Window Right 50%".into(),
            prompt: "Tile window right".into(),
            category: "Window & Desktop".into(),
            badge: "Computer Use".into(),
            description: "Snaps the active application window to the right half of your screen.".into(),
        },
        CommandCatalogItem {
            id: "win-max".into(),
            title: "Maximize Frontmost Window".into(),
            prompt: "Maximize window".into(),
            category: "Window & Desktop".into(),
            badge: "Computer Use".into(),
            description: "Expands the active window across your usable display area.".into(),
        },
        CommandCatalogItem {
            id: "win-center".into(),
            title: "Center Focus Window (75%)".into(),
            prompt: "Center active window".into(),
            category: "Window & Desktop".into(),
            badge: "Computer Use".into(),
            description: "Centers the active window cleanly at 75% screen dimensions.".into(),
        },
        CommandCatalogItem {
            id: "win-mission".into(),
            title: overview_title.into(),
            prompt: overview_prompt.into(),
            category: "Window & Desktop".into(),
            badge: os_badge.into(),
            description: "Triggers native bird's-eye window overview.".into(),
        },
        CommandCatalogItem {
            id: "win-desk".into(),
            title: "Show Clean Desktop".into(),
            prompt: "Show desktop".into(),
            category: "Window & Desktop".into(),
            badge: os_badge.into(),
            description: "Minimizes/hides background windows to reveal your Desktop.".into(),
        },
        // 4. Hardware, Audio & System Control
        CommandCatalogItem {
            id: "sys-dark".into(),
            title: "Toggle System Dark / Light Mode".into(),
            prompt: "Toggle dark mode".into(),
            category: "System Control".into(),
            badge: os_badge.into(),
            description: "Switches native OS dark/light appearance mode instantaneously.".into(),
        },
        CommandCatalogItem {
            id: "sys-vol-50".into(),
            title: "Calibrate Audio Volume to 50%".into(),
            prompt: "Set volume to 50%".into(),
            category: "System Control".into(),
            badge: "Audio".into(),
            description: "Sets system audio output volume to 50%.".into(),
        },
        CommandCatalogItem {
            id: "sys-mute".into(),
            title: "Mute System Audio".into(),
            prompt: "Mute volume".into(),
            category: "System Control".into(),
            badge: "Audio".into(),
            description: "Silences system audio output immediately.".into(),
        },
        CommandCatalogItem {
            id: "sys-unmute".into(),
            title: "Unmute System Audio".into(),
            prompt: "Unmute volume".into(),
            category: "System Control".into(),
            badge: "Audio".into(),
            description: "Restores system audio output.".into(),
        },
        CommandCatalogItem {
            id: "sys-batt".into(),
            title: "Arc Core & Battery Diagnostics".into(),
            prompt: "Full system and battery diagnostics".into(),
            category: "System Control".into(),
            badge: "Telemetry".into(),
            description: "Reports CPU load, memory pressure, JARVIS footprint, disk, and power cells.".into(),
        },
        CommandCatalogItem {
            id: "sys-procs".into(),
            title: "Scan Top CPU & Memory Processes".into(),
            prompt: "Show top CPU processes".into(),
            category: "System Control".into(),
            badge: "Diagnostics".into(),
            description: "Lists the heaviest processes currently consuming CPU and RAM.".into(),
        },
        CommandCatalogItem {
            id: "sys-net".into(),
            title: "Network & IP Recon Scan".into(),
            prompt: "Check network and IP status".into(),
            category: "System Control".into(),
            badge: "Network".into(),
            description: "Inspects local IPv4 address and active network interfaces.".into(),
        },
        CommandCatalogItem {
            id: "sys-ports".into(),
            title: "Scan Active Listening Dev Ports".into(),
            prompt: "Show listening TCP ports".into(),
            category: "Developer Workshop".into(),
            badge: "DevOps".into(),
            description: "Lists all local servers & ports listening on TCP.".into(),
        },
        CommandCatalogItem {
            id: "sys-sleep".into(),
            title: "Put Display to Sleep".into(),
            prompt: "Sleep display".into(),
            category: "System Control".into(),
            badge: "Power".into(),
            description: "Powers down display panels immediately.".into(),
        },
        // 5. Media Control
        CommandCatalogItem {
            id: "med-play".into(),
            title: "Play / Pause Active Media".into(),
            prompt: "Play pause music".into(),
            category: "Media & Audio".into(),
            badge: "Media".into(),
            description: "Toggles media playback (Spotify, Apple Music, YouTube, system media).".into(),
        },
        CommandCatalogItem {
            id: "med-next".into(),
            title: "Skip to Next Track".into(),
            prompt: "Next track".into(),
            category: "Media & Audio".into(),
            badge: "Media".into(),
            description: "Advances to the next track in active media player.".into(),
        },
        CommandCatalogItem {
            id: "med-now".into(),
            title: "Inspect Now Playing Track".into(),
            prompt: "What song is playing?".into(),
            category: "Media & Audio".into(),
            badge: "Media".into(),
            description: "Reads current artist and track title from active music player.".into(),
        },
        // 6. Files, Clipboard & Timers
        CommandCatalogItem {
            id: "file-downloads".into(),
            title: "List Recent Files in Downloads".into(),
            prompt: "Show recent files in Downloads".into(),
            category: "Files & Workspace".into(),
            badge: file_mgr.into(),
            description: format!("Lists latest files in Downloads with one-click Preview & {} reveal.", file_mgr),
        },
        CommandCatalogItem {
            id: "file-pdfs".into(),
            title: "Search Local PDF Documents".into(),
            prompt: "Find PDF files on my computer".into(),
            category: "Files & Workspace".into(),
            badge: search_badge.into(),
            description: "Locates PDF documents across your user folders rapidly.".into(),
        },
        CommandCatalogItem {
            id: "clip-inspect".into(),
            title: "Analyze Current Clipboard".into(),
            prompt: "Inspect clipboard contents".into(),
            category: "Productivity".into(),
            badge: "Clipboard".into(),
            description: "Reads clipboard text, counts words/chars, and previews safely.".into(),
        },
        CommandCatalogItem {
            id: "clip-uuid".into(),
            title: "Generate & Copy Cryptographic UUID".into(),
            prompt: "Generate a UUID and copy to clipboard".into(),
            category: "Developer Workshop".into(),
            badge: "Dev".into(),
            description: "Generates a fresh UUID and places it directly on your clipboard.".into(),
        },
        CommandCatalogItem {
            id: "clip-pass".into(),
            title: "Generate 24-Char High-Entropy Key".into(),
            prompt: "Generate a secure password".into(),
            category: "Developer Workshop".into(),
            badge: "Security".into(),
            description: "Creates a 24-character cryptographic key and copies it to clipboard.".into(),
        },
        CommandCatalogItem {
            id: "timer-10s".into(),
            title: "Set 10-Second Demo Tactical Timer".into(),
            prompt: "Set a timer for 10 seconds".into(),
            category: "Productivity".into(),
            badge: "Notifies".into(),
            description: "Starts a background Rust countdown that fires voice + native OS Notification.".into(),
        },
        CommandCatalogItem {
            id: "timer-5m".into(),
            title: "Set 5-Minute Focus Sprint Timer".into(),
            prompt: "Set a timer for 5 minutes".into(),
            category: "Productivity".into(),
            badge: "Notifies".into(),
            description: "Runs a 5-minute sprint timer with HUD & desktop notification alert.".into(),
        },
        // 7. Live Web Knowledge, Weather & Engineering Math
        CommandCatalogItem {
            id: "web-weather".into(),
            title: "Live Atmospheric Weather Telemetry".into(),
            prompt: "What is the weather right now?".into(),
            category: "Web & Intelligence".into(),
            badge: "Live API".into(),
            description: "Queries live meteorological conditions, temperature, wind, and humidity.".into(),
        },
        CommandCatalogItem {
            id: "web-wiki".into(),
            title: "Encyclopedic Briefing: Quantum Computing".into(),
            prompt: "Tell me about Quantum computing".into(),
            category: "Web & Intelligence".into(),
            badge: "Knowledge".into(),
            description: "Pulls verified knowledge briefing via Wikipedia REST intelligence.".into(),
        },
        CommandCatalogItem {
            id: "calc-orbital".into(),
            title: "Engineering Math: Escape Velocity Calc".into(),
            prompt: "Calculate sqrt(2 * 6.674e-11 * 5.972e24 / 6.371e6)".into(),
            category: "Web & Intelligence".into(),
            badge: "Pure Rust".into(),
            description: "Evaluates Earth's escape velocity in m/s using built-in Rust scientific engine.".into(),
        },
    ];

    for p in protocols {
        items.push(CommandCatalogItem {
            id: format!("proto-{}", p.id),
            title: p.name.clone(),
            prompt: p.trigger_phrase.clone(),
            category: p.category.clone(),
            badge: "Protocol".into(),
            description: p.description.clone(),
        });
    }

    for app_name in scan_installed_apps().into_iter().take(45) {
        items.push(CommandCatalogItem {
            id: format!("app-{}", app_name.to_lowercase().replace(' ', "-")),
            title: format!("Launch {}", app_name),
            prompt: format!("Open {}", app_name),
            category: "Installed Apps".into(),
            badge: "App".into(),
            description: format!("Launches or focuses {} on your system.", app_name),
        });
    }

    items
}

/// Cross-platform silent PowerShell runner on Windows (CREATE_NO_WINDOW prevents console flashes).
#[cfg(target_os = "windows")]
pub async fn run_powershell(script: &str) -> Result<String, String> {
    let out = tokio::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .await
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        if stderr.is_empty() {
            Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
        } else {
            Err(stderr)
        }
    }
}

/// Captures the live primary display into a compressed JPEG base64 data URL for Skydive Vision (macOS + Windows).
pub async fn capture_screen_data_url() -> Result<String, String> {
    let tmp_path = std::env::temp_dir().join("jarvis_skydive_frame.jpg");

    #[cfg(target_os = "macos")]
    {
        let status = tokio::process::Command::new("screencapture")
            .args(["-x", "-C", "-t", "jpg"])
            .arg(&tmp_path)
            .status()
            .await
            .map_err(|e| format!("screencapture failed: {}", e))?;

        if !status.success() {
            return Err("Screen capture permission required in macOS System Settings > Privacy & Security > Screen Recording.".to_string());
        }

        let _ = tokio::process::Command::new("sips")
            .args(["-Z", "1280"])
            .arg(&tmp_path)
            .output()
            .await;
    }

    #[cfg(target_os = "windows")]
    {
        let dest = tmp_path.to_string_lossy().replace('\'', "''");
        let ps = format!(
            r#"
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
$b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$bmp = New-Object System.Drawing.Bitmap($b.Width, $b.Height)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
$targetW = [Math]::Min(1280, $b.Width)
$targetH = [int]($b.Height * ($targetW / [double]$b.Width))
$resized = New-Object System.Drawing.Bitmap($bmp, $targetW, $targetH)
$resized.Save('{dest}', [System.Drawing.Imaging.ImageFormat]::Jpeg)
$g.Dispose(); $bmp.Dispose(); $resized.Dispose()
"#,
            dest = dest
        );
        run_powershell(&ps).await?;
    }

    let bytes = tokio::fs::read(&tmp_path)
        .await
        .map_err(|e| format!("Failed reading capture: {}", e))?;
    let _ = tokio::fs::remove_file(&tmp_path).await;
    Ok(format!("data:image/jpeg;base64,{}", BASE64.encode(bytes)))
}

/// Projects a click-through holographic Stark HUD reticle directly onto the user's screen (macOS & Windows!).
pub fn project_screen_guide_overlay(
    app: &AppHandle,
    x_pct: f64,
    y_pct: f64,
    label: &str,
) -> Result<String, String> {
    let clean_label = label.trim();
    let encoded_label = urlencoding::encode(if clean_label.is_empty() {
        "TARGET ACQUIRED"
    } else {
        clean_label
    });
    let url_str = format!("index.html?overlay=1&label={}", encoded_label);

    let main_win = app.get_webview_window("main");
    let monitor = main_win
        .as_ref()
        .and_then(|w| w.current_monitor().ok().flatten())
        .or_else(|| app.primary_monitor().ok().flatten());

    let (screen_w, screen_h, origin_x, origin_y) = if let Some(m) = monitor {
        let scale = m.scale_factor();
        let size = m.size();
        let pos = m.position();
        (
            size.width as f64 / scale,
            size.height as f64 / scale,
            pos.x as f64 / scale,
            pos.y as f64 / scale,
        )
    } else {
        (1440.0, 900.0, 0.0, 0.0)
    };

    let overlay_w = 280.0;
    let overlay_h = 190.0;
    let clamped_x = x_pct.clamp(4.0, 96.0) / 100.0;
    let clamped_y = y_pct.clamp(4.0, 96.0) / 100.0;
    let target_x = (origin_x + screen_w * clamped_x - overlay_w / 2.0)
        .clamp(origin_x, origin_x + screen_w - overlay_w);
    let target_y = (origin_y + screen_h * clamped_y - overlay_h / 2.0)
        .clamp(origin_y, origin_y + screen_h - overlay_h);

    if let Some(existing) = app.get_webview_window("guide-overlay") {
        let _ = existing.set_position(tauri::LogicalPosition::new(target_x, target_y));
        let _ = existing.set_ignore_cursor_events(true);
        let _ = existing.show();
        let _ = existing.emit("jarvis://overlay-update", clean_label.to_string());
    } else {
        let win = WebviewWindowBuilder::new(app, "guide-overlay", WebviewUrl::App(url_str.into()))
            .title("J.A.R.V.I.S. Holographic Guide")
            .inner_size(overlay_w, overlay_h)
            .position(target_x, target_y)
            .decorations(false)
            .transparent(true)
            .always_on_top(true)
            .resizable(false)
            .focused(false)
            .shadow(false)
            .skip_taskbar(true)
            .build()
            .map_err(|e| e.to_string())?;
        let _ = win.set_ignore_cursor_events(true);
    }

    let app_clone = app.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(5500)).await;
        if let Some(w) = app_clone.get_webview_window("guide-overlay") {
            let _ = w.hide();
        }
    });

    Ok(format!(
        "Projected holographic HUD guide \"{}\" at ({:.0}%, {:.0}%).",
        clean_label, x_pct, y_pct
    ))
}

pub async fn control_application(app_name: &str, action: &str) -> Result<String, String> {
    let clean = app_name
        .trim()
        .trim_end_matches(".app")
        .trim_end_matches(".exe")
        .replace('"', "");
    if clean.is_empty() {
        return Err("No application name specified.".into());
    }

    #[cfg(target_os = "macos")]
    {
        match action {
            "open" | "launch" | "activate" => {
                let out = tokio::process::Command::new("open")
                    .args(["-a", &clean])
                    .output()
                    .await
                    .map_err(|e| e.to_string())?;
                if out.status.success() {
                    Ok(format!("Opened {}.", clean))
                } else {
                    Err(format!(
                        "Could not locate application '{}': {}",
                        clean,
                        String::from_utf8_lossy(&out.stderr).trim()
                    ))
                }
            }
            "quit" | "close" => {
                let script = format!("tell application \"{}\" to quit", clean);
                run_applescript(&script).await?;
                Ok(format!("Sent quit signal to {}.", clean))
            }
            "hide" => {
                let script = format!(
                    "tell application \"System Events\" to set visible of process \"{}\" to false",
                    clean
                );
                run_applescript(&script).await?;
                Ok(format!("Hidden {}.", clean))
            }
            _ => Err(format!("Unsupported app action: {}", action)),
        }
    }

    #[cfg(target_os = "windows")]
    {
        let escaped = clean.replace('\'', "''");
        match action {
            "open" | "launch" | "activate" => {
                let alias = match clean.to_lowercase().as_str() {
                    "file explorer" | "explorer" | "finder" => Some("explorer.exe"),
                    "notepad" => Some("notepad.exe"),
                    "calculator" | "calc" => Some("calc.exe"),
                    "task manager" => Some("taskmgr.exe"),
                    "command prompt" | "cmd" => Some("cmd.exe"),
                    "powershell" => Some("powershell.exe"),
                    "windows terminal" | "terminal" => Some("wt.exe"),
                    "microsoft edge" | "edge" | "safari" => Some("msedge.exe"),
                    "chrome" | "google chrome" => Some("chrome.exe"),
                    "paint" => Some("mspaint.exe"),
                    "settings" | "system settings" => Some("ms-settings:"),
                    _ => None,
                };
                if let Some(target_bin) = alias {
                    let ps = format!("Start-Process '{}'", target_bin);
                    run_powershell(&ps).await?;
                    return Ok(format!("Launched {}.", clean));
                }

                // Search Start Menu shortcuts (.lnk) or launch via Start-Process directly
                let ps = format!(
                    r#"
$q = '*{escaped}*.lnk'
$dirs = @("$env:ProgramData\Microsoft\Windows\Start Menu\Programs", "$env:APPDATA\Microsoft\Windows\Start Menu\Programs")
$lnk = Get-ChildItem -Path $dirs -Filter $q -Recurse -ErrorAction SilentlyContinue | Select-Object -First 1
if ($lnk) {{
    Start-Process $lnk.FullName
}} else {{
    Start-Process '{escaped}'
}}
"#,
                    escaped = escaped
                );
                run_powershell(&ps).await?;
                Ok(format!("Launched {}.", clean))
            }
            "quit" | "close" | "hide" => {
                let ps = format!(
                    "Get-Process | Where-Object {{ $_.ProcessName -like '*{}*' -or $_.MainWindowTitle -like '*{}*' }} | Stop-Process -Force -ErrorAction SilentlyContinue",
                    escaped, escaped
                );
                run_powershell(&ps).await?;
                Ok(format!("Closed {}.", clean))
            }
            _ => Err(format!("Unsupported app action: {}", action)),
        }
    }
}

pub async fn manage_window_action(action: &str) -> Result<String, String> {
    #[cfg(target_os = "macos")]
    {
        match action {
            "mission_control" => {
                let _ = tokio::process::Command::new("open")
                    .args(["-a", "Mission Control"])
                    .status()
                    .await;
                return Ok("Engaged macOS Mission Control.".into());
            }
            "show_desktop" => {
                let script = "tell application \"Finder\" to activate\ntell application \"System Events\" to set visible of every process whose visible is true and name is not \"Finder\" and name is not \"jarvis-hud\" and name is not \"J.A.R.V.I.S.\" to false";
                run_applescript(script).await?;
                return Ok("Cleared background windows to reveal Desktop.".into());
            }
            _ => {}
        }

        let position_size_expr = match action {
            "left" => "set position of frontWin to {0, 25}\nset size of frontWin to {sw div 2, sh - 25}",
            "right" => "set position of frontWin to {sw div 2, 25}\nset size of frontWin to {sw div 2, sh - 25}",
            "maximize" => "set position of frontWin to {0, 25}\nset size of frontWin to {sw, sh - 25}",
            "center" => "set position of frontWin to {sw div 8, sh div 8}\nset size of frontWin to {(sw * 3) div 4, (sh * 3) div 4}",
            _ => return Err(format!("Unknown window layout action '{}'", action)),
        };

        let script = format!(
            r#"
tell application "Finder"
    set deskBounds to bounds of window of desktop
    set sw to item 3 of deskBounds
    set sh to item 4 of deskBounds
end tell
tell application "System Events"
    set targetProcs to (every process whose frontmost is true and name is not "jarvis-hud" and name is not "J.A.R.V.I.S.")
    if (count of targetProcs) is 0 then
        set targetProcs to (every process whose visible is true and name is not "jarvis-hud" and name is not "J.A.R.V.I.S." and name is not "Finder")
    end if
    if (count of targetProcs) > 0 then
        set p to item 1 of targetProcs
        if (count of windows of p) > 0 then
            set frontWin to window 1 of p
            {position_size_expr}
            return name of p
        end if
    end if
end tell
return "Desktop"
"#,
            position_size_expr = position_size_expr
        );

        let target_name = run_applescript(&script).await?;
        return Ok(format!(
            "Applied '{}' window geometry to {}.",
            action,
            if target_name.trim().is_empty() {
                "active window"
            } else {
                target_name.trim()
            }
        ));
    }

    #[cfg(target_os = "windows")]
    {
        match action {
            "mission_control" => {
                run_powershell("Start-Process 'explorer.exe' 'shell:::{3080F90E-D7AD-11D9-BD98-0000947B0257}'").await?;
                return Ok("Engaged Windows Task View.".into());
            }
            "show_desktop" => {
                run_powershell("(New-Object -ComObject Shell.Application).ToggleDesktop()").await?;
                return Ok("Toggled Windows Clean Desktop view.".into());
            }
            _ => {}
        }

        let ps = format!(
            r#"
Add-Type -AssemblyName System.Windows.Forms
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class JarvisWinMgr {{
    [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr hWnd, int X, int Y, int nWidth, int nHeight, bool bRepaint);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);
}}
"@ -ErrorAction SilentlyContinue
$wa = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
$proc = Get-Process | Where-Object {{ $_.MainWindowHandle -ne 0 -and $_.ProcessName -notlike '*jarvis*' }} | Select-Object -First 1
if ($proc) {{
    $h = $proc.MainWindowHandle
    [void][JarvisWinMgr]::ShowWindow($h, 9) # SW_RESTORE
    switch ('{action}') {{
        'left'     {{ [void][JarvisWinMgr]::MoveWindow($h, $wa.X, $wa.Y, [int]($wa.Width / 2), $wa.Height, $true) }}
        'right'    {{ [void][JarvisWinMgr]::MoveWindow($h, $wa.X + [int]($wa.Width / 2), $wa.Y, [int]($wa.Width / 2), $wa.Height, $true) }}
        'maximize' {{ [void][JarvisWinMgr]::ShowWindow($h, 3) }}
        'center'   {{ [void][JarvisWinMgr]::MoveWindow($h, $wa.X + [int]($wa.Width / 8), $wa.Y + [int]($wa.Height / 8), [int]($wa.Width * 0.75), [int]($wa.Height * 0.75), $true) }}
    }}
    Write-Output $proc.ProcessName
}}
"#,
            action = action
        );
        let target = run_powershell(&ps).await?;
        return Ok(format!(
            "Applied '{}' window geometry to {}.",
            action,
            if target.is_empty() { "active window" } else { &target }
        ));
    }
}

pub async fn system_control(action: &str, value: &str) -> Result<String, String> {
    #[cfg(target_os = "macos")]
    {
        match action {
            "set_volume" => {
                let vol: u32 = value
                    .trim()
                    .trim_end_matches('%')
                    .parse()
                    .unwrap_or(50)
                    .min(100);
                run_applescript(&format!("set volume output volume {}", vol)).await?;
                Ok(format!("Audio output calibrated to {}%.", vol))
            }
            "volume_up" => {
                run_applescript("set volume output volume ((output volume of (get volume settings)) + 12)").await?;
                Ok("Increased system audio output by 12%.".into())
            }
            "volume_down" => {
                run_applescript("set volume output volume ((output volume of (get volume settings)) - 12)").await?;
                Ok("Reduced system audio output by 12%.".into())
            }
            "mute" => {
                run_applescript("set volume with output muted").await?;
                Ok("System audio muted.".into())
            }
            "unmute" => {
                run_applescript("set volume without output muted").await?;
                Ok("System audio unmuted.".into())
            }
            "dark_mode_toggle" => {
                let res = run_applescript(
                    "tell application \"System Events\" to tell appearance preferences to set dark mode to not dark mode\ntell application \"System Events\" to tell appearance preferences to return dark mode",
                )
                .await?;
                let mode = if res.trim() == "true" {
                    "Dark Mode"
                } else {
                    "Light Mode"
                };
                Ok(format!("Switched macOS optics to {}.", mode))
            }
            "dark_mode_on" => {
                run_applescript("tell application \"System Events\" to tell appearance preferences to set dark mode to true").await?;
                Ok("Dark Mode optics engaged.".into())
            }
            "dark_mode_off" => {
                run_applescript("tell application \"System Events\" to tell appearance preferences to set dark mode to false").await?;
                Ok("Light Mode optics engaged.".into())
            }
            "sleep_display" => {
                let _ = tokio::process::Command::new("pmset")
                    .arg("displaysleepnow")
                    .status()
                    .await;
                Ok("Putting displays to sleep now, sir.".into())
            }
            "screensaver" => {
                let _ = tokio::process::Command::new("open")
                    .args(["-a", "ScreenSaverEngine"])
                    .status()
                    .await;
                Ok("Engaged macOS Screen Saver.".into())
            }
            "network_info" => {
                let out = run_shell_raw(
                    "ipconfig getifaddr en0 2>/dev/null || ipconfig getifaddr en1 2>/dev/null || echo 'Offline'; scutil --nwi | head -n 8",
                )
                .await?;
                Ok(format!("Network Telemetry:\n{}", out.trim()))
            }
            "top_processes" => {
                let out = run_shell_raw("ps -Aceo pcpu,pmem,comm -r | head -n 9").await?;
                Ok(format!("Top Active Processes (CPU% / MEM%):\n{}", out.trim()))
            }
            "listening_ports" => {
                let out =
                    run_shell_raw("lsof -iTCP -sTCP:LISTEN -P -n 2>/dev/null | head -n 12").await?;
                if out.trim().is_empty() {
                    Ok("No user-space TCP servers are currently listening on local ports.".into())
                } else {
                    Ok(format!("Active Listening TCP Ports:\n{}", out.trim()))
                }
            }
            "battery_report" => {
                let out = run_shell_raw("pmset -g batt").await?;
                Ok(format!("Power Cell Diagnostics:\n{}", out.trim()))
            }
            "disk_report" => {
                let out = run_shell_raw("df -h /").await?;
                Ok(format!("Primary Storage Array:\n{}", out.trim()))
            }
            _ => Err(format!("Unsupported system control action '{}'", action)),
        }
    }

    #[cfg(target_os = "windows")]
    {
        match action {
            "set_volume" => {
                let vol: u32 = value
                    .trim()
                    .trim_end_matches('%')
                    .parse()
                    .unwrap_or(50)
                    .min(100);
                // Reset to 0 using 50 volume-down steps, then step up (each step = 2%)
                let steps = vol / 2;
                let ps = format!(
                    "$w = New-Object -ComObject WScript.Shell; 1..50 | ForEach-Object {{ $w.SendKeys([char]174) }}; if ({steps} -gt 0) {{ 1..{steps} | ForEach-Object {{ $w.SendKeys([char]175) }} }}",
                    steps = steps
                );
                run_powershell(&ps).await?;
                Ok(format!("Windows audio output calibrated to ~{}%.", vol))
            }
            "volume_up" => {
                run_powershell("$w = New-Object -ComObject WScript.Shell; 1..6 | ForEach-Object { $w.SendKeys([char]175) }").await?;
                Ok("Increased Windows audio output by 12%.".into())
            }
            "volume_down" => {
                run_powershell("$w = New-Object -ComObject WScript.Shell; 1..6 | ForEach-Object { $w.SendKeys([char]174) }").await?;
                Ok("Reduced Windows audio output by 12%.".into())
            }
            "mute" | "unmute" => {
                run_powershell("$w = New-Object -ComObject WScript.Shell; $w.SendKeys([char]173)").await?;
                Ok(format!("Toggled Windows audio mute ({}).", action))
            }
            "dark_mode_toggle" | "dark_mode_on" | "dark_mode_off" => {
                let target_light_val = match action {
                    "dark_mode_on" => "0",
                    "dark_mode_off" => "1",
                    _ => "$(if ((Get-ItemProperty -Path 'HKCU:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize' -Name AppsUseLightTheme -ErrorAction SilentlyContinue).AppsUseLightTheme -eq 0) { 1 } else { 0 })",
                };
                let ps = format!(
                    "$p = 'HKCU:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize'; $v = {v}; Set-ItemProperty -Path $p -Name AppsUseLightTheme -Value $v; Set-ItemProperty -Path $p -Name SystemUsesLightTheme -Value $v; if ($v -eq 0) {{ 'Dark Mode' }} else {{ 'Light Mode' }}",
                    v = target_light_val
                );
                let mode = run_powershell(&ps).await?;
                Ok(format!("Switched Windows 10/11 theme optics to {}.", mode))
            }
            "sleep_display" => {
                let ps = r#"Add-Type -MemberDefinition '[DllImport("user32.dll")] public static extern int SendMessage(int hWnd, int hMsg, int wParam, int lParam);' -Name WinMon -Namespace Jarvis -ErrorAction SilentlyContinue; [void][Jarvis.WinMon]::SendMessage(-1, 0x0112, 0xF170, 2)"#;
                let _ = run_powershell(ps).await;
                Ok("Putting Windows displays to sleep now, sir.".into())
            }
            "screensaver" => {
                let _ = run_powershell("rundll32.exe user32.dll,LockWorkStation").await;
                Ok("Locked Windows workstation.".into())
            }
            "network_info" => {
                let out = run_powershell("Get-NetIPAddress -AddressFamily IPv4 | Where-Object { $_.IPAddress -ne '127.0.0.1' } | Select-Object InterfaceAlias,IPAddress | Format-Table -AutoSize | Out-String").await?;
                Ok(format!("Network Telemetry:\n{}", out.trim()))
            }
            "top_processes" => {
                let out = run_powershell("Get-Process | Sort-Object CPU -Descending | Select-Object -First 9 ProcessName,Id,@{N='RAM_MB';E={[math]::Round($_.WorkingSet64/1MB,1)}} | Format-Table -AutoSize | Out-String").await?;
                Ok(format!("Top Active Windows Processes:\n{}", out.trim()))
            }
            "listening_ports" => {
                let out = run_powershell("Get-NetTCPConnection -State Listen -ErrorAction SilentlyContinue | Select-Object -First 12 LocalAddress,LocalPort,OwningProcess | Format-Table -AutoSize | Out-String").await?;
                Ok(format!("Active Listening TCP Ports:\n{}", out.trim()))
            }
            "battery_report" => {
                let out = run_powershell("Get-CimInstance Win32_Battery | Select-Object Name,EstimatedChargeRemaining,BatteryStatus | Format-List | Out-String").await?;
                Ok(format!("Power Cell Diagnostics:\n{}", if out.is_empty() { "AC Mains Direct (Desktop PC)" } else { out.trim() }))
            }
            "disk_report" => {
                let out = run_powershell("Get-PSDrive -PSProvider FileSystem | Select-Object Name,@{N='Free_GB';E={[math]::Round($_.Free/1GB,1)}},@{N='Used_GB';E={[math]::Round($_.Used/1GB,1)}} | Format-Table -AutoSize | Out-String").await?;
                Ok(format!("Storage Drives:\n{}", out.trim()))
            }
            _ => Err(format!("Unsupported system control action '{}'", action)),
        }
    }
}

pub async fn media_control(action: &str) -> Result<String, String> {
    #[cfg(target_os = "macos")]
    {
        let script = match action {
            "play_pause" => {
                r#"
if application "Spotify" is running then
    tell application "Spotify" to playpause
    return "Toggled Spotify playback."
else if application "Music" is running then
    tell application "Music" to playpause
    return "Toggled Apple Music playback."
else
    tell application "Music" to playpause
    return "Triggered Apple Music playback."
end if
"#
            }
            "next" => {
                r#"
if application "Spotify" is running then
    tell application "Spotify" to next track
    return "Skipped to next track on Spotify."
else
    tell application "Music" to next track
    return "Skipped to next track on Apple Music."
end if
"#
            }
            "previous" => {
                r#"
if application "Spotify" is running then
    tell application "Spotify" to previous track
    return "Returned to previous track on Spotify."
else
    tell application "Music" to previous track
    return "Returned to previous track on Apple Music."
end if
"#
            }
            "now_playing" => {
                r#"
if application "Spotify" is running then
    tell application "Spotify"
        if player state is playing then
            return "Playing on Spotify: " & (name of current track) & " — " & (artist of current track)
        end if
    end tell
end if
if application "Music" is running then
    tell application "Music"
        if player state is playing then
            return "Playing on Apple Music: " & (name of current track) & " — " & (artist of current track)
        end if
    end tell
end if
return "No active audio stream is currently playing in Spotify or Apple Music, sir."
"#
            }
            _ => return Err(format!("Unknown media action '{}'", action)),
        };
        return run_applescript(script).await;
    }

    #[cfg(target_os = "windows")]
    {
        match action {
            "play_pause" => {
                run_powershell("$w = New-Object -ComObject WScript.Shell; $w.SendKeys([char]179)").await?;
                Ok("Toggled Windows system media playback.".into())
            }
            "next" => {
                run_powershell("$w = New-Object -ComObject WScript.Shell; $w.SendKeys([char]176)").await?;
                Ok("Skipped to next media track.".into())
            }
            "previous" => {
                run_powershell("$w = New-Object -ComObject WScript.Shell; $w.SendKeys([char]177)").await?;
                Ok("Returned to previous media track.".into())
            }
            "now_playing" => {
                let out = run_powershell("$p = Get-Process Spotify -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowTitle -ne '' } | Select-Object -First 1; if ($p) { $p.MainWindowTitle } else { '' }").await?;
                if !out.is_empty() && out != "Spotify" && out != "Spotify Free" && out != "Spotify Premium" {
                    Ok(format!("Playing on Spotify: {}", out))
                } else {
                    Ok("No track title currently broadcast by Spotify on Windows, sir.".into())
                }
            }
            _ => Err(format!("Unknown media action '{}'", action)),
        }
    }
}

pub async fn spotlight_file_search(
    query: &str,
    recent_downloads: bool,
) -> Result<Vec<String>, String> {
    if recent_downloads {
        let downloads = dirs::download_dir().unwrap_or_else(|| PathBuf::from("."));
        let mut entries: Vec<_> = fs::read_dir(&downloads)
            .map_err(|e| e.to_string())?
            .flatten()
            .filter_map(|e| {
                let meta = e.metadata().ok()?;
                let mtime = meta.modified().ok()?;
                let name = e.file_name().to_string_lossy().to_string();
                if name.starts_with('.') {
                    return None;
                }
                Some((mtime, e.path().to_string_lossy().to_string()))
            })
            .collect();
        entries.sort_by(|a, b| b.0.cmp(&a.0));
        return Ok(entries.into_iter().take(10).map(|(_, p)| p).collect());
    }

    let safe_q = query.replace('"', "").replace('\'', "");

    #[cfg(target_os = "macos")]
    {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/Users"));
        let out = tokio::process::Command::new("mdfind")
            .args(["-onlyin", &home.to_string_lossy(), "-name", &safe_q])
            .output()
            .await
            .map_err(|e| e.to_string())?;
        let text = String::from_utf8_lossy(&out.stdout);
        let results: Vec<String> = text
            .lines()
            .filter(|p| !p.contains("/Library/") && !p.contains("/."))
            .take(10)
            .map(|s| s.to_string())
            .collect();
        return Ok(results);
    }

    #[cfg(target_os = "windows")]
    {
        let ps = format!(
            r#"
$dirs = @("$env:USERPROFILE\Downloads", "$env:USERPROFILE\Documents", "$env:USERPROFILE\Desktop")
Get-ChildItem -Path $dirs -Filter '*{q}*' -File -Recurse -Depth 3 -ErrorAction SilentlyContinue |
    Select-Object -First 10 -ExpandProperty FullName
"#,
            q = safe_q
        );
        let out = run_powershell(&ps).await?;
        let results = out
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();
        return Ok(results);
    }
}

pub async fn clipboard_tool(action: &str) -> Result<String, String> {
    match action {
        "read" | "inspect" => {
            let text = read_from_clipboard().await?;
            if text.trim().is_empty() {
                Ok("Your clipboard is currently empty, sir.".into())
            } else {
                let words = text.split_whitespace().count();
                let chars = text.chars().count();
                let preview: String = text.chars().take(340).collect();
                Ok(format!(
                    "Clipboard holds {} words ({} chars):\n\"{}{}\"",
                    words,
                    chars,
                    preview,
                    if chars > 340 { "…" } else { "" }
                ))
            }
        }
        "uuid" => {
            let uuid = generate_v4_pseudo_uuid();
            copy_to_clipboard(&uuid).await?;
            Ok(format!(
                "Generated UUID `{}` and copied it to your clipboard, sir.",
                uuid
            ))
        }
        "password" => {
            let key = generate_high_entropy_key(24);
            copy_to_clipboard(&key).await?;
            Ok(format!(
                "Generated 24-character high-entropy key `{}` and copied it to your clipboard.",
                key
            ))
        }
        _ => Err("Unknown clipboard operation".into()),
    }
}

fn generate_v4_pseudo_uuid() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let h1 = RandomState::new().build_hasher().finish();
    let h2 = RandomState::new().build_hasher().finish();
    let b = ((h1 as u128) << 64) | (h2 as u128);
    let b = (b & 0xffffffff_ffff_0fff_3fff_ffffffffffff) | 0x00000000_0000_4000_8000_000000000000;
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        (b >> 96) as u32,
        ((b >> 80) & 0xffff) as u16,
        ((b >> 64) & 0xffff) as u16,
        ((b >> 48) & 0xffff) as u16,
        (b & 0xffffffffffff) as u64
    )
}

fn generate_high_entropy_key(len: usize) -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    const CHARSET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789!@#%^*_+-=";
    let mut out = String::with_capacity(len);
    for i in 0..len {
        let mut hasher = RandomState::new().build_hasher();
        hasher.write_usize(i);
        let idx = (hasher.finish() as usize) % CHARSET.len();
        out.push(CHARSET[idx] as char);
    }
    out
}

async fn read_from_clipboard() -> Result<String, String> {
    #[cfg(target_os = "macos")]
    {
        let out = tokio::process::Command::new("pbpaste")
            .output()
            .await
            .map_err(|e| e.to_string())?;
        return Ok(String::from_utf8_lossy(&out.stdout).to_string());
    }
    #[cfg(target_os = "windows")]
    {
        return run_powershell("Get-Clipboard -Raw").await;
    }
}

pub async fn copy_to_clipboard(text: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        use tokio::io::AsyncWriteExt;
        let mut child = tokio::process::Command::new("pbcopy")
            .stdin(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(text.as_bytes())
                .await
                .map_err(|e| e.to_string())?;
        }
        let _ = child.wait().await;
        return Ok(());
    }
    #[cfg(target_os = "windows")]
    {
        let escaped = text.replace('\'', "''");
        let _ = run_powershell(&format!("Set-Clipboard -Value '{}'", escaped)).await?;
        return Ok(());
    }
}

pub fn schedule_timer(
    app: AppHandle,
    state: Arc<AppState>,
    seconds: u64,
    label: String,
) -> String {
    let gen = state.current_generation();
    let desc = if label.trim().is_empty() {
        "Tactical countdown".to_string()
    } else {
        label.trim().to_string()
    };
    let desc_clone = desc.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(seconds)).await;
        if state.current_generation() != gen {
            return;
        }
        let msg = format!("Sir, your timer for \"{}\" is complete.", desc_clone);
        notifications::send_native_notification(
            &app,
            "J.A.R.V.I.S. • Timer Complete",
            &desc_clone,
            &msg,
            "timer",
            None,
            0,
        );
        speak_text(&state, &msg);
    });

    if seconds >= 60 {
        format!(
            "Timer engaged for {:.1} minutes (\"{}\"), sir. I'll notify you upon completion.",
            seconds as f64 / 60.0,
            desc
        )
    } else {
        format!(
            "Countdown engaged for {} seconds (\"{}\"), sir. Standing by.",
            seconds, desc
        )
    }
}

pub async fn fetch_live_weather(
    client: &reqwest::Client,
    location: &str,
) -> Result<String, String> {
    let loc_part = if location.trim().is_empty() {
        String::new()
    } else {
        urlencoding::encode(location.trim()).into_owned()
    };
    let url = format!("https://wttr.in/{}?format=j1", loc_part);
    let resp = client.get(&url).send().await.map_err(|e| e.to_string())?;
    let val: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;

    let current = val
        .get("current_condition")
        .and_then(|c| c.as_array())
        .and_then(|a| a.first())
        .ok_or_else(|| "Weather data unavailable".to_string())?;

    let area = val
        .get("nearest_area")
        .and_then(|n| n.as_array())
        .and_then(|a| a.first())
        .and_then(|a| a.get("areaName"))
        .and_then(|n| n.as_array())
        .and_then(|a| a.first())
        .and_then(|v| v.get("value"))
        .and_then(|s| s.as_str())
        .unwrap_or(if location.is_empty() {
            "Local Sector"
        } else {
            location
        });

    let temp_c = current.get("temp_C").and_then(|v| v.as_str()).unwrap_or("?");
    let feels_c = current
        .get("FeelsLikeC")
        .and_then(|v| v.as_str())
        .unwrap_or(temp_c);
    let humidity = current
        .get("humidity")
        .and_then(|v| v.as_str())
        .unwrap_or("?");
    let wind_kmph = current
        .get("windspeedKmph")
        .and_then(|v| v.as_str())
        .unwrap_or("?");
    let desc = current
        .get("weatherDesc")
        .and_then(|d| d.as_array())
        .and_then(|a| a.first())
        .and_then(|v| v.get("value"))
        .and_then(|s| s.as_str())
        .unwrap_or("Clear");

    Ok(format!(
        "Atmospheric telemetry for {}: {}°C (feels like {}°C), {}. Humidity at {}% with {} km/h winds, sir.",
        area, temp_c, feels_c, desc, humidity, wind_kmph
    ))
}

pub async fn fetch_wikipedia_card(
    client: &reqwest::Client,
    topic: &str,
) -> Result<(String, LinkEmbed, Option<ImageResult>), String> {
    let search_url = format!(
        "https://en.wikipedia.org/w/api.php?action=opensearch&search={}&limit=1&namespace=0&format=json",
        urlencoding::encode(topic.trim())
    );
    let search_val: serde_json::Value = client
        .get(&search_url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;

    let canonical = search_val
        .as_array()
        .and_then(|a| a.get(1))
        .and_then(|titles| titles.as_array())
        .and_then(|t| t.first())
        .and_then(|s| s.as_str())
        .unwrap_or(topic.trim());

    let summary_url = format!(
        "https://en.wikipedia.org/api/rest_v1/page/summary/{}",
        urlencoding::encode(&canonical.replace(' ', "_"))
    );
    let sum_val: serde_json::Value = client
        .get(&summary_url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;

    let extract = sum_val
        .get("extract")
        .and_then(|e| e.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("No archive entry found for '{}'.", topic))?;

    let title = sum_val
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or(canonical)
        .to_string();
    let short_desc = sum_val
        .get("description")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| extract.chars().take(120).collect());
    let page_url = sum_val
        .get("content_urls")
        .and_then(|c| c.get("desktop"))
        .and_then(|d| d.get("page"))
        .and_then(|p| p.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("https://en.wikipedia.org/wiki/{}", urlencoding::encode(&canonical.replace(' ', "_"))));
    let thumb_url = sum_val
        .get("thumbnail")
        .and_then(|t| t.get("source"))
        .and_then(|s| s.as_str())
        .map(|s| s.to_string());
    let orig_url = sum_val
        .get("originalimage")
        .and_then(|t| t.get("source"))
        .and_then(|s| s.as_str())
        .map(|s| s.to_string());

    let embed = LinkEmbed {
        url: page_url.clone(),
        title: title.clone(),
        description: short_desc,
        domain: "en.wikipedia.org".to_string(),
        image_url: thumb_url.clone().or_else(|| orig_url.clone()),
        embed_kind: "article".to_string(),
        embed_url: None,
    };

    let image = orig_url.or(thumb_url).map(|img| ImageResult {
        title,
        image_url: img.clone(),
        thumbnail_url: img,
        source_url: page_url,
        provider: "Wikipedia".to_string(),
        width: None,
        height: None,
    });

    Ok((extract, embed, image))
}

pub async fn fetch_wikipedia_summary(
    client: &reqwest::Client,
    topic: &str,
) -> Result<String, String> {
    let (extract, _, _) = fetch_wikipedia_card(client, topic).await?;
    Ok(extract)
}

/// Pure-Rust recursive-descent scientific expression evaluator (0 external dependencies, works identically on Windows & macOS!).
pub async fn evaluate_math_expression(expr: &str) -> Result<String, String> {
    let val = eval_scientific(expr)?;
    if (val - val.round()).abs() < 1e-11 && val.abs() < 1e15 {
        Ok(format!("{}", val.round() as i64))
    } else {
        Ok(format!("{:.6}", val)
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string())
    }
}

fn eval_scientific(input: &str) -> Result<f64, String> {
    struct Parser<'a> {
        bytes: &'a [u8],
        pos: usize,
    }
    impl<'a> Parser<'a> {
        fn skip_ws(&mut self) {
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
                self.pos += 1;
            }
        }
        fn parse_expr(&mut self) -> Result<f64, String> {
            let mut v = self.parse_term()?;
            loop {
                self.skip_ws();
                if self.pos < self.bytes.len() && self.bytes[self.pos] == b'+' {
                    self.pos += 1;
                    v += self.parse_term()?;
                } else if self.pos < self.bytes.len() && self.bytes[self.pos] == b'-' {
                    self.pos += 1;
                    v -= self.parse_term()?;
                } else {
                    break;
                }
            }
            Ok(v)
        }
        fn parse_term(&mut self) -> Result<f64, String> {
            let mut v = self.parse_power()?;
            loop {
                self.skip_ws();
                if self.pos < self.bytes.len() && self.bytes[self.pos] == b'*' {
                    if self.pos + 1 < self.bytes.len() && self.bytes[self.pos + 1] == b'*' {
                        break;
                    }
                    self.pos += 1;
                    v *= self.parse_power()?;
                } else if self.pos < self.bytes.len() && self.bytes[self.pos] == b'/' {
                    self.pos += 1;
                    v /= self.parse_power()?;
                } else {
                    break;
                }
            }
            Ok(v)
        }
        fn parse_power(&mut self) -> Result<f64, String> {
            let base = self.parse_unary()?;
            self.skip_ws();
            if self.pos < self.bytes.len() && self.bytes[self.pos] == b'^' {
                self.pos += 1;
                let exp = self.parse_power()?;
                Ok(base.powf(exp))
            } else if self.pos + 1 < self.bytes.len()
                && self.bytes[self.pos] == b'*'
                && self.bytes[self.pos + 1] == b'*'
            {
                self.pos += 2;
                let exp = self.parse_power()?;
                Ok(base.powf(exp))
            } else {
                Ok(base)
            }
        }
        fn parse_unary(&mut self) -> Result<f64, String> {
            self.skip_ws();
            if self.pos < self.bytes.len() && self.bytes[self.pos] == b'-' {
                self.pos += 1;
                Ok(-self.parse_unary()?)
            } else if self.pos < self.bytes.len() && self.bytes[self.pos] == b'+' {
                self.pos += 1;
                self.parse_unary()
            } else {
                self.parse_atom()
            }
        }
        fn parse_atom(&mut self) -> Result<f64, String> {
            self.skip_ws();
            if self.pos >= self.bytes.len() {
                return Err("Unexpected end of expression".into());
            }
            if self.bytes[self.pos] == b'(' {
                self.pos += 1;
                let v = self.parse_expr()?;
                self.skip_ws();
                if self.pos >= self.bytes.len() || self.bytes[self.pos] != b')' {
                    return Err("Missing closing parenthesis".into());
                }
                self.pos += 1;
                return Ok(v);
            }
            if self.bytes[self.pos].is_ascii_alphabetic() {
                let start = self.pos;
                while self.pos < self.bytes.len()
                    && (self.bytes[self.pos].is_ascii_alphanumeric()
                        || self.bytes[self.pos] == b'_')
                {
                    self.pos += 1;
                }
                let ident = std::str::from_utf8(&self.bytes[start..self.pos])
                    .unwrap_or("")
                    .to_lowercase();
                self.skip_ws();
                if self.pos < self.bytes.len() && self.bytes[self.pos] == b'(' {
                    self.pos += 1;
                    let arg = self.parse_expr()?;
                    self.skip_ws();
                    if self.pos >= self.bytes.len() || self.bytes[self.pos] != b')' {
                        return Err("Missing ')' after function argument".into());
                    }
                    self.pos += 1;
                    return match ident.as_str() {
                        "sqrt" => Ok(arg.sqrt()),
                        "sin" => Ok(arg.sin()),
                        "cos" => Ok(arg.cos()),
                        "tan" => Ok(arg.tan()),
                        "ln" => Ok(arg.ln()),
                        "log" | "log10" => Ok(arg.log10()),
                        "abs" => Ok(arg.abs()),
                        "round" => Ok(arg.round()),
                        "floor" => Ok(arg.floor()),
                        "ceil" => Ok(arg.ceil()),
                        "exp" => Ok(arg.exp()),
                        _ => Err(format!("Unknown math function '{}'", ident)),
                    };
                }
                return match ident.as_str() {
                    "pi" => Ok(std::f64::consts::PI),
                    "e" => Ok(std::f64::consts::E),
                    _ => Err(format!("Unknown constant '{}'", ident)),
                };
            }
            let start = self.pos;
            while self.pos < self.bytes.len()
                && (self.bytes[self.pos].is_ascii_digit() || self.bytes[self.pos] == b'.')
            {
                self.pos += 1;
            }
            if self.pos < self.bytes.len()
                && (self.bytes[self.pos] == b'e' || self.bytes[self.pos] == b'E')
            {
                self.pos += 1;
                if self.pos < self.bytes.len()
                    && (self.bytes[self.pos] == b'+' || self.bytes[self.pos] == b'-')
                {
                    self.pos += 1;
                }
                while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                    self.pos += 1;
                }
            }
            if start == self.pos {
                return Err("Invalid numeric token".into());
            }
            let num_str = std::str::from_utf8(&self.bytes[start..self.pos]).unwrap_or("");
            num_str
                .parse::<f64>()
                .map_err(|_| format!("Invalid number '{}'", num_str))
        }
    }

    let mut parser = Parser {
        bytes: input.as_bytes(),
        pos: 0,
    };
    let res = parser.parse_expr()?;
    parser.skip_ws();
    if parser.pos != parser.bytes.len() {
        return Err("Trailing characters in expression".into());
    }
    Ok(res)
}

pub async fn open_url_or_target(target: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        tokio::process::Command::new("open")
            .arg(target)
            .status()
            .await
            .map_err(|e| e.to_string())?;
        return Ok(());
    }
    #[cfg(target_os = "windows")]
    {
        let escaped = target.replace('\'', "''");
        let _ = run_powershell(&format!("Start-Process '{}'", escaped)).await?;
        return Ok(());
    }
}

pub async fn execute_protocol(
    app: &AppHandle,
    state: &Arc<AppState>,
    protocol: &CustomProtocol,
) -> (Vec<ImageResult>, Vec<ActionExecutionTrace>) {
    let mut images = Vec::new();
    let mut traces = Vec::new();

    for step in &protocol.steps {
        match step.kind.as_str() {
            "open_app" => {
                let res = control_application(&step.value, "open").await;
                traces.push(ActionExecutionTrace {
                    tool: "open_app".into(),
                    summary: format!("Launch {}", step.value),
                    status: if res.is_ok() { "ok".into() } else { "error".into() },
                });
            }
            "open_url" => {
                let _ = open_url_or_target(&step.value).await;
                traces.push(ActionExecutionTrace {
                    tool: "open_url".into(),
                    summary: format!("Open {}", step.value),
                    status: "ok".into(),
                });
            }
            "volume" => {
                let _ = system_control("set_volume", &step.value).await;
                traces.push(ActionExecutionTrace {
                    tool: "set_volume".into(),
                    summary: format!("Set audio volume to {}%", step.value),
                    status: "ok".into(),
                });
            }
            "dark_mode" => {
                let act = if step.value == "true" {
                    "dark_mode_on"
                } else {
                    "dark_mode_off"
                };
                let _ = system_control(act, "").await;
                traces.push(ActionExecutionTrace {
                    tool: "dark_mode".into(),
                    summary: format!("Set Dark Mode = {}", step.value),
                    status: "ok".into(),
                });
            }
            "show_desktop" => {
                let _ = manage_window_action("show_desktop").await;
                traces.push(ActionExecutionTrace {
                    tool: "show_desktop".into(),
                    summary: "Cleared workspace windows".into(),
                    status: "ok".into(),
                });
            }
            "listening_ports" => {
                let _ = system_control("listening_ports", "").await;
                traces.push(ActionExecutionTrace {
                    tool: "listening_ports".into(),
                    summary: "Scanned active TCP ports".into(),
                    status: "ok".into(),
                });
            }
            "applescript" => {
                let res = run_applescript(&step.value).await;
                traces.push(ActionExecutionTrace {
                    tool: "automation_script".into(),
                    summary: "Executed OS Automation Script".into(),
                    status: if res.is_ok() { "ok".into() } else { "error".into() },
                });
            }
            "shell" => {
                let res = run_shell_raw(&step.value).await;
                traces.push(ActionExecutionTrace {
                    tool: "shell".into(),
                    summary: format!("Shell: {}", step.value),
                    status: if res.is_ok() { "ok".into() } else { "error".into() },
                });
            }
            "image_search" => {
                if let Ok(found) =
                    image_search::search_images(&state.http_client, &step.value, 6).await
                {
                    traces.push(ActionExecutionTrace {
                        tool: "search_images".into(),
                        summary: format!("Visual Recon '{}' ({} images)", step.value, found.len()),
                        status: "ok".into(),
                    });
                    images.extend(found);
                }
            }
            "screen_guide" => {
                let _ = project_screen_guide_overlay(app, 50.0, 50.0, &step.value);
                traces.push(ActionExecutionTrace {
                    tool: "screen_guide".into(),
                    summary: format!("Projected HUD Guide: {}", step.value),
                    status: "ok".into(),
                });
            }
            _ => {}
        }
    }

    (images, traces)
}

pub async fn run_applescript(script: &str) -> Result<String, String> {
    #[cfg(target_os = "macos")]
    {
        let out = tokio::process::Command::new("osascript")
            .arg("-e")
            .arg(script)
            .output()
            .await
            .map_err(|e| e.to_string())?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
        } else {
            Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
        }
    }
    #[cfg(target_os = "windows")]
    {
        // On Windows, route automation scripts directly to PowerShell!
        run_powershell(script).await
    }
}

pub async fn run_shell_raw(cmd: &str) -> Result<String, String> {
    #[cfg(target_os = "windows")]
    {
        let out = run_powershell(cmd).await?;
        return Ok(out.chars().take(2400).collect());
    }
    #[cfg(not(target_os = "windows"))]
    {
        let out = tokio::process::Command::new("/bin/zsh")
            .args(["-c", cmd])
            .output()
            .await
            .map_err(|e| e.to_string())?;
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        let combined = if stdout.trim().is_empty() {
            stderr.to_string()
        } else {
            stdout.to_string()
        };
        Ok(combined.chars().take(2400).collect())
    }
}

fn clean_spoken_text(text: &str) -> String {
    text.lines()
        .filter(|line| {
            !line.trim_start().starts_with("http") && !line.trim_start().starts_with("```")
        })
        .collect::<Vec<_>>()
        .join(" ")
        .replace('*', "")
        .replace('`', "")
        .replace('#', "")
        .chars()
        .take(380)
        .collect::<String>()
        .trim()
        .to_string()
}

fn looks_swedish(text: &str) -> bool {
    let low = text.to_lowercase();
    if low.chars().any(|c| matches!(c, 'å' | 'ä' | 'ö')) {
        return true;
    }
    [" och ", " är ", " jag ", " det ", " på ", " för ", " med ", " hej ", " här "]
        .iter()
        .any(|w| low.contains(w))
}

/// Synthesizes JARVIS/Assistant voice output into a clean 22.05kHz PCM WAV base64 string
/// so the frontend plays it through WebAudio AnalyserNode to drive live bubble/orb speech reactivity!
pub async fn synthesize_speech_wav_base64(
    state: &Arc<AppState>,
    text: &str,
) -> Result<String, String> {
    let (enabled, voice_name, rate) = if let Ok(s) = state.settings.lock() {
        (s.voice_enabled, s.voice_name.clone(), s.speech_rate)
    } else {
        (true, "Daniel".to_string(), 192)
    };

    if !enabled {
        return Ok(String::new());
    }

    let spoken = clean_spoken_text(text);
    if spoken.is_empty() {
        return Ok(String::new());
    }

    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(1);
    let tmp_wav = std::env::temp_dir().join(format!("jarvis_tts_{}.wav", unique));

    #[cfg(target_os = "macos")]
    {
        let target_voice = if looks_swedish(&spoken) {
            "Alva".to_string()
        } else {
            voice_name.trim().to_string()
        };

        let mut ok = false;
        if !target_voice.is_empty() && target_voice != "System Default" {
            if let Ok(st) = tokio::process::Command::new("say")
                .args([
                    "-v",
                    &target_voice,
                    "-r",
                    &rate.to_string(),
                    "-o",
                ])
                .arg(&tmp_wav)
                .args(["--data-format=LEI16@22050", &spoken])
                .status()
                .await
            {
                ok = st.success();
            }
        }

        if !ok {
            let st = tokio::process::Command::new("say")
                .args(["-r", &rate.to_string(), "-o"])
                .arg(&tmp_wav)
                .args(["--data-format=LEI16@22050", &spoken])
                .status()
                .await
                .map_err(|e| e.to_string())?;
            if !st.success() {
                return Err("macOS say WAV synthesis failed".into());
            }
        }
    }

    #[cfg(target_os = "windows")]
    {
        let _ = rate;
        let dest = tmp_wav.to_string_lossy().replace('\'', "''");
        let escaped_text = spoken.replace('\'', "''");
        let escaped_voice = voice_name.trim().replace('\'', "''");
        let want_sv = looks_swedish(&spoken);
        let culture = if want_sv { "sv-SE" } else { "en-GB" };
        let ps = format!(
            r#"
Add-Type -AssemblyName System.Speech
$synth = New-Object System.Speech.Synthesis.SpeechSynthesizer
$synth.Rate = 1
$voices = $synth.GetInstalledVoices() | ForEach-Object {{ $_.VoiceInfo }}
$match = $voices | Where-Object {{ $_.Culture.Name -eq '{c}' -or $_.Name -like '*{v}*' }} | Select-Object -First 1
if ($match) {{ $synth.SelectVoice($match.Name) }}
$synth.SetOutputToWaveFile('{dest}')
$synth.Speak('{t}')
$synth.SetOutputToNull()
$synth.Dispose()
"#,
            c = culture,
            v = escaped_voice,
            dest = dest,
            t = escaped_text
        );
        run_powershell(&ps).await?;
    }

    let bytes = tokio::fs::read(&tmp_wav)
        .await
        .map_err(|e| e.to_string())?;
    let _ = tokio::fs::remove_file(&tmp_wav).await;
    Ok(BASE64.encode(bytes))
}

/// Speaks JARVIS's response asynchronously via native OS TTS (`say` on macOS, `System.Speech` on Windows)
/// while storing the process PID so double-Esc cancels speech in <5ms.
pub fn speak_text(state: &Arc<AppState>, text: &str) {
    let (enabled, voice_name, rate) = if let Ok(s) = state.settings.lock() {
        (s.voice_enabled, s.voice_name.clone(), s.speech_rate)
    } else {
        (true, "Daniel".to_string(), 192)
    };

    if !enabled {
        return;
    }

    let spoken: String = text
        .lines()
        .filter(|line| {
            !line.trim_start().starts_with("http") && !line.trim_start().starts_with("```")
        })
        .collect::<Vec<_>>()
        .join(" ")
        .replace('*', "")
        .replace('`', "")
        .replace('#', "")
        .chars()
        .take(360)
        .collect();

    if spoken.trim().is_empty() {
        return;
    }

    if let Ok(mut guard) = state.speech_pid.lock() {
        if let Some(old_pid) = guard.take() {
            state::kill_process_by_pid(old_pid);
        }
    }

    let state_clone = Arc::clone(state);

    #[cfg(target_os = "macos")]
    std::thread::spawn(move || {
        let mut cmd = std::process::Command::new("say");
        if !voice_name.trim().is_empty() && voice_name != "System Default" {
            cmd.args(["-v", voice_name.trim()]);
        }
        cmd.args(["-r", &rate.to_string(), &spoken]);

        if let Ok(mut child) = cmd.spawn() {
            if let Ok(mut guard) = state_clone.speech_pid.lock() {
                *guard = Some(child.id());
            }
            let status = child.wait();
            if status.map(|s| !s.success()).unwrap_or(true) && voice_name != "System Default" {
                if let Ok(mut fallback) = std::process::Command::new("say")
                    .args(["-r", &rate.to_string(), &spoken])
                    .spawn()
                {
                    if let Ok(mut guard) = state_clone.speech_pid.lock() {
                        *guard = Some(fallback.id());
                    }
                    let _ = fallback.wait();
                }
            }
            if let Ok(mut guard) = state_clone.speech_pid.lock() {
                *guard = None;
            }
        }
    });

    #[cfg(target_os = "windows")]
    std::thread::spawn(move || {
        let _ = rate;
        let escaped_text = spoken.replace('\'', "''");
        let escaped_voice = voice_name.trim().replace('\'', "''");
        let ps = format!(
            r#"
Add-Type -AssemblyName System.Speech
$synth = New-Object System.Speech.Synthesis.SpeechSynthesizer
$synth.Rate = 1
$voices = $synth.GetInstalledVoices() | ForEach-Object {{ $_.VoiceInfo }}
$match = $voices | Where-Object {{ $_.Name -like '*{v}*' -or $_.Culture.Name -eq 'en-GB' }} | Select-Object -First 1
if ($match) {{ $synth.SelectVoice($match.Name) }}
$synth.Speak('{t}')
"#,
            v = escaped_voice,
            t = escaped_text
        );

        if let Ok(mut child) = std::process::Command::new("powershell")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
        {
            if let Ok(mut guard) = state_clone.speech_pid.lock() {
                *guard = Some(child.id());
            }
            let _ = child.wait();
            if let Ok(mut guard) = state_clone.speech_pid.lock() {
                *guard = None;
            }
        }
    });
}
