use crate::commands_engine::{
    self, ActionExecutionTrace, AssistantTurnResult,
};
use crate::image_search::{self, ImageResult};
use crate::link_embeds::{self, LinkEmbed};
use crate::notifications;
use crate::state::{AppState, ChatHistoryEntry, JarvisSettings};
use crate::telemetry::TelemetryMonitor;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::AppHandle;

#[derive(Debug, Deserialize)]
struct LlmEnvelope {
    #[serde(default)]
    transcript: String,
    #[serde(default)]
    actions: Vec<LlmToolCall>,
    #[serde(default)]
    links: Vec<String>,
    #[serde(default)]
    final_reply: String,
}

#[derive(Debug, Deserialize)]
struct LlmToolCall {
    tool: String,
    #[serde(default)]
    args: Value,
}

/// Main entry point for every voice or text command.
pub async fn process_user_turn(
    app: &AppHandle,
    state: &Arc<AppState>,
    telemetry: &Arc<TelemetryMonitor>,
    prompt: String,
    attach_screen: bool,
    speak_in_backend: bool,
) -> Result<AssistantTurnResult, String> {
    let started = Instant::now();
    let start_gen = state.current_generation();
    let trimmed = prompt.trim().to_string();
    if trimmed.is_empty() {
        return Err("Awaiting your command, sir.".into());
    }

    let settings = state
        .settings
        .lock()
        .map(|s| s.clone())
        .unwrap_or_default();

    let normalized_lower = normalize_command(&trimmed, &settings.assistant_name);
    let cleaned_prompt = strip_wake_phrase(&trimmed, &settings.assistant_name);
    let effective_prompt = if cleaned_prompt.is_empty() {
        trimmed.clone()
    } else {
        cleaned_prompt
    };

    let detected_img_query = image_search::detect_image_search_intent(&effective_prompt);
    let wants_screen = attach_screen
        || normalized_lower.contains("my screen")
        || normalized_lower.contains("capture screen")
        || normalized_lower.contains("on my display")
        || normalized_lower.contains("what am i looking at");

    let mut screen_data_url: Option<String> = None;
    if wants_screen {
        if let Ok(url) = commands_engine::capture_screen_data_url().await {
            screen_data_url = Some(url);
        }
    }

    // 1. Check Custom & Preloaded Stark Protocols first for instant 0ms trigger match
    let matched_protocol = state.protocols.lock().ok().and_then(|list| {
        let low = effective_prompt.to_lowercase();
        list.iter()
            .find(|p| {
                let trig = p.trigger_phrase.to_lowercase();
                !trig.is_empty() && (low == trig || low.contains(&trig))
            })
            .cloned()
    });

    let active_llm = resolve_active_llm(&settings);
    let mut llm_links: Vec<String> = Vec::new();

    let mut turn_result = if let Some(proto) = matched_protocol {
        let (imgs, traces) = commands_engine::execute_protocol(app, state, &proto).await;
        let has_img_step = proto.steps.iter().any(|s| s.kind == "image_search");
        AssistantTurnResult {
            reply: proto.jarvis_reply.clone(),
            transcript: Some(trimmed.clone()),
            mode_used: format!("Protocol • {}", proto.name),
            asked_for_image: detected_img_query.is_some() || has_img_step,
            notification_sent: false,
            images: imgs,
            embeds: Vec::new(),
            elapsed_ms: 0,
            screen_capture_data_url: screen_data_url,
            files_found: Vec::new(),
            traces,
        }
    } else if !wants_screen && is_fast_local_command(&effective_prompt, &normalized_lower) {
        // 2. Deterministic OS & utility actions execute locally in <50ms even when Gemini is configured
        run_local_tactical_router(
            app,
            state,
            telemetry,
            &effective_prompt,
            None,
            screen_data_url,
        )
        .await
    } else if let Some(ref img_query) = detected_img_query {
        // 3. Explicit Image Search: run live multi-source image search + fast LLM caption concurrently!
        if let Some((ref provider, ref api_key, ref model)) = active_llm {
            let search_fut = image_search::search_images(&state.http_client, img_query, 6);
            let caption_sys = format!(
                "You are {}. Respond in 1-2 crisp, helpful sentences about what the user is searching an image for, matching the user's language (Swedish or English). Plain text only, no JSON.",
                settings.assistant_name
            );
            let caption_user = format!("User asked to search for images of: {}", img_query);
            let caption_fut = tokio::time::timeout(
                Duration::from_millis(3500),
                call_llm_provider_text(
                    &state.http_client,
                    provider,
                    api_key,
                    model,
                    &settings.ollama_url,
                    &caption_sys,
                    &caption_user,
                ),
            );
            let (search_res, caption_res) = tokio::join!(search_fut, caption_fut);
            let images = search_res.unwrap_or_default();
            let count = images.len();
            let caption = caption_res
                .ok()
                .and_then(|r| r.ok())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| {
                    if count > 0 {
                        format!("Here are {} visual results for \"{}\", sir.", count, img_query)
                    } else {
                        format!("No unobstructed imagery matched \"{}\", sir.", img_query)
                    }
                });
            let traces = vec![ActionExecutionTrace {
                tool: "search_images".into(),
                summary: format!("Visual Recon '{}' ({} images)", img_query, count),
                status: if count > 0 { "ok".into() } else { "warn".into() },
            }];
            AssistantTurnResult {
                reply: caption,
                transcript: Some(trimmed.clone()),
                mode_used: format!("Visual Recon • {} ({})", provider.to_uppercase(), model),
                asked_for_image: true,
                notification_sent: false,
                images,
                embeds: Vec::new(),
                elapsed_ms: 0,
                screen_capture_data_url: screen_data_url,
                files_found: Vec::new(),
                traces,
            }
        } else {
            run_local_tactical_router(
                app,
                state,
                telemetry,
                &effective_prompt,
                detected_img_query.clone(),
                screen_data_url,
            )
            .await
        }
    } else if let Some((provider, api_key, model)) = active_llm {
        // 4. Full LLM Agent Brain (Gemini 2.5 Flash default) with Tool-Calling + Screen Vision + History
        let recent_history: Vec<ChatHistoryEntry> = state
            .history
            .lock()
            .map(|h| h.iter().rev().take(6).cloned().collect::<Vec<_>>().into_iter().rev().collect())
            .unwrap_or_default();

        match run_llm_agent_turn(
            app,
            state,
            telemetry,
            &provider,
            &api_key,
            &model,
            &settings,
            &effective_prompt,
            &recent_history,
            screen_data_url.clone(),
        )
        .await
        {
            Ok((mut res, extra_links)) => {
                llm_links = extra_links;
                if detected_img_query.is_some() {
                    res.asked_for_image = true;
                }
                if res.asked_for_image && res.images.is_empty() {
                    if let Some(ref q) = detected_img_query {
                        if let Ok(found) =
                            image_search::search_images(&state.http_client, q, 6).await
                        {
                            res.traces.push(ActionExecutionTrace {
                                tool: "search_images".into(),
                                summary: format!("Visual Recon '{}' ({} results)", q, found.len()),
                                status: "ok".into(),
                            });
                            res.images = found;
                        }
                    }
                }
                res
            }
            Err(_llm_err) => {
                run_local_tactical_router(
                    app,
                    state,
                    telemetry,
                    &effective_prompt,
                    detected_img_query.clone(),
                    screen_data_url,
                )
                .await
            }
        }
    } else {
        // 5. Built-in Zero-Key Stark Tactical Router
        run_local_tactical_router(
            app,
            state,
            telemetry,
            &effective_prompt,
            detected_img_query.clone(),
            screen_data_url,
        )
        .await
    };

    if state.current_generation() != start_gen {
        return Ok(AssistantTurnResult {
            reply: "Task aborted on your mark, sir.".into(),
            transcript: Some(trimmed),
            mode_used: "Aborted".into(),
            asked_for_image: false,
            notification_sent: false,
            images: Vec::new(),
            embeds: Vec::new(),
            elapsed_ms: started.elapsed().as_millis() as u64,
            screen_capture_data_url: None,
            files_found: Vec::new(),
            traces: vec![ActionExecutionTrace {
                tool: "abort".into(),
                summary: "Emergency Stop (Esc x 2)".into(),
                status: "aborted".into(),
            }],
        });
    }

    if turn_result.transcript.is_none() {
        turn_result.transcript = Some(trimmed.clone());
    }

    finalize_turn_result(
        app,
        state,
        &settings,
        &trimmed,
        detected_img_query,
        llm_links,
        started,
        speak_in_backend,
        turn_result,
    )
    .await
}

