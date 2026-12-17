#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ai_brain;
mod commands_engine;
mod image_search;
mod input_hooks;
mod link_embeds;
mod notifications;
mod state;
mod telemetry;

use commands_engine::{AssistantTurnResult, CommandCatalogItem};
use state::{AppState, CustomProtocol, JarvisSettings};
use std::sync::Arc;
use tauri::{
    image::Image,
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, State,
};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use telemetry::{TelemetryMonitor, TelemetrySnapshot};

#[tauri::command]
async fn process_command(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    telemetry: State<'_, Arc<TelemetryMonitor>>,
    prompt: String,
    attach_screen: bool,
) -> Result<AssistantTurnResult, String> {
    ai_brain::process_user_turn(
        &app,
        state.inner(),
        telemetry.inner(),
        prompt,
        attach_screen,
        false,
    )
    .await
}

#[tauri::command]
async fn process_voice_audio(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    telemetry: State<'_, Arc<TelemetryMonitor>>,
    audio_wav_base64: String,
    attach_screen: bool,
) -> Result<AssistantTurnResult, String> {
    ai_brain::process_voice_audio_turn(
        &app,
        state.inner(),
        telemetry.inner(),
        audio_wav_base64,
        attach_screen,
    )
    .await
}

#[tauri::command]
async fn synthesize_speech_wav(
    state: State<'_, Arc<AppState>>,
    text: String,
) -> Result<String, String> {
    commands_engine::synthesize_speech_wav_base64(state.inner(), &text).await
}

#[tauri::command]
fn hide_widget(app: AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.hide();
    }
    Ok(())
}

#[tauri::command]
fn show_widget(app: AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.set_focus();
    }
    let _ = app.emit("jarvis://summon-voice", true);
    Ok(())
}

#[tauri::command]
fn get_telemetry(telemetry: State<'_, Arc<TelemetryMonitor>>) -> TelemetrySnapshot {
    telemetry.snapshot()
}

#[tauri::command]
fn get_command_catalog(state: State<'_, Arc<AppState>>) -> Vec<CommandCatalogItem> {
    let protos = state
        .protocols
        .lock()
        .map(|p| p.clone())
        .unwrap_or_default();
    commands_engine::build_command_catalog(&protos)
}

#[tauri::command]
fn get_settings(state: State<'_, Arc<AppState>>) -> JarvisSettings {
    state
        .settings
        .lock()
        .map(|s| s.clone())
        .unwrap_or_default()
}

#[tauri::command]
fn update_settings(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    settings: JarvisSettings,
) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.set_always_on_top(settings.always_on_top);
    }
    state.save_settings(settings)?;
    input_hooks::sync_wake_word_listener(&app, state.inner());
    Ok(())
}

#[tauri::command]
fn get_protocols(state: State<'_, Arc<AppState>>) -> Vec<CustomProtocol> {
    state
        .protocols
        .lock()
        .map(|p| p.clone())
        .unwrap_or_default()
}

#[tauri::command]
fn save_custom_protocol(
    state: State<'_, Arc<AppState>>,
    protocol: CustomProtocol,
) -> Result<Vec<CustomProtocol>, String> {
    let mut list = state
        .protocols
        .lock()
        .map(|p| p.clone())
        .unwrap_or_default();
    if let Some(existing) = list.iter_mut().find(|p| p.id == protocol.id) {
        *existing = protocol;
    } else {
        list.push(protocol);
    }
    state.save_protocols(list.clone())?;
    Ok(list)
}

#[tauri::command]
fn delete_custom_protocol(
    state: State<'_, Arc<AppState>>,
    id: String,
) -> Result<Vec<CustomProtocol>, String> {
    let mut list = state
        .protocols
        .lock()
        .map(|p| p.clone())
        .unwrap_or_default();
    list.retain(|p| p.id != id);
    state.save_protocols(list.clone())?;
    Ok(list)
}

#[tauri::command]
fn stop_active_task(state: State<'_, Arc<AppState>>) -> Result<u64, String> {
    Ok(state.trigger_abort())
}

#[tauri::command]
async fn capture_screen_now() -> Result<String, String> {
    commands_engine::capture_screen_data_url().await
}

#[tauri::command]
fn trigger_screen_guide(
    app: AppHandle,
    x_pct: f64,
    y_pct: f64,
    label: String,
) -> Result<String, String> {
    commands_engine::project_screen_guide_overlay(&app, x_pct, y_pct, &label)
}

