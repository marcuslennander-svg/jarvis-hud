use serde::Serialize;
use tauri::{AppHandle, Emitter};
use tauri_plugin_notification::NotificationExt;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Serialize)]
pub struct NotificationPayload {
    pub title: String,
    pub subtitle: String,
    pub body: String,
    pub kind: String,
    pub query: Option<String>,
    pub image_count: usize,
}

#[cfg(target_os = "macos")]
fn escape_applescript(input: &str) -> String {
    input
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', " ")
        .replace('\r', " ")
}

#[cfg(target_os = "windows")]
fn escape_ps_single(input: &str) -> String {
    input
        .replace('\'', "''")
        .replace('\n', " ")
        .replace('\r', " ")
}

/// Dispatches a native OS Notification (Windows 10/11 Toast + macOS Notification Center) + in-HUD widget alert.
pub fn send_native_notification(
    app: &AppHandle,
    title: &str,
    subtitle: &str,
    body: &str,
    kind: &str,
    query: Option<String>,
    image_count: usize,
) {
    // 1. Tauri Cross-Platform Notification Plugin (Windows WinRT Toast & macOS UNUserNotificationCenter)
    let combined_body = if subtitle.is_empty() {
        body.to_string()
    } else {
        format!("{} — {}", subtitle, body)
    };
    let plugin_result = app
        .notification()
        .builder()
        .title(title)
        .body(&combined_body)
        .show();

    // 2a. macOS Native Notification Center bridge (reliable even for unsigned local dev builds)
    #[cfg(target_os = "macos")]
    {
        let _ = plugin_result;
        let script = format!(
            "display notification \"{}\" with title \"{}\" subtitle \"{}\" sound name \"Glass\"",
            escape_applescript(body),
            escape_applescript(title),
            escape_applescript(subtitle)
        );
        std::thread::spawn(move || {
            let _ = std::process::Command::new("osascript")
                .arg("-e")
                .arg(script)
                .output();
        });
    }

    // 2b. Windows 10/11 Native WinRT Toast / NotifyIcon fallback if portable .exe isn't registered in Start Menu yet
    #[cfg(target_os = "windows")]
    if plugin_result.is_err() {
        let t = escape_ps_single(title);
        let b = escape_ps_single(&combined_body);
        let ps_script = format!(
            "Add-Type -AssemblyName System.Windows.Forms; Add-Type -AssemblyName System.Drawing; $n = New-Object System.Windows.Forms.NotifyIcon; $n.Icon = [System.Drawing.SystemIcons]::Information; $n.Visible = $true; $n.ShowBalloonTip(5000, '{}', '{}', [System.Windows.Forms.ToolTipIcon]::Info); Start-Sleep -Seconds 6; $n.Dispose()",
            t, b
        );
        std::thread::spawn(move || {
            let _ = std::process::Command::new("powershell")
                .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps_script])
                .creation_flags(CREATE_NO_WINDOW)
                .output();
        });
    }

    // 3. Emit real-time HUD widget notification event
    let payload = NotificationPayload {
        title: title.to_string(),
        subtitle: subtitle.to_string(),
        body: body.to_string(),
        kind: kind.to_string(),
        query,
        image_count,
    };
    let _ = app.emit("jarvis://notification", payload);
}

/// Dedicated notification dispatcher triggered whenever JARVIS replies with an image
/// after being asked to search for an image.
pub fn notify_image_reply(
    app: &AppHandle,
    query: &str,
    image_count: usize,
    top_image_title: &str,
) {
    let clean_title = if top_image_title.trim().is_empty() {
        query
    } else {
        top_image_title
    };
    let subtitle = format!("Visual Recon: \"{}\"", query);
    let body = format!(
        "Sir, I replied with {} image match{} (top: \"{}\") in your HUD Widget.",
        image_count,
        if image_count == 1 { "" } else { "es" },
        clean_title
    );

    send_native_notification(
        app,
        "J.A.R.V.I.S. • Image Reply Ready",
        &subtitle,
        &body,
        "image_reply",
        Some(query.to_string()),
        image_count,
    );
}