/// Direct multimodal audio turn: sends captured 16kHz PCM WAV straight to Gemini 2.5 Flash
/// so voice works reliably on macOS WKWebView & Windows even when browser SpeechRecognition is unavailable!
pub async fn process_voice_audio_turn(
    app: &AppHandle,
    state: &Arc<AppState>,
    telemetry: &Arc<TelemetryMonitor>,
    audio_wav_base64: String,
    attach_screen: bool,
) -> Result<AssistantTurnResult, String> {
    let started = Instant::now();
    let start_gen = state.current_generation();
    let settings = state
        .settings
        .lock()
        .map(|s| s.clone())
        .unwrap_or_default();

    let mut screen_data_url = if attach_screen {
        commands_engine::capture_screen_data_url().await.ok()
    } else {
        None
    };

    let active_llm = resolve_active_llm(&settings);
    let Some((provider, api_key, model)) = active_llm else {
        return Ok(AssistantTurnResult {
            reply: format!(
                "I heard your voice, sir, but no Gemini API key is configured yet. Press Cmd+Comma (or open Settings from the menu bar) to paste your Gemini key so {} can understand raw speech and answer immediately.",
                settings.assistant_name
            ),
            transcript: Some("(Voice audio captured)".into()),
            mode_used: "Setup Required".into(),
            asked_for_image: false,
            notification_sent: false,
            images: Vec::new(),
            embeds: Vec::new(),
            elapsed_ms: started.elapsed().as_millis() as u64,
            screen_capture_data_url: screen_data_url,
            files_found: Vec::new(),
            traces: Vec::new(),
        });
    };

    if provider != "gemini" {
        return Ok(AssistantTurnResult {
            reply: "Voice audio streaming requires Google Gemini in Settings (Cmd+,) so raw speech can be transcribed directly.".into(),
            transcript: Some("(Voice audio captured)".into()),
            mode_used: provider.to_uppercase(),
            asked_for_image: false,
            notification_sent: false,
            images: Vec::new(),
            embeds: Vec::new(),
            elapsed_ms: started.elapsed().as_millis() as u64,
            screen_capture_data_url: screen_data_url,
            files_found: Vec::new(),
            traces: Vec::new(),
        });
    }

    let recent_history: Vec<ChatHistoryEntry> = state
        .history
        .lock()
        .map(|h| h.iter().rev().take(6).cloned().collect::<Vec<_>>().into_iter().rev().collect())
        .unwrap_or_default();

    let snap = telemetry.snapshot();
    let system_prompt = build_agent_system_prompt(&settings, &snap, true);

    let raw_text = call_gemini_audio(
        &state.http_client,
        &api_key,
        &model,
        &system_prompt,
        &audio_wav_base64,
        &recent_history,
        screen_data_url.as_deref(),
    )
    .await?;

    if state.current_generation() != start_gen {
        return Ok(AssistantTurnResult {
            reply: "Task aborted on your mark, sir.".into(),
            transcript: None,
            mode_used: "Aborted".into(),
            asked_for_image: false,
            notification_sent: false,
            images: Vec::new(),
            embeds: Vec::new(),
            elapsed_ms: started.elapsed().as_millis() as u64,
            screen_capture_data_url: None,
            files_found: Vec::new(),
            traces: vec![ActionExecutionTrace {
                tool: "abort".into(),
                summary: "Emergency Stop (Esc x 2)".into(),
                status: "aborted".into(),
            }],
        });
    }

    let cleaned_json = strip_json_fences(&raw_text);
    let mut images = Vec::new();
    let mut files_found = Vec::new();
    let mut traces = Vec::new();
    let mut asked_for_image = false;
    let mut observations = Vec::new();

    if let Ok(env) = serde_json::from_str::<LlmEnvelope>(cleaned_json) {
        let user_transcript = env.transcript.trim().to_string();
        let detected_img_query = if !user_transcript.is_empty() {
            image_search::detect_image_search_intent(&user_transcript)
        } else {
            None
        };

        for call in &env.actions {
            match execute_single_tool(
                app,
                state,
                &call.tool,
                &call.args,
                settings.allow_shell_commands,
                &mut images,
                &mut files_found,
                &mut screen_data_url,
                &mut asked_for_image,
            )
            .await
            {
                Ok(obs) => {
                    traces.push(ActionExecutionTrace {
                        tool: call.tool.clone(),
                        summary: obs.chars().take(120).collect(),
                        status: "ok".into(),
                    });
                    if !obs.is_empty() {
                        observations.push(obs);
                    }
                }
                Err(err) => {
                    traces.push(ActionExecutionTrace {
                        tool: call.tool.clone(),
                        summary: err,
                        status: "error".into(),
                    });
                }
            }
        }

        if detected_img_query.is_some() {
            asked_for_image = true;
        }
        if asked_for_image && images.is_empty() {
            if let Some(ref q) = detected_img_query {
                if let Ok(found) = image_search::search_images(&state.http_client, q, 6).await {
                    traces.push(ActionExecutionTrace {
                        tool: "search_images".into(),
                        summary: format!("Visual Recon '{}' ({} results)", q, found.len()),
                        status: "ok".into(),
                    });
                    images = found;
                }
            }
        }

        let mut reply = env.final_reply.trim().to_string();
        if reply.is_empty() {
            reply = if !observations.is_empty() {
                observations.join("\n\n")
            } else {
                "Executed on your mark, sir.".into()
            };
        } else if !observations.is_empty()
            && observations.iter().any(|o| o.contains(":\n") || o.contains("°C"))
        {
            reply = format!("{}\n\n{}", reply, observations.join("\n"));
        }

        let turn = AssistantTurnResult {
            reply,
            transcript: if user_transcript.is_empty() {
                None
            } else {
                Some(user_transcript.clone())
            },
            mode_used: format!("GEMINI ({})", model),
            asked_for_image,
            notification_sent: false,
            images,
            embeds: Vec::new(),
            elapsed_ms: 0,
            screen_capture_data_url: screen_data_url,
            files_found,
            traces,
        };

        finalize_turn_result(
            app,
            state,
            &settings,
            if user_transcript.is_empty() {
                "(Voice query)"
            } else {
                &user_transcript
            },
            detected_img_query,
            env.links,
            started,
            false,
            turn,
        )
        .await
    } else {
        let turn = AssistantTurnResult {
            reply: raw_text.trim().to_string(),
            transcript: None,
            mode_used: format!("GEMINI ({})", model),
            asked_for_image: false,
            notification_sent: false,
            images,
            embeds: Vec::new(),
            elapsed_ms: 0,
            screen_capture_data_url: screen_data_url,
            files_found,
            traces,
        };
        finalize_turn_result(
            app,
            state,
            &settings,
            "(Voice query)",
            None,
            Vec::new(),
            started,
            false,
            turn,
        )
        .await
    }
}

async fn finalize_turn_result(
    app: &AppHandle,
    state: &Arc<AppState>,
    settings: &JarvisSettings,
    user_label: &str,
    detected_img_query: Option<String>,
    llm_links: Vec<String>,
    started: Instant,
    speak_in_backend: bool,
    mut turn_result: AssistantTurnResult,
) -> Result<AssistantTurnResult, String> {
    if turn_result.images.is_empty() {
        let md_imgs = image_search::extract_markdown_images(&turn_result.reply);
        if !md_imgs.is_empty() {
            turn_result.images = md_imgs;
        }
    }

    if turn_result.embeds.is_empty() {
        let mut urls = llm_links;
        urls.extend(link_embeds::extract_urls(&turn_result.reply));
        urls.extend(link_embeds::extract_urls(user_label));
        if !urls.is_empty() {
            turn_result.embeds = link_embeds::resolve_embeds(&state.http_client, urls).await;
        }
    }

    if turn_result.asked_for_image && !turn_result.images.is_empty() && settings.image_notifications
    {
        let query_label = detected_img_query
            .clone()
            .unwrap_or_else(|| user_label.chars().take(48).collect());
        let top_title = turn_result
            .images
            .first()
            .map(|img| img.title.as_str())
            .unwrap_or(&query_label);
        notifications::notify_image_reply(
            app,
            &settings.assistant_name,
            &query_label,
            turn_result.images.len(),
            top_title,
        );
        turn_result.notification_sent = true;
    }

    if let Ok(mut hist) = state.history.lock() {
        hist.push(ChatHistoryEntry {
            role: "user".into(),
            content: user_label.to_string(),
        });
        hist.push(ChatHistoryEntry {
            role: "assistant".into(),
            content: turn_result.reply.clone(),
        });
        if hist.len() > 24 {
            let drain_count = hist.len() - 24;
            hist.drain(0..drain_count);
        }
    }

    if speak_in_backend {
        commands_engine::speak_text(state, &turn_result.reply);
    }
    turn_result.elapsed_ms = started.elapsed().as_millis() as u64;

    Ok(turn_result)
}

fn strip_wake_phrase(raw: &str, assistant_name: &str) -> String {
    let trimmed = raw.trim();
    let lower = trimmed.to_lowercase();
    let custom = assistant_name.trim().to_lowercase();
    let mut candidates = vec![
        "hey jarvis".to_string(),
        "hej jarvis".to_string(),
        "hallå jarvis".to_string(),
        "ok jarvis".to_string(),
        "jarvis".to_string(),
    ];
    if !custom.is_empty() && custom != "jarvis" {
        candidates.push(format!("hej {}", custom));
        candidates.push(format!("hey {}", custom));
        candidates.push(format!("hallå {}", custom));
        candidates.push(format!("ok {}", custom));
        candidates.push(custom);
    }
    for prefix in candidates {
        if let Some(rest) = lower.strip_prefix(&prefix) {
            let offset = trimmed.len().saturating_sub(rest.len());
            let tail = trimmed.get(offset..).unwrap_or("").trim_start_matches([',', ':', '-', '.', ' ']);
            return tail.to_string();
        }
    }
    trimmed.to_string()
}

fn normalize_command(raw: &str, assistant_name: &str) -> String {
    strip_wake_phrase(raw, assistant_name).to_lowercase()
}