#[tauri::command]
async fn save_recon_image(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    image_url: String,
    title: String,
) -> Result<String, String> {
    let saved_path =
        image_search::download_image_to_downloads(&state.http_client, &image_url, &title).await?;
    notifications::send_native_notification(
        &app,
        "J.A.R.V.I.S. • Visual Saved",
        &title,
        &format!("Saved to {}", saved_path),
        "download",
        None,
        1,
    );
    Ok(saved_path)
}

#[tauri::command]
async fn open_external(target: String) -> Result<(), String> {
    commands_engine::open_url_or_target(&target).await
}

#[tauri::command]
async fn reveal_in_finder(path: String) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let _ = tokio::process::Command::new("open")
            .args(["-R", &path])
            .status()
            .await
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let win_path = path.replace('/', "\\");
        let _ = std::process::Command::new("explorer.exe")
            .arg(format!("/select,{}", win_path))
            .creation_flags(0x0800_0000)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
async fn quicklook_path(path: String) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        tokio::spawn(async move {
            let _ = tokio::process::Command::new("qlmanage")
                .args(["-p", &path])
                .output()
                .await;
        });
    }
    #[cfg(target_os = "windows")]
    {
        let _ = commands_engine::open_url_or_target(&path).await;
    }
    Ok(())
}

#[tauri::command]
async fn quick_window_tile(action: String) -> Result<String, String> {
    commands_engine::manage_window_action(&action).await
}

#[tauri::command]
async fn quick_media_action(action: String) -> Result<String, String> {
    commands_engine::media_control(&action).await
}

#[tauri::command]
fn set_bubble_bounds(
    app: AppHandle,
    width: f64,
    height: f64,
    recenter: bool,
) -> Result<(), String> {
    apply_bubble_bounds(&app, width, height, recenter)
}

fn apply_bubble_bounds(
    app: &AppHandle,
    width: f64,
    height: f64,
    recenter: bool,
) -> Result<(), String> {
    let win = app
        .get_webview_window("main")
        .ok_or_else(|| "Main HUD window not found".to_string())?;

    let monitor = win
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| app.primary_monitor().ok().flatten());

    let (sw, sh, ox, oy, scale) = if let Some(m) = monitor {
        let sc = m.scale_factor();
        let sz = m.size();
        let pos = m.position();
        (
            sz.width as f64 / sc,
            sz.height as f64 / sc,
            pos.x as f64 / sc,
            pos.y as f64 / sc,
            sc,
        )
    } else {
        (1440.0, 900.0, 0.0, 0.0, 1.0)
    };

    let w = width.clamp(210.0, (sw - 32.0).max(210.0));
    let h = height.clamp(110.0, (sh - 64.0).max(110.0));

    let cur_pos = win.outer_position().ok().map(|p| (p.x as f64 / scale, p.y as f64 / scale));
    let cur_size = win.outer_size().ok().map(|s| (s.width as f64 / scale, s.height as f64 / scale));

    let _ = win.set_size(LogicalSize::new(w, h));

    let top_margin = if cfg!(target_os = "macos") { 24.0 } else { 0.0 };
    let (target_x, target_y) = if recenter || cur_pos.is_none() || cur_size.is_none() {
        (ox + (sw - w) / 2.0, oy + top_margin)
    } else {
        let (cx, cy) = cur_pos.unwrap();
        let (cw, _) = cur_size.unwrap();
        let center_x = cx + cw / 2.0;
        let nx = (center_x - w / 2.0).clamp(ox + 12.0, (ox + sw - w - 12.0).max(ox + 12.0));
        let ny = cy.clamp(oy + top_margin, (oy + sh - h - 16.0).max(oy + top_margin));
        (nx, ny)
    };

    let _ = win.set_position(LogicalPosition::new(target_x, target_y));
    Ok(())
}

#[tauri::command]
fn set_widget_mode(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    mode: String,
) -> Result<String, String> {
    apply_window_widget_mode(&app, &mode)?;
    if let Ok(mut s) = state.settings.lock() {
        s.widget_mode = mode.clone();
    }
    let _ = app.emit("jarvis://widget-mode", mode.clone());
    Ok(mode)
}

fn apply_window_widget_mode(app: &AppHandle, mode: &str) -> Result<(), String> {
    let win = app
        .get_webview_window("main")
        .ok_or_else(|| "Main HUD window not found".to_string())?;

    match mode {
        "orb" | "idle" => {
            apply_bubble_bounds(app, 230.0, 134.0, true)?;
        }
        "expanded" | "deck" => {
            apply_bubble_bounds(app, 460.0, 620.0, true)?;
        }
        _ => {
            // "bubble" / "pill" / "corner" -> Skydive top-center bubble
            apply_bubble_bounds(app, 440.0, 320.0, true)?;
        }
    }
    let _ = win.show();
    let _ = win.set_focus();
    Ok(())
}

