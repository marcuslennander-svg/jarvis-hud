#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ai_brain;
mod commands_engine;
mod image_search;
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
    )
    .await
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
    state.save_settings(settings)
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

    let monitor = win
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| app.primary_monitor().ok().flatten());

    let (sw, sh, ox, oy) = if let Some(m) = monitor {
        let scale = m.scale_factor();
        let sz = m.size();
        let pos = m.position();
        (
            sz.width as f64 / scale,
            sz.height as f64 / scale,
            pos.x as f64 / scale,
            pos.y as f64 / scale,
        )
    } else {
        (1440.0, 900.0, 0.0, 0.0)
    };

    match mode {
        "pill" => {
            // OpenAI Skydive signature top-center floating overlay pill!
            let w = 700.0_f64.min(sw - 40.0);
            let h = 88.0;
            let x = ox + (sw - w) / 2.0;
            let y = oy + 38.0;
            let _ = win.set_size(LogicalSize::new(w, h));
            let _ = win.set_position(LogicalPosition::new(x, y));
        }
        "corner" => {
            // Minimal Tony Stark Desktop Corner Arc-Reactor Widget!
            let w = 326.0;
            let h = 196.0;
            let x = ox + sw - w - 24.0;
            let y = oy + 42.0;
            let _ = win.set_size(LogicalSize::new(w, h));
            let _ = win.set_position(LogicalPosition::new(x, y));
        }
        _ => {
            // Full Tactical Command Deck + Modular HUD Widgets
            let w = 1040.0_f64.min(sw - 48.0);
            let h = 700.0_f64.min(sh - 72.0);
            let x = ox + (sw - w) / 2.0;
            let y = oy + (sh - h) / 2.0;
            let _ = win.set_size(LogicalSize::new(w, h));
            let _ = win.set_position(LogicalPosition::new(x, y));
        }
    }
    let _ = win.show();
    let _ = win.set_focus();
    Ok(())
}

fn toggle_summon_hud(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let is_vis = win.is_visible().unwrap_or(true);
        let is_foc = win.is_focused().unwrap_or(false);
        if is_vis && is_foc {
            let _ = win.hide();
        } else {
            let _ = win.show();
            let _ = win.set_focus();
            let _ = app.emit("jarvis://focus-input", true);
        }
    }
}

fn setup_tray(app: &AppHandle, state: Arc<AppState>) -> Result<(), Box<dyn std::error::Error>> {
    let deck_item = MenuItem::with_id(app, "mode_deck", "Summon Tactical HUD Deck", true, None::<&str>)?;
    let pill_item = MenuItem::with_id(app, "mode_pill", "Skydive Top-Center Pill Widget", true, None::<&str>)?;
    let corner_item = MenuItem::with_id(app, "mode_corner", "Desktop Corner Arc Widget", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let stop_item = MenuItem::with_id(app, "stop_task", "Emergency Stop Task (Esc × 2)", true, None::<&str>)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let quit_item = MenuItem::with_id(app, "quit", "Power Down J.A.R.V.I.S.", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[
            &deck_item,
            &pill_item,
            &corner_item,
            &sep1,
            &stop_item,
            &sep2,
            &quit_item,
        ],
    )?;

    let tray_icon = Image::from_bytes(include_bytes!("../icons/tray.png"))?;

    TrayIconBuilder::new()
        .icon(tray_icon)
        .tooltip("J.A.R.V.I.S. Mark VII — Ctrl+Space / Opt+Space")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app_handle, event| match event.id.as_ref() {
            "mode_deck" => {
                let _ = apply_window_widget_mode(app_handle, "deck");
                let _ = app_handle.emit("jarvis://widget-mode", "deck");
            }
            "mode_pill" => {
                let _ = apply_window_widget_mode(app_handle, "pill");
                let _ = app_handle.emit("jarvis://widget-mode", "pill");
            }
            "mode_corner" => {
                let _ = apply_window_widget_mode(app_handle, "corner");
                let _ = app_handle.emit("jarvis://widget-mode", "corner");
            }
            "stop_task" => {
                state.trigger_abort();
                let _ = app_handle.emit("jarvis://task-stopped", true);
            }
            "quit" => {
                state.trigger_abort();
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

            // Register OpenAI Skydive shortcut (Control+Space) + Option+Space fallback
            let ctrl_space = Shortcut::new(Some(Modifiers::CONTROL), Code::Space);
            let alt_space = Shortcut::new(Some(Modifiers::ALT), Code::Space);
            let _ = app.global_shortcut().register(ctrl_space);
            let _ = app.global_shortcut().register(alt_space);

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            process_command,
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
        ])
        .run(tauri::generate_context!())
        .expect("error while running J.A.R.V.I.S. Tauri HUD");
}