fn is_fast_local_command(raw: &str, lower: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.starts_with("$ ") || trimmed.starts_with("shell: ") {
        return true;
    }
    if lower.starts_with("open ")
        || lower.starts_with("launch ")
        || lower.starts_with("start ")
        || lower.starts_with("quit ")
        || lower.starts_with("close app ")
        || lower.starts_with("tile ")
        || lower.starts_with("maximize")
        || lower.starts_with("center ")
        || lower.starts_with("calculate ")
        || lower.starts_with("compute ")
        || lower.starts_with("point to ")
        || lower.starts_with("highlight ")
        || lower.starts_with("search google for ")
        || lower.starts_with("search youtube for ")
        || lower.starts_with("search github for ")
    {
        return true;
    }
    if lower.contains("screen guide")
        || lower.contains("overlay guide")
        || lower.contains("mission control")
        || lower.contains("task view")
        || lower.contains("show desktop")
        || lower.contains("clear desktop")
        || lower.contains("dark mode")
        || lower.contains("light mode")
        || lower == "mute"
        || lower == "unmute"
        || lower.contains("mute volume")
        || lower.contains("unmute volume")
        || lower.contains("set volume")
        || lower.contains("volume up")
        || lower.contains("volume down")
        || lower.contains("sleep display")
        || lower.contains("play pause")
        || lower == "play music"
        || lower == "pause music"
        || lower == "toggle music"
        || lower.contains("next track")
        || lower.contains("previous track")
        || lower.contains("what song")
        || lower.contains("now playing")
        || lower.contains("set a timer")
        || lower.starts_with("timer ")
        || lower.contains("recent files in downloads")
        || lower.contains("recent downloads")
        || lower.contains("inspect clipboard")
        || lower.contains("generate a uuid")
        || lower.contains("generate a secure password")
        || lower.contains("listening tcp ports")
        || lower == "ports"
    {
        return true;
    }
    // Bare pasted URL -> instant rich link preview / YouTube / Spotify embed card
    if (trimmed.starts_with("https://") || trimmed.starts_with("http://")) && !trimmed.contains(' ') {
        return true;
    }
    false
}

fn resolve_active_llm(settings: &JarvisSettings) -> Option<(String, String, String)> {
    let explicit_key = settings.api_key.trim().to_string();
    match settings.provider.as_str() {
        "gemini" => {
            let key = if !explicit_key.is_empty() {
                explicit_key
            } else {
                std::env::var("GEMINI_API_KEY").ok()?
            };
            let model = if settings.model.trim().is_empty() {
                "gemini-2.5-flash".to_string()
            } else {
                settings.model.trim().to_string()
            };
            Some(("gemini".into(), key, model))
        }
        "openai" => {
            let key = if !explicit_key.is_empty() {
                explicit_key
            } else {
                std::env::var("OPENAI_API_KEY").ok()?
            };
            let model = if settings.model.trim().is_empty() {
                "gpt-4o-mini".to_string()
            } else {
                settings.model.trim().to_string()
            };
            Some(("openai".into(), key, model))
        }
        "anthropic" => {
            let key = if !explicit_key.is_empty() {
                explicit_key
            } else {
                std::env::var("ANTHROPIC_API_KEY").ok()?
            };
            let model = if settings.model.trim().is_empty() {
                "claude-3-5-sonnet-latest".to_string()
            } else {
                settings.model.trim().to_string()
            };
            Some(("anthropic".into(), key, model))
        }
        "ollama" => {
            let model = if settings.model.trim().is_empty() {
                "llama3.2".to_string()
            } else {
                settings.model.trim().to_string()
            };
            Some(("ollama".into(), String::new(), model))
        }
        _ => {
            // "auto" detection
            if !explicit_key.is_empty() {
                if explicit_key.starts_with("AIza") {
                    return Some(("gemini".into(), explicit_key, "gemini-2.5-flash".into()));
                } else if explicit_key.starts_with("sk-ant-") {
                    return Some((
                        "anthropic".into(),
                        explicit_key,
                        "claude-3-5-sonnet-latest".into(),
                    ));
                } else {
                    return Some(("openai".into(), explicit_key, "gpt-4o-mini".into()));
                }
            }
            if let Ok(k) = std::env::var("GEMINI_API_KEY") {
                if !k.trim().is_empty() {
                    return Some(("gemini".into(), k, "gemini-2.5-flash".into()));
                }
            }
            if let Ok(k) = std::env::var("OPENAI_API_KEY") {
                if !k.trim().is_empty() {
                    return Some(("openai".into(), k, "gpt-4o-mini".into()));
                }
            }
            if let Ok(k) = std::env::var("ANTHROPIC_API_KEY") {
                if !k.trim().is_empty() {
                    return Some(("anthropic".into(), k, "claude-3-5-sonnet-latest".into()));
                }
            }
            None
        }
    }
}

fn build_agent_system_prompt(
    settings: &JarvisSettings,
    snap: &crate::telemetry::TelemetrySnapshot,
    include_transcript_field: bool,
) -> String {
    let os_label = if cfg!(target_os = "windows") { "Windows 10/11" } else { "macOS" };
    let transcript_line = if include_transcript_field {
        "  \"transcript\": \"<exact concise transcription of what the user spoke>\",\n"
    } else {
        ""
    };
    format!(
        r#"You are {}, a super-fast, intelligent desktop voice assistant running natively on {} inside a floating Skydive-style top-center bubble widget.
Live System Telemetry: CPU {:.1}%, RAM {:.1}/{:.1} GB, Footprint {:.1} MB, Frontmost App: "{}".

Respond ONLY with a valid JSON object matching this schema (no markdown fences around JSON):
{{
{}  "actions": [
    {{ "tool": "<tool_name>", "args": {{ ... }} }}
  ],
  "links": ["https://..."],
  "final_reply": "<concise, punchy spoken reply in the SAME language the user spoke (Swedish or English) — fit for a compact floating voice bubble>"
}}

Guidelines:
- Whenever useful references, documentation, articles, Spotify tracks, or YouTube videos enrich the answer, include 1-3 real URLs in `"links"` so the bubble renders rich preview & embed cards.
- Available tools in `actions` (0 to 4 actions):
  - "search_images": {{ "query": "search terms" }} -> REQUIRED whenever the user asks to search, find, show, or pull up images/pictures/photos/schematics!
  - "capture_screen": {{}} -> Captures live desktop display.
  - "screen_guide": {{ "x_pct": 50, "y_pct": 50, "label": "Target Label" }} -> Projects a holographic HUD targeting reticle onto the user's screen (0-100% coordinates).
  - "control_app": {{ "app": "Safari", "action": "open" | "quit" | "hide" }}
  - "manage_window": {{ "action": "left" | "right" | "maximize" | "center" | "mission_control" | "show_desktop" }}
  - "system_control": {{ "action": "set_volume" | "volume_up" | "volume_down" | "mute" | "unmute" | "dark_mode_toggle" | "dark_mode_on" | "dark_mode_off" | "sleep_display" | "screensaver" | "network_info" | "top_processes" | "listening_ports" | "battery_report" | "disk_report", "value": "50" }}
  - "media_control": {{ "action": "play_pause" | "next" | "previous" | "now_playing" }}
  - "search_files": {{ "query": "invoice", "recent_downloads": false }}
  - "clipboard": {{ "action": "read" | "uuid" | "password" }}
  - "set_timer": {{ "seconds": 60, "label": "Focus" }}
  - "weather": {{ "location": "" }}
  - "wikipedia": {{ "topic": "Quantum mechanics" }}
  - "calculate": {{ "expression": "sqrt(144) * 3" }}
  - "run_applescript": {{ "script": "tell application \"Finder\" to ..." }}
  - "run_shell": {{ "command": "uname -a" }}
"#,
        settings.assistant_name,
        os_label,
        snap.cpu_usage_pct,
        snap.ram_used_gb,
        snap.ram_total_gb,
        snap.jarvis_ram_mb,
        snap.frontmost_app,
        transcript_line
    )
}

async fn call_gemini_audio(
    client: &reqwest::Client,
    api_key: &str,
    model: &str,
    system_prompt: &str,
    audio_wav_base64: &str,
    history: &[ChatHistoryEntry],
    screen_data_url: Option<&str>,
) -> Result<String, String> {
    let url = format!(
        "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent?key={}",
        model, api_key
    );
    let mut contents: Vec<Value> = history
        .iter()
        .map(|h| {
            let role = if h.role == "assistant" { "model" } else { "user" };
            json!({ "role": role, "parts": [{ "text": h.content }] })
        })
        .collect();

    let mut parts = vec![
        json!({ "text": "Transcribe the attached voice command into `transcript`, execute any helpful desktop/search tools, and reply concisely in the same language." }),
        json!({
            "inline_data": {
                "mime_type": "audio/wav",
                "data": audio_wav_base64
            }
        }),
    ];
    if let Some(data_url) = screen_data_url {
        if let Some(b64) = data_url.strip_prefix("data:image/jpeg;base64,") {
            parts.push(json!({
                "inline_data": {
                    "mime_type": "image/jpeg",
                    "data": b64
                }
            }));
        }
    }
    contents.push(json!({ "role": "user", "parts": parts }));

    let mut gen_cfg = json!({ "temperature": 0.3, "responseMimeType": "application/json" });
    let use_thinking_zero = model.starts_with("gemini-2.5-flash");
    if use_thinking_zero {
        gen_cfg["thinkingConfig"] = json!({ "thinkingBudget": 0 });
    }

    let body = json!({
        "system_instruction": { "parts": [{ "text": system_prompt }] },
        "contents": contents,
        "generationConfig": gen_cfg
    });
    let mut resp = client.post(&url).json(&body).send().await.map_err(|e| e.to_string())?;
    if resp.status().as_u16() == 400 && use_thinking_zero {
        let fallback_body = json!({
            "system_instruction": { "parts": [{ "text": system_prompt }] },
            "contents": contents,
            "generationConfig": { "temperature": 0.3, "responseMimeType": "application/json" }
        });
        resp = client
            .post(&url)
            .json(&fallback_body)
            .send()
            .await
            .map_err(|e| e.to_string())?;
    }
    if !resp.status().is_success() {
        return Err(format!("Gemini audio HTTP {}", resp.status()));
    }
    let val: Value = resp.json().await.map_err(|e| e.to_string())?;
    val.get("candidates")
        .and_then(|c| c.get(0))
        .and_then(|c| c.get("content"))
        .and_then(|c| c.get("parts"))
        .and_then(|p| p.get(0))
        .and_then(|p| p.get("text"))
        .and_then(|t| t.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| "Empty Gemini audio response".into())
}