fn toggle_summon_hud(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let is_vis = win.is_visible().unwrap_or(false);
        if !is_vis {
            let _ = win.show();
            let _ = win.set_focus();
            let _ = app.emit("jarvis://summon-voice", true);
        } else {
            let _ = win.set_focus();
            let _ = app.emit("jarvis://retract-or-listen", true);
        }
    }
}

fn setup_tray(app: &AppHandle, state: Arc<AppState>) -> Result<(), Box<dyn std::error::Error>> {
    let ask_item = MenuItem::with_id(app, "ask_jarvis", "Summon & Listen (Ctrl+Space)", true, None::<&str>)?;
    let settings_item = MenuItem::with_id(app, "open_settings", "Settings & Name / Gemini Key (Cmd+,)", true, None::<&str>)?;
    let cmds_item = MenuItem::with_id(app, "open_commands", "Voice Commands Reference", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let stop_item = MenuItem::with_id(app, "stop_task", "Stop (Esc x 2)", true, None::<&str>)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let quit_item = MenuItem::with_id(app, "quit", "Quit J.A.R.V.I.S.", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[
            &ask_item,
            &settings_item,
            &cmds_item,
            &sep1,
            &stop_item,
            &sep2,
            &quit_item,
        ],
    )?;

    let tray_icon = Image::from_bytes(include_bytes!("../icons/tray.png"))?;

    TrayIconBuilder::new()
        .icon(tray_icon)
        .tooltip("J.A.R.V.I.S. — Hej <Name> or Hold Right Shift")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app_handle, event| match event.id.as_ref() {
            "ask_jarvis" => {
                if let Some(win) = app_handle.get_webview_window("main") {
                    let _ = win.show();
                    let _ = win.set_focus();
                }
                let _ = app_handle.emit("jarvis://summon-voice", true);
            }
            "open_settings" => {
                if let Some(win) = app_handle.get_webview_window("main") {
                    let _ = win.show();
                    let _ = win.set_focus();
                }
                let _ = app_handle.emit("jarvis://open-settings", true);
            }
            "open_commands" => {
                if let Some(win) = app_handle.get_webview_window("main") {
                    let _ = win.show();
                    let _ = win.set_focus();
                }
                let _ = app_handle.emit("jarvis://open-commands", true);
            }
            "stop_task" => {
                state.trigger_abort();
                let _ = app_handle.emit("jarvis://task-stopped", true);
            }
            "quit" => {
                state.trigger_abort();
                state.stop_wake_process();
                app_handle.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                toggle_summon_hud(tray.app_handle());
            }
        })
        .build(app)?;

    Ok(())
}

fn main() {
    let app_state = Arc::new(AppState::new());
    let telemetry = Arc::new(TelemetryMonitor::new());
    let tray_state = Arc::clone(&app_state);
    let hooks_state = Arc::clone(&app_state);

    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        toggle_summon_hud(app);
                    }
                })
                .build(),
        )
        .manage(app_state)
        .manage(telemetry)
        .setup(move |app| {
            let handle = app.handle();
            let _ = setup_tray(handle, tray_state);

            // Position top-center flush for slide-in entry
            let _ = apply_bubble_bounds(handle, 430.0, 220.0, true);

            // Start global Hold-to-Talk (Right Shift) & native on-device wake word ("hej <name>")
            input_hooks::spawn_ptt_monitor(handle.clone(), Arc::clone(&hooks_state));
            input_hooks::sync_wake_word_listener(handle, &hooks_state);

            // Register OpenAI Skydive shortcut (Control+Space) + Option+Space fallback
            let ctrl_space = Shortcut::new(Some(Modifiers::CONTROL), Code::Space);
            let alt_space = Shortcut::new(Some(Modifiers::ALT), Code::Space);
            let _ = app.global_shortcut().register(ctrl_space);
            let _ = app.global_shortcut().register(alt_space);

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            process_command,
            process_voice_audio,
            synthesize_speech_wav,
            hide_widget,
            show_widget,
            get_telemetry,
            get_command_catalog,
            get_settings,
            update_settings,
            get_protocols,
            save_custom_protocol,
            delete_custom_protocol,
            stop_active_task,
            capture_screen_now,
            trigger_screen_guide,
            save_recon_image,
            open_external,
            reveal_in_finder,
            quicklook_path,
            quick_window_tile,
            quick_media_action,
            set_widget_mode,
            set_bubble_bounds,
        ])
        .run(tauri::generate_context!())
        .expect("error while running J.A.R.V.I.S. Tauri HUD");
}