async fn run_llm_agent_turn(
    app: &AppHandle,
    state: &Arc<AppState>,
    telemetry: &Arc<TelemetryMonitor>,
    provider: &str,
    api_key: &str,
    model: &str,
    settings: &JarvisSettings,
    user_prompt: &str,
    history: &[ChatHistoryEntry],
    mut screen_data_url: Option<String>,
) -> Result<(AssistantTurnResult, Vec<String>), String> {
    let snap = telemetry.snapshot();
    let system_prompt = build_agent_system_prompt(settings, &snap, false);

    let raw_text = call_llm_provider(
        &state.http_client,
        provider,
        api_key,
        model,
        &settings.ollama_url,
        &system_prompt,
        user_prompt,
        history,
        screen_data_url.as_deref(),
        true,
    )
    .await?;

    let cleaned_json = strip_json_fences(&raw_text);
    let mut images = Vec::new();
    let mut files_found = Vec::new();
    let mut traces = Vec::new();
    let mut asked_for_image = false;
    let mut observations = Vec::new();

    if let Ok(env) = serde_json::from_str::<LlmEnvelope>(cleaned_json) {
        for call in &env.actions {
            let status_summary = execute_single_tool(
                app,
                state,
                &call.tool,
                &call.args,
                settings.allow_shell_commands,
                &mut images,
                &mut files_found,
                &mut screen_data_url,
                &mut asked_for_image,
            )
            .await;
            match status_summary {
                Ok(obs) => {
                    traces.push(ActionExecutionTrace {
                        tool: call.tool.clone(),
                        summary: obs.chars().take(120).collect(),
                        status: "ok".into(),
                    });
                    if !obs.is_empty() {
                        observations.push(obs);
                    }
                }
                Err(err) => {
                    traces.push(ActionExecutionTrace {
                        tool: call.tool.clone(),
                        summary: err.clone(),
                        status: "error".into(),
                    });
                }
            }
        }

        let mut reply = env.final_reply.trim().to_string();
        if reply.is_empty() {
            reply = if !observations.is_empty() {
                observations.join("\n\n")
            } else {
                "Executed on your mark, sir.".into()
            };
        } else if !observations.is_empty()
            && observations.iter().any(|o| o.contains(":\n") || o.contains("°C"))
        {
            reply = format!("{}\n\n{}", reply, observations.join("\n"));
        }

        Ok((
            AssistantTurnResult {
                reply,
                transcript: None,
                mode_used: format!("{} ({})", provider.to_uppercase(), model),
                asked_for_image,
                notification_sent: false,
                images,
                embeds: Vec::new(),
                elapsed_ms: 0,
                screen_capture_data_url: screen_data_url,
                files_found,
                traces,
            },
            env.links,
        ))
    } else {
        Ok((
            AssistantTurnResult {
                reply: raw_text.trim().to_string(),
                transcript: None,
                mode_used: format!("{} ({})", provider.to_uppercase(), model),
                asked_for_image: false,
                notification_sent: false,
                images,
                embeds: Vec::new(),
                elapsed_ms: 0,
                screen_capture_data_url: screen_data_url,
                files_found,
                traces,
            },
            Vec::new(),
        ))
    }
}

async fn execute_single_tool(
    app: &AppHandle,
    state: &Arc<AppState>,
    tool: &str,
    args: &Value,
    allow_shell: bool,
    images: &mut Vec<ImageResult>,
    files_found: &mut Vec<String>,
    screen_data_url: &mut Option<String>,
    asked_for_image: &mut bool,
) -> Result<String, String> {
    match tool {
        "search_images" => {
            *asked_for_image = true;
            let q = args
                .get("query")
                .and_then(|v| v.as_str())
                .unwrap_or("technology");
            let found = image_search::search_images(&state.http_client, q, 6).await?;
            let count = found.len();
            images.extend(found);
            Ok(format!("Acquired {} visual recon images for '{}'.", count, q))
        }
        "capture_screen" => {
            let url = commands_engine::capture_screen_data_url().await?;
            *screen_data_url = Some(url);
            Ok("Captured live primary display frame.".into())
        }
        "screen_guide" => {
            let x = args.get("x_pct").and_then(|v| v.as_f64()).unwrap_or(50.0);
            let y = args.get("y_pct").and_then(|v| v.as_f64()).unwrap_or(50.0);
            let label = args
                .get("label")
                .and_then(|v| v.as_str())
                .unwrap_or("TARGET");
            commands_engine::project_screen_guide_overlay(app, x, y, label)
        }
        "control_app" => {
            let app_name = args.get("app").and_then(|v| v.as_str()).unwrap_or("");
            let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("open");
            commands_engine::control_application(app_name, action).await
        }
        "manage_window" => {
            let action = args
                .get("action")
                .and_then(|v| v.as_str())
                .unwrap_or("maximize");
            commands_engine::manage_window_action(action).await
        }
        "system_control" => {
            let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("");
            let val = match args.get("value") {
                Some(Value::String(s)) => s.clone(),
                Some(Value::Number(n)) => n.to_string(),
                _ => String::new(),
            };
            commands_engine::system_control(action, &val).await
        }
        "media_control" => {
            let action = args
                .get("action")
                .and_then(|v| v.as_str())
                .unwrap_or("play_pause");
            commands_engine::media_control(action).await
        }
        "search_files" => {
            let q = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
            let recent = args
                .get("recent_downloads")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let list = commands_engine::spotlight_file_search(q, recent).await?;
            let count = list.len();
            files_found.extend(list);
            Ok(format!("Located {} matching files on disk.", count))
        }
        "clipboard" => {
            let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("read");
            commands_engine::clipboard_tool(action).await
        }
        "set_timer" => {
            let secs = args.get("seconds").and_then(|v| v.as_u64()).unwrap_or(60);
            let label = args
                .get("label")
                .and_then(|v| v.as_str())
                .unwrap_or("JARVIS Timer");
            Ok(commands_engine::schedule_timer(
                app.clone(),
                Arc::clone(state),
                secs,
                label.to_string(),
            ))
        }
        "weather" => {
            let loc = args.get("location").and_then(|v| v.as_str()).unwrap_or("");
            commands_engine::fetch_live_weather(&state.http_client, loc).await
        }
        "wikipedia" => {
            let topic = args.get("topic").and_then(|v| v.as_str()).unwrap_or("");
            commands_engine::fetch_wikipedia_summary(&state.http_client, topic).await
        }
        "calculate" => {
            let expr = args.get("expression").and_then(|v| v.as_str()).unwrap_or("0");
            let val = commands_engine::evaluate_math_expression(expr).await?;
            Ok(format!("Result: {}", val))
        }
        "run_applescript" => {
            let script = args.get("script").and_then(|v| v.as_str()).unwrap_or("");
            commands_engine::run_applescript(script).await
        }
        "run_shell" => {
            if !allow_shell {
                return Err("Shell execution is disabled in HUD Settings.".into());
            }
            let cmd = args.get("command").and_then(|v| v.as_str()).unwrap_or("");
            commands_engine::run_shell_raw(cmd).await
        }
        _ => Err(format!("Unknown tool '{}'", tool)),
    }
}

async fn call_llm_provider_text(
    client: &reqwest::Client,
    provider: &str,
    api_key: &str,
    model: &str,
    ollama_url: &str,
    system_prompt: &str,
    user_prompt: &str,
) -> Result<String, String> {
    call_llm_provider(
        client,
        provider,
        api_key,
        model,
        ollama_url,
        system_prompt,
        user_prompt,
        &[],
        None,
        false,
    )
    .await
}

async fn call_llm_provider(
    client: &reqwest::Client,
    provider: &str,
    api_key: &str,
    model: &str,
    ollama_url: &str,
    system_prompt: &str,
    user_prompt: &str,
    history: &[ChatHistoryEntry],
    screen_data_url: Option<&str>,
    json_mode: bool,
) -> Result<String, String> {
    match provider {
        "gemini" => {
            let url = format!(
                "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent?key={}",
                model, api_key
            );
            let mut contents: Vec<Value> = history
                .iter()
                .map(|h| {
                    let role = if h.role == "assistant" { "model" } else { "user" };
                    json!({ "role": role, "parts": [{ "text": h.content }] })
                })
                .collect();

            let mut parts = vec![json!({ "text": user_prompt })];
            if let Some(data_url) = screen_data_url {
                if let Some(b64) = data_url.strip_prefix("data:image/jpeg;base64,") {
                    parts.push(json!({
                        "inline_data": {
                            "mime_type": "image/jpeg",
                            "data": b64
                        }
                    }));
                }
            }
            contents.push(json!({ "role": "user", "parts": parts }));

            let mut gen_cfg = json!({ "temperature": 0.3 });
            if json_mode {
                gen_cfg["responseMimeType"] = json!("application/json");
            }
            let use_thinking_zero = model.starts_with("gemini-2.5-flash");
            if use_thinking_zero {
                gen_cfg["thinkingConfig"] = json!({ "thinkingBudget": 0 });
            }

            let body = json!({
                "system_instruction": { "parts": [{ "text": system_prompt }] },
                "contents": contents,
                "generationConfig": gen_cfg
            });
            let mut resp = client.post(&url).json(&body).send().await.map_err(|e| e.to_string())?;
            if resp.status().as_u16() == 400 && use_thinking_zero {
                let mut fallback_cfg = json!({ "temperature": 0.3 });
                if json_mode {
                    fallback_cfg["responseMimeType"] = json!("application/json");
                }
                let fallback_body = json!({
                    "system_instruction": { "parts": [{ "text": system_prompt }] },
                    "contents": contents,
                    "generationConfig": fallback_cfg
                });
                resp = client
                    .post(&url)
                    .json(&fallback_body)
                    .send()
                    .await
                    .map_err(|e| e.to_string())?;
            }
            if !resp.status().is_success() {
                return Err(format!("Gemini HTTP {}", resp.status()));
            }
            let val: Value = resp.json().await.map_err(|e| e.to_string())?;
            val.get("candidates")
                .and_then(|c| c.get(0))
                .and_then(|c| c.get("content"))
                .and_then(|c| c.get("parts"))
                .and_then(|p| p.get(0))
                .and_then(|p| p.get("text"))
                .and_then(|t| t.as_str())
                .map(|s| s.to_string())
                .ok_or_else(|| "Empty Gemini response".into())
        }
        "openai" => {
            let mut messages: Vec<Value> = vec![json!({ "role": "system", "content": system_prompt })];
            for h in history {
                messages.push(json!({ "role": h.role, "content": h.content }));
            }
            let mut user_content = vec![json!({ "type": "text", "text": user_prompt })];
            if let Some(data_url) = screen_data_url {
                user_content.push(json!({
                    "type": "image_url",
                    "image_url": { "url": data_url }
                }));
            }
            messages.push(json!({ "role": "user", "content": user_content }));

            let mut body = json!({
                "model": model,
                "messages": messages,
                "temperature": 0.3
            });
            if json_mode {
                body["response_format"] = json!({ "type": "json_object" });
            }
            let resp = client
                .post("https://api.openai.com/v1/chat/completions")
                .bearer_auth(api_key)
                .json(&body)
                .send()
                .await
                .map_err(|e| e.to_string())?;
            if !resp.status().is_success() {
                return Err(format!("OpenAI HTTP {}", resp.status()));
            }
            let val: Value = resp.json().await.map_err(|e| e.to_string())?;
            val.get("choices")
                .and_then(|c| c.get(0))
                .and_then(|c| c.get("message"))
                .and_then(|m| m.get("content"))
                .and_then(|t| t.as_str())
                .map(|s| s.to_string())
                .ok_or_else(|| "Empty OpenAI response".into())
        }
        "anthropic" => {
            let mut messages: Vec<Value> = history
                .iter()
                .map(|h| json!({ "role": h.role, "content": h.content }))
                .collect();
            let mut content = Vec::new();
            if let Some(data_url) = screen_data_url {
                if let Some(b64) = data_url.strip_prefix("data:image/jpeg;base64,") {
                    content.push(json!({
                        "type": "image",
                        "source": { "type": "base64", "media_type": "image/jpeg", "data": b64 }
                    }));
                }
            }
            content.push(json!({ "type": "text", "text": user_prompt }));
            messages.push(json!({ "role": "user", "content": content }));
            let body = json!({
                "model": model,
                "max_tokens": 1024,
                "system": system_prompt,
                "messages": messages
            });
            let resp = client
                .post("https://api.anthropic.com/v1/messages")
                .header("x-api-key", api_key)
                .header("anthropic-version", "2023-06-01")
                .json(&body)
                .send()
                .await
                .map_err(|e| e.to_string())?;
            if !resp.status().is_success() {
                return Err(format!("Anthropic HTTP {}", resp.status()));
            }
            let val: Value = resp.json().await.map_err(|e| e.to_string())?;
            val.get("content")
                .and_then(|c| c.get(0))
                .and_then(|c| c.get("text"))
                .and_then(|t| t.as_str())
                .map(|s| s.to_string())
                .ok_or_else(|| "Empty Anthropic response".into())
        }
        "ollama" => {
            let base = ollama_url.trim_end_matches('/');
            let url = format!("{}/api/chat", base);
            let mut messages: Vec<Value> = vec![json!({ "role": "system", "content": system_prompt })];
            for h in history {
                messages.push(json!({ "role": h.role, "content": h.content }));
            }
            let mut msg = json!({ "role": "user", "content": user_prompt });
            if let Some(data_url) = screen_data_url {
                if let Some(b64) = data_url.strip_prefix("data:image/jpeg;base64,") {
                    msg["images"] = json!([b64]);
                }
            }
            messages.push(msg);
            let mut body = json!({
                "model": model,
                "stream": false,
                "messages": messages
            });
            if json_mode {
                body["format"] = json!("json");
            }
            let resp = client.post(&url).json(&body).send().await.map_err(|e| e.to_string())?;
            if !resp.status().is_success() {
                return Err(format!("Ollama HTTP {}", resp.status()));
            }
            let val: Value = resp.json().await.map_err(|e| e.to_string())?;
            val.get("message")
                .and_then(|m| m.get("content"))
                .and_then(|t| t.as_str())
                .map(|s| s.to_string())
                .ok_or_else(|| "Empty Ollama response".into())
        }
        _ => Err("No LLM provider configured".into()),
    }
}

fn strip_json_fences(s: &str) -> &str {
    let trimmed = s.trim();
    if let Some(inner) = trimmed.strip_prefix("```json") {
        inner.trim_end_matches("```").trim()
    } else if let Some(inner) = trimmed.strip_prefix("```") {
        inner.trim_end_matches("```").trim()
    } else {
        trimmed
    }
}

/// Built-in Zero-Key Stark Tactical Router:
/// Understands natural language across 80+ computer-use, image search, system, overlay, media, file, dev, and web commands!
async fn run_local_tactical_router(
    app: &AppHandle,
    state: &Arc<AppState>,
    telemetry: &Arc<TelemetryMonitor>,
    prompt: &str,
    detected_img_query: Option<String>,
    mut screen_data_url: Option<String>,
) -> AssistantTurnResult {
    let assistant_name = state
        .settings
        .lock()
        .map(|s| s.assistant_name.clone())
        .unwrap_or_else(|_| "Jarvis".to_string());
    let lower = normalize_command(prompt, &assistant_name);

    let mut traces = Vec::new();
    let mut images = Vec::new();
    let mut files_found = Vec::new();

    // 1. Live Image Search + Notification Trigger
    if let Some(query) = detected_img_query {
        let asked_for_image = true;
        match image_search::search_images(&state.http_client, &query, 6).await {
            Ok(found) if !found.is_empty() => {
                let count = found.len();
                let top = found[0].title.clone();
                traces.push(ActionExecutionTrace {
                    tool: "search_images".into(),
                    summary: format!("Visual Recon '{}' -> {} high-res matches", query, count),
                    status: "ok".into(),
                });
                images = found;
                return AssistantTurnResult {
                    reply: format!(
                        "Right away, sir. I've acquired {} visual matches for \"{}\" (leading with \"{}\"), pinned them to your Visual Recon Widget, and dispatched a desktop notification.",
                        count, query, top
                    ),
                    transcript: None,
                    mode_used: "Stark Tactical Core".into(),
                    asked_for_image,
                    notification_sent: false,
                    images,
                    embeds: Vec::new(),
                    elapsed_ms: 0,
                    screen_capture_data_url: screen_data_url,
                    files_found,
                    traces,
                };
            }
            Ok(_) => {
                return AssistantTurnResult {
                    reply: format!(
                        "I scanned the visual archives for \"{}\", sir, but no unobstructed imagery matched those exact parameters. Try a broader visual query.",
                        query
                    ),
                    transcript: None,
                    mode_used: "Stark Tactical Core".into(),
                    asked_for_image,
                    notification_sent: false,
                    images,
                    embeds: Vec::new(),
                    elapsed_ms: 0,
                    screen_capture_data_url: screen_data_url,
                    files_found,
                    traces,
                };
            }
            Err(e) => {
                return AssistantTurnResult {
                    reply: format!("Visual recon uplink encountered turbulence: {}", e),
                    transcript: None,
                    mode_used: "Stark Tactical Core".into(),
                    asked_for_image,
                    notification_sent: false,
                    images,
                    embeds: Vec::new(),
                    elapsed_ms: 0,
                    screen_capture_data_url: screen_data_url,
                    files_found,
                    traces,
                };
            }
        }
    }

    // 1b. Bare Pasted URL -> Instant Rich Link Preview / YouTube / Spotify Embed inside Bubble
    let trimmed_raw = prompt.trim();
    if (trimmed_raw.starts_with("https://") || trimmed_raw.starts_with("http://")) && !trimmed_raw.contains(' ') {
        let embeds = link_embeds::resolve_embeds(&state.http_client, vec![trimmed_raw.to_string()]).await;
        let title = embeds
            .first()
            .map(|e| e.title.clone())
            .unwrap_or_else(|| trimmed_raw.to_string());
        let kind_label = embeds
            .first()
            .map(|e| e.embed_kind.as_str())
            .unwrap_or("link");
        traces.push(ActionExecutionTrace {
            tool: "link_embed".into(),
            summary: format!("Resolved {} card: {}", kind_label, title),
            status: "ok".into(),
        });
        return AssistantTurnResult {
            reply: format!("Loaded interactive preview for **{}**, sir.", title),
            transcript: None,
            mode_used: "Link & Embed Card".into(),
            asked_for_image: false,
            notification_sent: false,
            images,
            embeds,
            elapsed_ms: 0,
            screen_capture_data_url: screen_data_url,
            files_found,
            traces,
        };
    }

    // 2. Direct Shell (`$ ...` or `run shell ...`) or AppleScript (`applescript: ...`)
    if let Some(shell_cmd) = prompt.trim().strip_prefix("$ ").or_else(|| prompt.trim().strip_prefix("shell: ")) {
        let allow = state.settings.lock().map(|s| s.allow_shell_commands).unwrap_or(true);
        let reply = if allow {
            match commands_engine::run_shell_raw(shell_cmd).await {
                Ok(out) => {
                    traces.push(ActionExecutionTrace {
                        tool: "run_shell".into(),
                        summary: format!("$ {}", shell_cmd),
                        status: "ok".into(),
                    });
                    if out.trim().is_empty() {
                        format!("Command `{}` executed cleanly with zero output, sir.", shell_cmd)
                    } else {
                        format!("Shell telemetry for `{}`:\n```\n{}\n```", shell_cmd, out.trim())
                    }
                }
                Err(e) => format!("Shell execution fault: {}", e),
            }
        } else {
            "Shell command execution is currently locked in HUD Settings, sir.".into()
        };
        return AssistantTurnResult {
            reply,
            transcript: None,
            mode_used: "Stark Workshop Shell".into(),
            asked_for_image: false,
            notification_sent: false,
            images,
            embeds: Vec::new(),
            elapsed_ms: 0,
            screen_capture_data_url: screen_data_url,
            files_found,
            traces,
        };
    }

    // 3. Skydive Holographic Screen Guide Overlay ("show screen guide...", "point to...", "highlight on screen...")
    if lower.contains("screen guide")
        || lower.contains("overlay guide")
        || lower.starts_with("point to ")
        || lower.starts_with("highlight ")
        || lower.contains("where is control center")
        || lower.contains("where is apple menu")
    {
        let (x, y, label) = if lower.contains("top right") || lower.contains("control center") {
            (93.0, 5.0, "CONTROL CENTER")
        } else if lower.contains("top left") || lower.contains("apple") {
            (4.0, 5.0, "APPLE SYSTEM MENU")
        } else if lower.contains("bottom") || lower.contains("dock") {
            (50.0, 93.0, "MACOS APPLICATION DOCK")
        } else if lower.contains("left") {
            (14.0, 50.0, "LEFT SECTOR")
        } else if lower.contains("right") {
            (86.0, 50.0, "RIGHT SECTOR")
        } else {
            (50.0, 45.0, "HUD TARGET LOCK")
        };

        let msg = commands_engine::project_screen_guide_overlay(app, x, y, label)
            .unwrap_or_else(|e| e);
        traces.push(ActionExecutionTrace {
            tool: "screen_guide".into(),
            summary: msg.clone(),
            status: "ok".into(),
        });
        return AssistantTurnResult {
            reply: format!(
                "Projecting a holographic Skydive reticle onto your display now, sir — {}. The overlay is click-through so it won't interrupt your cursor.",
                msg
            ),
            transcript: None,
            mode_used: "Skydive Overlay Engine".into(),
            asked_for_image: false,
            notification_sent: false,
            images,
            embeds: Vec::new(),
            elapsed_ms: 0,
            screen_capture_data_url: screen_data_url,
            files_found,
            traces,
        };
    }

    // 4. Skydive Live Screen Capture & Workspace Context
    if lower.contains("capture my screen")
        || lower.contains("capture screen")
        || lower.contains("inspect active workspace")
        || lower.contains("take a screenshot")
        || lower.contains("look at my screen")
        || lower.contains("what is on my screen")
    {
        if screen_data_url.is_none() {
            screen_data_url = commands_engine::capture_screen_data_url().await.ok();
        }
        let snap = telemetry.snapshot();
        traces.push(ActionExecutionTrace {
            tool: "capture_screen".into(),
            summary: format!("Captured primary display • Active app: {}", snap.frontmost_app),
            status: if screen_data_url.is_some() { "ok".into() } else { "warn".into() },
        });
        let reply = if screen_data_url.is_some() {
            format!(
                "Live display feed captured into your Skydive Vision Widget, sir. Active workspace focus is **{}** with system CPU at {:.1}% and {:.1} GB RAM active. Connect a multimodal key (Gemini/OpenAI/Claude/Ollama) anytime in Settings for deep pixel-level reasoning.",
                snap.frontmost_app, snap.cpu_usage_pct, snap.ram_used_gb
            )
        } else {
            format!(
                "Active frontmost application is **{}**, sir. Grant Screen Recording permission in macOS System Settings if you'd like live optical screen frames streamed into the HUD.",
                snap.frontmost_app
            )
        };
        return AssistantTurnResult {
            reply,
            transcript: None,
            mode_used: "Skydive Vision Core".into(),
            asked_for_image: false,
            notification_sent: false,
            images,
            embeds: Vec::new(),
            elapsed_ms: 0,
            screen_capture_data_url: screen_data_url,
            files_found,
            traces,
        };
    }

    // 5. Window Tiling & Desktop Management
    if lower.contains("mission control") || lower.contains("task view") {
        let res = commands_engine::manage_window_action("mission_control").await.unwrap_or_default();
        traces.push(ActionExecutionTrace { tool: "manage_window".into(), summary: res.clone(), status: "ok".into() });
        return simple_turn(format!("{} At your service, sir.", res), traces);
    }
    if lower.contains("show desktop") || lower.contains("clear desktop") {
        let res = commands_engine::manage_window_action("show_desktop").await.unwrap_or_else(|e| e);
        traces.push(ActionExecutionTrace { tool: "manage_window".into(), summary: res.clone(), status: "ok".into() });
        return simple_turn(format!("{} Workspace cleared, sir.", res), traces);
    }
    if lower.contains("window") || lower.starts_with("tile ") || lower.starts_with("maximize") || lower.starts_with("center ") {
        let win_act = if lower.contains("left") {
            Some("left")
        } else if lower.contains("right") {
            Some("right")
        } else if lower.contains("max") || lower.contains("full") {
            Some("maximize")
        } else if lower.contains("center") {
            Some("center")
        } else {
            None
        };
        if let Some(act) = win_act {
            let msg = commands_engine::manage_window_action(act).await.unwrap_or_else(|e| e);
            traces.push(ActionExecutionTrace { tool: "manage_window".into(), summary: msg.clone(), status: "ok".into() });
            return simple_turn(format!("{} Geometry locked, sir.", msg), traces);
        }
    }

    // 6. Open / Launch / Quit / Close URLs or Installed Applications
    if let Some(rest) = lower
        .strip_prefix("open ")
        .or_else(|| lower.strip_prefix("launch "))
        .or_else(|| lower.strip_prefix("start "))
    {
        let target = rest.trim().trim_end_matches(['.', '!']);
        if target.starts_with("http://") || target.starts_with("https://") || (target.contains('.') && !target.contains(' ')) {
            let url = if target.starts_with("http") {
                target.to_string()
            } else {
                format!("https://{}", target)
            };
            let _ = commands_engine::open_url_or_target(&url).await;
            traces.push(ActionExecutionTrace { tool: "open_url".into(), summary: url.clone(), status: "ok".into() });
            return simple_turn(format!("Opening `{}` in your browser now, sir.", url), traces);
        }
        // Match against installed macOS apps (case-insensitive)
        let installed = commands_engine::scan_installed_apps();
        let matched_app = installed
            .iter()
            .find(|a| a.to_lowercase() == target)
            .or_else(|| installed.iter().find(|a| a.to_lowercase().contains(target)))
            .cloned()
            .unwrap_or_else(|| title_case(target));

        match commands_engine::control_application(&matched_app, "open").await {
            Ok(msg) => {
                traces.push(ActionExecutionTrace { tool: "control_app".into(), summary: msg, status: "ok".into() });
                return simple_turn(format!("Launching **{}** for you now, sir.", matched_app), traces);
            }
            Err(e) => {
                return simple_turn(format!("I couldn't launch '{}', sir: {}", matched_app, e), traces);
            }
        }
    }

    if let Some(rest) = lower.strip_prefix("quit ").or_else(|| lower.strip_prefix("close app ")) {
        let app_target = title_case(rest.trim());
        match commands_engine::control_application(&app_target, "quit").await {
            Ok(msg) => {
                traces.push(ActionExecutionTrace { tool: "control_app".into(), summary: msg, status: "ok".into() });
                return simple_turn(format!("Terminated **{}** cleanly, sir.", app_target), traces);
            }
            Err(e) => return simple_turn(format!("Unable to quit {}: {}", app_target, e), traces),
        }
    }

    // 7. Audio Volume, Dark Mode, Power & Hardware Telemetry
    if lower.contains("dark mode") || lower.contains("light mode") {
        let act = if lower.contains("toggle") {
            "dark_mode_toggle"
        } else if lower.contains("light mode") || lower.contains("off") {
            "dark_mode_off"
        } else {
            "dark_mode_on"
        };
        let msg = commands_engine::system_control(act, "").await.unwrap_or_else(|e| e);
        traces.push(ActionExecutionTrace { tool: "system_control".into(), summary: msg.clone(), status: "ok".into() });
        return simple_turn(format!("{} Visuals updated, sir.", msg), traces);
    }

    if lower.contains("unmute") {
        let msg = commands_engine::system_control("unmute", "").await.unwrap_or_else(|e| e);
        traces.push(ActionExecutionTrace { tool: "system_control".into(), summary: msg.clone(), status: "ok".into() });
        return simple_turn(format!("{} Acoustics online, sir.", msg), traces);
    }
    if lower.contains("mute") {
        let msg = commands_engine::system_control("mute", "").await.unwrap_or_else(|e| e);
        traces.push(ActionExecutionTrace { tool: "system_control".into(), summary: msg.clone(), status: "ok".into() });
        return simple_turn(format!("{} Silence engaged, sir.", msg), traces);
    }
    if lower.contains("volume") || lower.contains("louder") || lower.contains("quieter") || lower.contains("softer") {
        if let Some(num) = extract_first_number(&lower) {
            let msg = commands_engine::system_control("set_volume", &num.to_string()).await.unwrap_or_else(|e| e);
            traces.push(ActionExecutionTrace { tool: "system_control".into(), summary: msg.clone(), status: "ok".into() });
            return simple_turn(format!("{} Audio calibrated, sir.", msg), traces);
        } else if lower.contains("up") || lower.contains("louder") || lower.contains("increase") {
            let msg = commands_engine::system_control("volume_up", "").await.unwrap_or_else(|e| e);
            traces.push(ActionExecutionTrace { tool: "system_control".into(), summary: msg.clone(), status: "ok".into() });
            return simple_turn(msg, traces);
        } else if lower.contains("down") || lower.contains("quieter") || lower.contains("softer") || lower.contains("lower") {
            let msg = commands_engine::system_control("volume_down", "").await.unwrap_or_else(|e| e);
            traces.push(ActionExecutionTrace { tool: "system_control".into(), summary: msg.clone(), status: "ok".into() });
            return simple_turn(msg, traces);
        }
    }

    if lower.contains("sleep display") || lower.contains("turn off screen") {
        let msg = commands_engine::system_control("sleep_display", "").await.unwrap_or_else(|e| e);
        traces.push(ActionExecutionTrace { tool: "system_control".into(), summary: msg.clone(), status: "ok".into() });
        return simple_turn(msg, traces);
    }

    if lower.contains("top cpu") || lower.contains("top process") || lower.contains("heavy process") {
        let msg = commands_engine::system_control("top_processes", "").await.unwrap_or_else(|e| e);
        traces.push(ActionExecutionTrace { tool: "top_processes".into(), summary: "Scanned active processes".into(), status: "ok".into() });
        return simple_turn(format!("Here is the live process load breakdown, sir:\n```\n{}\n```", msg), traces);
    }

    if lower.contains("listening") && lower.contains("port") || lower == "ports" || lower.contains("open ports") {
        let msg = commands_engine::system_control("listening_ports", "").await.unwrap_or_else(|e| e);
        traces.push(ActionExecutionTrace { tool: "listening_ports".into(), summary: "Scanned TCP ports".into(), status: "ok".into() });
        return simple_turn(format!("Workshop port scan complete, sir:\n```\n{}\n```", msg), traces);
    }

    if lower.contains("network") || lower.contains("ip address") || lower.contains("wifi") || lower.contains("wi-fi") {
        let msg = commands_engine::system_control("network_info", "").await.unwrap_or_else(|e| e);
        traces.push(ActionExecutionTrace { tool: "network_info".into(), summary: "Inspected network interfaces".into(), status: "ok".into() });
        return simple_turn(format!("Sub-net reconnaissance complete, sir:\n```\n{}\n```", msg), traces);
    }

    if lower.contains("diagnostics")
        || lower.contains("system status")
        || lower.contains("telemetry")
        || lower.contains("battery")
        || lower.contains("cpu")
        || lower.contains("memory")
        || lower.contains("ram")
    {
        let s = telemetry.snapshot();
        let batt_str = match s.battery_pct {
            Some(p) => format!("{}% ({})", p, if s.battery_charging { "Charging" } else { "On Battery" }),
            None => "AC Mains Direct".into(),
        };
        traces.push(ActionExecutionTrace { tool: "telemetry_scan".into(), summary: "Full Arc Core telemetry sweep".into(), status: "ok".into() });
        return simple_turn(
            format!(
                "All systems nominal, sir.\n• **CPU Load**: {:.1}%\n• **System Memory**: {:.1} GB / {:.1} GB ({:.0}%)\n• **J.A.R.V.I.S. Native Rust Footprint**: {:.1} MB RAM\n• **Storage Free**: {:.1} GB / {:.1} GB\n• **Power Cells**: {}\n• **System Uptime**: {:.1} hours\n• **Active Focus**: {}",
                s.cpu_usage_pct, s.ram_used_gb, s.ram_total_gb, s.ram_pct, s.jarvis_ram_mb, s.disk_free_gb, s.disk_total_gb, batt_str, s.uptime_hours, s.frontmost_app
            ),
            traces,
        );
    }

    // 8. Media & Music Control
    if lower.contains("play pause")
        || lower == "play music"
        || lower == "pause music"
        || lower == "toggle music"
    {
        let msg = commands_engine::media_control("play_pause").await.unwrap_or_else(|e| e);
        traces.push(ActionExecutionTrace { tool: "media_control".into(), summary: msg.clone(), status: "ok".into() });
        return simple_turn(msg, traces);
    }
    if lower.contains("next track") || lower.contains("skip song") || lower.contains("next song") {
        let msg = commands_engine::media_control("next").await.unwrap_or_else(|e| e);
        traces.push(ActionExecutionTrace { tool: "media_control".into(), summary: msg.clone(), status: "ok".into() });
        return simple_turn(msg, traces);
    }
    if lower.contains("previous track") || lower.contains("previous song") {
        let msg = commands_engine::media_control("previous").await.unwrap_or_else(|e| e);
        traces.push(ActionExecutionTrace { tool: "media_control".into(), summary: msg.clone(), status: "ok".into() });
        return simple_turn(msg, traces);
    }
    if lower.contains("what song") || lower.contains("now playing") || lower.contains("what's playing") {
        let msg = commands_engine::media_control("now_playing").await.unwrap_or_else(|e| e);
        traces.push(ActionExecutionTrace { tool: "media_control".into(), summary: "Checked active track".into(), status: "ok".into() });
        return simple_turn(msg, traces);
    }

    // 9. File & Spotlight Search
    if lower.contains("recent files in downloads") || lower.contains("recent downloads") || lower == "downloads" {
        if let Ok(list) = commands_engine::spotlight_file_search("", true).await {
            let count = list.len();
            files_found = list;
            traces.push(ActionExecutionTrace { tool: "spotlight_search".into(), summary: format!("Listed {} recent Downloads", count), status: "ok".into() });
            return AssistantTurnResult {
                reply: format!("I've pulled up the {} most recent items in your Downloads folder below, sir. Click any entry to Preview or Reveal.", count),
                transcript: None,
                mode_used: "Stark File Index".into(),
                asked_for_image: false,
                notification_sent: false,
                images,
                embeds: Vec::new(),
                elapsed_ms: 0,
                screen_capture_data_url: screen_data_url,
                files_found,
                traces,
            };
        }
    }

    if lower.starts_with("find ") && (lower.contains("file") || lower.contains("pdf") || lower.contains("named ")) {
        let q = if lower.contains("pdf") {
            ".pdf".to_string()
        } else {
            lower
                .replace("find files named", "")
                .replace("find file named", "")
                .replace("find files", "")
                .replace("on my mac", "")
                .replace("on my pc", "")
                .replace("on my computer", "")
                .trim()
                .to_string()
        };
        if let Ok(list) = commands_engine::spotlight_file_search(&q, false).await {
            let count = list.len();
            files_found = list;
            traces.push(ActionExecutionTrace { tool: "spotlight_search".into(), summary: format!("Spotlight '{}' -> {} files", q, count), status: "ok".into() });
            return AssistantTurnResult {
                reply: format!("File index returned {} matches for `{}`, sir.", count, q),
                transcript: None,
                mode_used: "Stark File Index".into(),
                asked_for_image: false,
                notification_sent: false,
                images,
                embeds: Vec::new(),
                elapsed_ms: 0,
                screen_capture_data_url: screen_data_url,
                files_found,
                traces,
            };
        }
    }

    // 10. Clipboard, UUID & Password Generator
    if lower.contains("uuid") {
        let msg = commands_engine::clipboard_tool("uuid").await.unwrap_or_else(|e| e);
        traces.push(ActionExecutionTrace { tool: "clipboard_uuid".into(), summary: "Generated UUID to clipboard".into(), status: "ok".into() });
        return simple_turn(msg, traces);
    }
    if lower.contains("generate") && (lower.contains("password") || lower.contains("key")) {
        let msg = commands_engine::clipboard_tool("password").await.unwrap_or_else(|e| e);
        traces.push(ActionExecutionTrace { tool: "clipboard_key".into(), summary: "Generated high-entropy key".into(), status: "ok".into() });
        return simple_turn(msg, traces);
    }
    if lower.contains("clipboard") {
        let msg = commands_engine::clipboard_tool("read").await.unwrap_or_else(|e| e);
        traces.push(ActionExecutionTrace { tool: "clipboard_read".into(), summary: "Inspected clipboard".into(), status: "ok".into() });
        return simple_turn(msg, traces);
    }

    // 11. Timers & Reminders with Native Notification
    if lower.contains("timer") || lower.starts_with("remind me in ") {
        if let Some(num) = extract_first_number(&lower) {
            let multiplier = if lower.contains("hour") {
                3600
            } else if lower.contains("min") {
                60
            } else {
                1
            };
            let secs = (num as u64).saturating_mul(multiplier).max(1);
            let msg = commands_engine::schedule_timer(
                app.clone(),
                Arc::clone(state),
                secs,
                prompt.to_string(),
            );
            traces.push(ActionExecutionTrace { tool: "set_timer".into(), summary: format!("Timer {}s", secs), status: "ok".into() });
            return simple_turn(msg, traces);
        }
    }

    // 12. Live Weather
    if lower.contains("weather") || lower.contains("temperature outside") || lower.contains("forecast") {
        let loc = if let Some(idx) = lower.find(" in ") {
            lower[idx + 4..].trim_matches(['?', '.', ' ']).to_string()
        } else {
            String::new()
        };
        match commands_engine::fetch_live_weather(&state.http_client, &loc).await {
            Ok(w) => {
                traces.push(ActionExecutionTrace { tool: "live_weather".into(), summary: "Fetched atmospheric telemetry".into(), status: "ok".into() });
                return simple_turn(w, traces);
            }
            Err(e) => return simple_turn(format!("Weather satellite link unavailable: {}", e), traces),
        }
    }

    // 13. Scientific Calculator / Math
    if let Some(expr) = lower
        .strip_prefix("calculate ")
        .or_else(|| lower.strip_prefix("compute "))
        .or_else(|| lower.strip_prefix("math "))
    {
        if let Ok(ans) = commands_engine::evaluate_math_expression(expr).await {
            traces.push(ActionExecutionTrace { tool: "scientific_math".into(), summary: format!("{} = {}", expr, ans), status: "ok".into() });
            return simple_turn(format!("Calculation complete, sir: `{}` = **{}**", expr.trim(), ans), traces);
        }
    }

    // 14. Web Search Launchers & Link Cards (Google / YouTube / GitHub)
    if let Some(q) = lower
        .strip_prefix("youtube ")
        .or_else(|| lower.strip_prefix("find video "))
    {
        let clean_q = q.trim();
        let yt_url = format!("https://www.youtube.com/results?search_query={}", urlencoding::encode(clean_q));
        traces.push(ActionExecutionTrace { tool: "youtube_search".into(), summary: format!("YouTube: {}", clean_q), status: "ok".into() });
        return AssistantTurnResult {
            reply: format!("Here's a quick YouTube search link for **{}**, sir.", clean_q),
            transcript: None,
            mode_used: "Web & Media Link".into(),
            asked_for_image: false,
            notification_sent: false,
            images,
            embeds: vec![LinkEmbed {
                url: yt_url,
                title: format!("YouTube: {}", title_case(clean_q)),
                description: format!("Search YouTube videos for \"{}\"", clean_q),
                domain: "youtube.com".to_string(),
                image_url: None,
                embed_kind: "article".to_string(),
                embed_url: None,
            }],
            elapsed_ms: 0,
            screen_capture_data_url: screen_data_url,
            files_found,
            traces,
        };
    }

    for (prefix, engine, base_url) in [
        ("search google for ", "Google", "https://www.google.com/search?q="),
        ("google ", "Google", "https://www.google.com/search?q="),
        ("search youtube for ", "YouTube", "https://www.youtube.com/results?search_query="),
        ("search github for ", "GitHub", "https://github.com/search?q="),
    ] {
        if let Some(q) = lower.strip_prefix(prefix) {
            let url = format!("{}{}", base_url, urlencoding::encode(q.trim()));
            let _ = commands_engine::open_url_or_target(&url).await;
            traces.push(ActionExecutionTrace { tool: "web_launcher".into(), summary: format!("{} search: {}", engine, q), status: "ok".into() });
            return AssistantTurnResult {
                reply: format!("Launched {} search for \"{}\" in your browser, sir.", engine, q.trim()),
                transcript: None,
                mode_used: "Web Launcher".into(),
                asked_for_image: false,
                notification_sent: false,
                images,
                embeds: vec![LinkEmbed {
                    url,
                    title: format!("{} Search: {}", engine, q.trim()),
                    description: format!("Open results on {}", engine),
                    domain: engine.to_lowercase() + ".com",
                    image_url: None,
                    embed_kind: "article".to_string(),
                    embed_url: None,
                }],
                elapsed_ms: 0,
                screen_capture_data_url: screen_data_url,
                files_found,
                traces,
            };
        }
    }

    // 15. Time & Date
    if lower.contains("what time") || lower == "time" || lower.contains("current date") {
        let time_cmd = if cfg!(target_os = "windows") {
            "Get-Date -Format 'dddd, MMMM dd, yyyy HH:mm:ss K'"
        } else {
            "date '+%A, %B %d, %Y at %H:%M:%S %Z'"
        };
        let now = commands_engine::run_shell_raw(time_cmd)
            .await
            .unwrap_or_default();
        return simple_turn(format!("It is currently **{}**, sir.", now.trim()), traces);
    }

    // 16. Conversational Stark Persona + Live Knowledge Lookup
    if lower.contains("who are you") || lower.contains("introduce yourself") || lower == "hello" || lower == "hi" || lower == "hey" {
        let s = telemetry.snapshot();
        return simple_turn(
            format!(
                "At your service, sir. I am **J.A.R.V.I.S. Mark VII** — running natively in Rust + Tauri at just **{:.1} MB RAM**. Ask me to search for any image (I'll populate your Visual Recon Widget and fire a macOS Notification), tile windows, launch any app, project holographic Skydive screen guides, control media/audio, run Stark Protocols, or connect an AI brain in Settings for unlimited reasoning.",
                s.jarvis_ram_mb
            ),
            traces,
        );
    }

    if let Some(topic) = lower
        .strip_prefix("tell me about ")
        .or_else(|| lower.strip_prefix("who is "))
        .or_else(|| lower.strip_prefix("what is a "))
        .or_else(|| lower.strip_prefix("what is "))
        .or_else(|| lower.strip_prefix("explain "))
    {
        let clean_topic = topic.trim_matches(['?', '.', '!']);
        if let Ok((summary, card, opt_img)) = commands_engine::fetch_wikipedia_card(&state.http_client, clean_topic).await {
            traces.push(ActionExecutionTrace { tool: "knowledge_archive".into(), summary: format!("Briefing: {}", clean_topic), status: "ok".into() });
            if let Some(img) = opt_img {
                images.push(img);
            }
            return AssistantTurnResult {
                reply: format!("From my intelligence archives on **{}**, sir:\n\n{}", card.title, summary),
                transcript: None,
                mode_used: "Knowledge Archive".into(),
                asked_for_image: false,
                notification_sent: false,
                images,
                embeds: vec![card],
                elapsed_ms: 0,
                screen_capture_data_url: screen_data_url,
                files_found,
                traces,
            };
        }
    }

    // Fallback: try math expression if digits + operators, else helpful Gemini setup / command hint
    if lower.chars().any(|c| c.is_ascii_digit())
        && lower.chars().any(|c| ['+', '-', '*', '/', '^', '('].contains(&c))
    {
        if let Ok(ans) = commands_engine::evaluate_math_expression(&lower).await {
            traces.push(ActionExecutionTrace { tool: "scientific_math".into(), summary: format!("= {}", ans), status: "ok".into() });
            return simple_turn(format!("That evaluates to **{}**, sir.", ans), traces);
        }
    }

    simple_turn(
        format!(
            "I registered `\"{}\"` locally, sir. Add your **Gemini API key** in Settings (Cmd+,) for full AI voice reasoning, or speak any built-in command right away: \"Search for an image of a fusion reactor\", \"Tell me about Quantum computing\", \"Capture my screen\", or \"Tile window left\".",
            prompt.trim()
        ),
        traces,
    )
}

fn simple_turn(reply: String, traces: Vec<ActionExecutionTrace>) -> AssistantTurnResult {
    AssistantTurnResult {
        reply,
        transcript: None,
        mode_used: "Stark Tactical Core".into(),
        asked_for_image: false,
        notification_sent: false,
        images: Vec::new(),
        embeds: Vec::new(),
        elapsed_ms: 0,
        screen_capture_data_url: None,
        files_found: Vec::new(),
        traces,
    }
}

fn extract_first_number(s: &str) -> Option<u32> {
    let mut digits = String::new();
    for ch in s.chars() {
        if ch.is_ascii_digit() {
            digits.push(ch);
        } else if !digits.is_empty() {
            break;
        }
    }
    digits.parse().ok()
}

fn title_case(s: &str) -> String {
    s.split_whitespace()
        .map(|w| {
            let mut chars = w.chars();
            match chars.next() {
                None => String::new(),
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
