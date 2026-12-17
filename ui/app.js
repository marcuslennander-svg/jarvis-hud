import { PaperBubbleShaders } from "./paper-shaders.js";
import { VoiceEngine, AiSpeechPlayer } from "./voice.js";

const tauriCore = window.__TAURI__?.core;
const tauriEvent = window.__TAURI__?.event;

async function invoke(cmd, args = {}) {
  if (!tauriCore) return null;
  return tauriCore.invoke(cmd, args);
}

// ==================== CHECK FOR HOLOGRAPHIC OVERLAY MODE (?overlay=1) ====================
const urlParams = new URLSearchParams(window.location.search);
if (urlParams.get("overlay") === "1") {
  document.getElementById("widget-stage").classList.add("hidden");
  const overlayEl = document.getElementById("hologram-overlay");
  const labelEl = document.getElementById("reticle-label");
  overlayEl.classList.remove("hidden");
  labelEl.textContent = urlParams.get("label") || "TARGET LOCK";

  if (tauriEvent) {
    tauriEvent.listen("jarvis://overlay-update", (ev) => {
      if (ev.payload) labelEl.textContent = String(ev.payload);
    });
  }
} else {
  initVoiceOnlySkydiveWidget();
}

function initVoiceOnlySkydiveWidget() {
  const isWindows = /Win/i.test(navigator.userAgent || navigator.platform || "");

  // DOM References
  const widgetStage = document.getElementById("widget-stage");
  const glassBubble = document.getElementById("glass-bubble");
  const orbButton = document.getElementById("orb-button");
  const statusDot = document.getElementById("status-dot");
  const statusText = document.getElementById("status-text");
  const headerHint = document.getElementById("header-hint");
  const escHint = document.getElementById("esc-hint");

  // Official Paper Shaders controller (GrainGradient corners <-> Heatmap diamond)
  const shaders = new PaperBubbleShaders({
    orbButton,
    glassBubble,
    orbGrainEl: document.getElementById("orb-grain-layer"),
    orbHeatEl: document.getElementById("orb-heat-layer"),
    bubbleGrainEl: document.getElementById("bubble-grain-layer"),
    bubbleHeatEl: document.getElementById("bubble-heat-layer"),
  });

  const userVoiceSection = document.getElementById("user-voice-section");
  const userWaveCanvas = document.getElementById("user-wave-canvas");
  const userTranscriptLive = document.getElementById("user-transcript-live");

  const thinkingSection = document.getElementById("thinking-section");
  const thinkingQuote = document.getElementById("thinking-quote");

  const answerSection = document.getElementById("answer-section");
  const spokenCaption = document.getElementById("spoken-caption");
  const notifSentPill = document.getElementById("notif-sent-pill");
  const answerTextEl = document.getElementById("answer-text");
  const imageGridWrap = document.getElementById("image-grid-wrap");
  const imageGrid = document.getElementById("image-grid");
  const embedsStack = document.getElementById("embeds-stack");
  const screenCard = document.getElementById("screen-card");
  const screenCardImg = document.getElementById("screen-card-img");
  const filesStack = document.getElementById("files-stack");

  const aiWaveWrap = document.getElementById("ai-wave-wrap");
  const aiWaveCanvas = document.getElementById("ai-wave-canvas");

  const drawerCommands = document.getElementById("drawer-commands");
  const drawerSettings = document.getElementById("drawer-settings");
  const geminiSetupStrip = document.getElementById("gemini-setup-strip");

  const retractBarTrack = document.getElementById("retract-bar-track");
  const retractBarFill = document.getElementById("retract-bar-fill");
  const btnMicToggle = document.getElementById("btn-mic-toggle");
  const btnAttachScreen = document.getElementById("btn-attach-screen");
  const btnStop = document.getElementById("btn-stop");

  // Runtime State
  let widgetState = "hidden"; // "hidden" | "listening" | "thinking" | "speaking" | "result"
  let activeDrawer = null; // null | "commands" | "settings"
  let attachScreenNext = false;
  let settingsCache = null;
  let currentImages = [];
  let lastImageQuery = "";
  let activeLightboxImage = null;
  let lastEscTime = 0;
  let isHoveringBubble = false;
  let hasActiveEmbed = false;
  let orbPointerDown = null;
  let retractTimer = null;
  let retractAnim = null;
  let boundsTimer = null;
  let lastBounds = { w: 0, h: 0 };
  let toastTimer = null;

  // ==================== ORGANIC VOICE WAVE & AI RESONANCE WAVE RENDERERS ====================
  function drawOrganicWave(canvas, level, bands, palette) {
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const cssW = canvas.clientWidth || 368;
    const cssH = canvas.clientHeight || 48;
    if (canvas.width !== Math.round(cssW * dpr) || canvas.height !== Math.round(cssH * dpr)) {
      canvas.width = Math.round(cssW * dpr);
      canvas.height = Math.round(cssH * dpr);
    }

    ctx.save();
    ctx.scale(dpr, dpr);
    ctx.clearRect(0, 0, cssW, cssH);

    const midY = cssH / 2;
    const now = performance.now() / 1000;
    const ampBase = Math.max(0.09, level);

    palette.forEach((ribbon, rIdx) => {
      ctx.beginPath();
      const steps = 52;
      for (let i = 0; i <= steps; i++) {
        const u = i / steps;
        const x = u * cssW;
        const env = Math.sin(u * Math.PI);
        const bandIdx = Math.min(bands.length - 1, Math.floor(u * bands.length));
        const bandEnergy = bands[bandIdx] || 0;
        const freq = 2.6 + rIdx * 1.15;
        const phase = now * (4.4 + rIdx * 1.3) + rIdx * 1.7;
        const yOffset =
          Math.sin(u * Math.PI * freq + phase) *
          env *
          midY *
          (0.28 + ampBase * 0.66 + bandEnergy * 0.36) *
          ribbon.scale;
        const y = midY + yOffset;
        if (i === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.strokeStyle = ribbon.color;
      ctx.lineWidth = ribbon.width;
      ctx.lineCap = "round";
      ctx.stroke();
    });

    ctx.restore();
  }

  const userWavePalette = [
    { color: "rgba(0, 191, 255, 0.96)", width: 2.2, scale: 1.0 },
    { color: "rgba(235, 168, 255, 0.84)", width: 1.6, scale: -0.78 },
    { color: "rgba(115, 0, 255, 0.72)", width: 1.4, scale: 0.56 },
  ];

  const aiWavePalette = [
    { color: "rgba(235, 168, 255, 0.94)", width: 2.0, scale: 1.0 },
    { color: "rgba(0, 191, 255, 0.82)", width: 1.5, scale: -0.72 },
  ];

  // ==================== WINDOW AUTO-SIZING & TOP-EDGE SLIDE ANIMATION ====================
  function syncWindowBounds(recenter = false) {
    if (widgetState === "hidden" || widgetStage.classList.contains("stage-retracting")) return;
    if (boundsTimer) clearTimeout(boundsTimer);
    boundsTimer = setTimeout(async () => {
      if (widgetState === "hidden" || widgetStage.classList.contains("stage-retracting")) return;
      const targetW = 436;
      const measuredH = Math.ceil(widgetStage.getBoundingClientRect().height) + 6;
      const targetH = Math.max(150, Math.min(680, measuredH));
      if (!recenter && Math.abs(targetW - lastBounds.w) < 3 && Math.abs(targetH - lastBounds.h) < 4) {
        return;
      }
      lastBounds = { w: targetW, h: targetH };
      await invoke("set_bubble_bounds", { width: targetW, height: targetH, recenter });
    }, 40);
  }

  const resizeObserver = new ResizeObserver(() => syncWindowBounds(false));
  resizeObserver.observe(widgetStage);

  function setShadersState(stateName, audio = 0) {
    shaders.setVisualState(stateName);
    shaders.setAudioLevel(audio);
  }

  function summonWidget({ startListening = true, pttMode = false } = {}) {
    cancelAutoRetract();
    shaders.resume();

    widgetStage.classList.remove("stage-retracting");
    widgetStage.classList.remove("stage-entering");

    if (startListening) {
      beginListening({ pttMode });
    }
    syncWindowBounds(true);
  }

  function retractWidget() {
    if (widgetState === "hidden") return;
    cancelAutoRetract();
    voice.cancel();
    aiPlayer.stop();
    widgetState = "hidden";
    widgetStage.classList.add("stage-retracting");

    setTimeout(async () => {
      if (widgetState !== "hidden") return;
      shaders.pause();
      await invoke("hide_widget");
      if (settingsCache?.wake_word_enabled && settingsCache?.assistant_name) {
        voice.startWebWakeListener(settingsCache.assistant_name, handleWakeWord);
      }
    }, 380);
  }

  function cancelAutoRetract() {
    if (retractTimer) {
      clearTimeout(retractTimer);
      retractTimer = null;
    }
    if (retractAnim) {
      retractAnim.cancel();
      retractAnim = null;
    }
    retractBarTrack.classList.add("hidden");
  }

  function scheduleAutoRetract(overrideSecs = null) {
    cancelAutoRetract();
    if (
      widgetState === "hidden" ||
      widgetState === "listening" ||
      widgetState === "thinking" ||
      widgetState === "speaking" ||
      activeDrawer !== null ||
      isHoveringBubble ||
      hasActiveEmbed ||
      !document.getElementById("modal-lightbox").classList.contains("hidden")
    ) {
      return;
    }

    const baseSecs = Number(settingsCache?.auto_retract_secs ?? 5);
    if (baseSecs <= 0) return;

    const secs =
      overrideSecs ??
      (currentImages.length > 0 || !embedsStack.classList.contains("hidden")
        ? Math.max(baseSecs, 10)
        : baseSecs);

    retractBarTrack.classList.remove("hidden");
    retractAnim = retractBarFill.animate(
      [{ transform: "scaleX(1)" }, { transform: "scaleX(0)" }],
      { duration: secs * 1000, easing: "linear", fill: "forwards" }
    );
    retractTimer = setTimeout(() => {
      retractWidget();
    }, secs * 1000);
  }

  glassBubble.addEventListener("mouseenter", () => {
    isHoveringBubble = true;
    cancelAutoRetract();
  });

  glassBubble.addEventListener("mouseleave", () => {
    isHoveringBubble = false;
    if (widgetState === "result") {
      scheduleAutoRetract();
    }
  });

  // ==================== VOICE & AI SPEECH ENGINES ====================
  const aiPlayer = new AiSpeechPlayer({
    onStart: () => {
      widgetState = "speaking";
      cancelAutoRetract();
      glassBubble.classList.remove("state-listening", "state-thinking");
      glassBubble.classList.add("ai-speaking");
      statusDot.className = "status-dot speaking";
      statusText.textContent = `${settingsCache?.assistant_name || "Jarvis"} · Speaking`;
      aiWaveWrap.classList.remove("hidden");
      setShadersState("speaking", 0.25);
      syncWindowBounds(false);
    },
    onFrame: (level, bands) => {
      glassBubble.style.setProperty("--ai-level", level.toFixed(3));
      shaders.setAudioLevel(level);
      drawOrganicWave(aiWaveCanvas, level, bands, aiWavePalette);
    },
    onEnd: () => {
      glassBubble.classList.remove("ai-speaking");
      glassBubble.style.setProperty("--ai-level", "0");
      aiWaveWrap.classList.add("hidden");
      if (widgetState === "speaking") {
        widgetState = "result";
        statusDot.className = "status-dot";
        const name = settingsCache?.assistant_name || "Jarvis";
        statusText.textContent = `${name} · Ready`;
        setShadersState("result", 0);
        setTimeout(() => {
          if (widgetState === "result") setShadersState("idle", 0);
        }, 1200);
        scheduleAutoRetract();
      }
      syncWindowBounds(false);
    },
  });

  const voice = new VoiceEngine({
    onTranscript: (text) => {
      submitVoiceTranscript(text);
    },
    onInterim: (text) => {
      userTranscriptLive.textContent = text;
      syncWindowBounds(false);
    },
    onAudioCaptured: (wavBase64) => {
      submitVoiceAudio(wavBase64);
    },
    onNoSpeech: () => {
      if (widgetState === "listening") {
        if (answerSection.classList.contains("hidden")) {
          retractWidget();
        } else {
          widgetState = "result";
          userVoiceSection.classList.add("hidden");
          glassBubble.classList.remove("state-listening");
          statusDot.className = "status-dot";
          statusText.textContent = `${settingsCache?.assistant_name || "Jarvis"} · Ready`;
          setShadersState("idle", 0);
          scheduleAutoRetract(3);
        }
      }
    },
    onAudioFrame: (level, bands) => {
      shaders.setAudioLevel(level);
      if (widgetState === "listening") {
        drawOrganicWave(userWaveCanvas, level, bands, userWavePalette);
      }
    },
    onStateChange: (listening, label) => {
      btnMicToggle.classList.toggle("active", listening);
      if (listening) {
        statusDot.className = "status-dot listening";
        statusText.textContent = label;
      }
    },
  });

  async function beginListening({ pttMode = false } = {}) {
    aiPlayer.stop();
    cancelAutoRetract();
    if (activeDrawer) openDrawer(null);

    widgetState = "listening";
    glassBubble.classList.remove("state-thinking", "ai-speaking");
    glassBubble.classList.add("state-listening");
    thinkingSection.classList.add("hidden");
    userVoiceSection.classList.remove("hidden");
    userTranscriptLive.textContent = pttMode
      ? "Hold key and speak..."
      : "Speak naturally...";
    escHint.classList.remove("hidden");
    headerHint.classList.add("hidden");
    btnStop.classList.remove("hidden");
    statusDot.className = "status-dot listening";
    statusText.textContent = pttMode ? "Hold-to-Talk" : "Listening";
    setShadersState("listening", 0.14);
    syncWindowBounds(false);

    const ok = await voice.startCapture({ pttMode });
    if (!ok && widgetState === "listening") {
      userTranscriptLive.textContent =
        "Microphone access needed in System Settings.";
      scheduleAutoRetract(6);
    }
  }

  function enterThinkingState(previewLabel) {
    widgetState = "thinking";
    cancelAutoRetract();
    userVoiceSection.classList.add("hidden");
    thinkingSection.classList.remove("hidden");
    thinkingQuote.textContent = previewLabel ? `"${previewLabel}"` : "Analyzing voice command...";
    glassBubble.classList.remove("state-listening", "ai-speaking");
    glassBubble.classList.add("state-thinking");
    statusDot.className = "status-dot thinking";
    statusText.textContent = "Thinking · Heatmap";
    escHint.classList.remove("hidden");
    headerHint.classList.add("hidden");
    btnStop.classList.remove("hidden");
    setShadersState("thinking", 0);
    syncWindowBounds(false);
  }

  async function submitVoiceTranscript(text) {
    if (/image|picture|photo|bild|bilder/i.test(text)) {
      lastImageQuery = text;
    }
    enterThinkingState(text);
    const useScreen = attachScreenNext;
    attachScreenNext = false;
    btnAttachScreen.classList.remove("active");

    try {
      const res = await invoke("process_command", {
        prompt: text,
        attachScreen: useScreen,
      });
      if (res) await presentAssistantTurn(res);
    } catch (err) {
      await presentFallbackError(String(err));
    }
  }

  async function submitVoiceAudio(wavBase64) {
    enterThinkingState("Transcribing speech...");
    const useScreen = attachScreenNext;
    attachScreenNext = false;
    btnAttachScreen.classList.remove("active");

    try {
      const res = await invoke("process_voice_audio", {
        audioWavBase64: wavBase64,
        attachScreen: useScreen,
      });
      if (res) await presentAssistantTurn(res);
    } catch (err) {
      await presentFallbackError(String(err));
    }
  }

  async function presentFallbackError(msg) {
    thinkingSection.classList.add("hidden");
    glassBubble.classList.remove("state-thinking");
    btnStop.classList.add("hidden");
    escHint.classList.add("hidden");
    headerHint.classList.remove("hidden");
    widgetState = "result";
    answerSection.classList.remove("hidden");
    answerTextEl.textContent = msg;
    statusDot.className = "status-dot";
    statusText.textContent = "Notice";
    setShadersState("idle", 0);
    scheduleAutoRetract(6);
  }

  async function presentAssistantTurn(res) {
    thinkingSection.classList.add("hidden");
    glassBubble.classList.remove("state-thinking");
    btnStop.classList.add("hidden");
    escHint.classList.add("hidden");
    headerHint.classList.remove("hidden");
    answerSection.classList.remove("hidden");

    const secs = res.elapsed_ms ? `${(res.elapsed_ms / 1000).toFixed(1)}s` : "fast";
    const imgCount = res.images?.length || 0;
    const embCount = res.embeds?.length || 0;

    if (res.transcript) {
      spokenCaption.textContent = `"${res.transcript}"`;
      spokenCaption.classList.remove("hidden");
    } else {
      spokenCaption.classList.add("hidden");
    }

    notifSentPill.classList.toggle("hidden", !res.notification_sent);
    answerTextEl.innerHTML = formatRichText(res.reply || "");
    answerTextEl.querySelectorAll("[data-open-url]").forEach((a) => {
      a.addEventListener("click", (e) => {
        e.preventDefault();
        invoke("open_external", { target: a.dataset.openUrl });
      });
    });

    // 1. 3-Column Image Grid
    currentImages = res.images || [];
    imageGrid.innerHTML = "";
    if (currentImages.length > 0) {
      imageGridWrap.classList.remove("hidden");
      currentImages.slice(0, 6).forEach((imgObj) => {
        const slot = document.createElement("div");
        slot.className = "img-slot";
        const im = document.createElement("img");
        im.src = imgObj.thumbnail_url || imgObj.image_url;
        im.alt = imgObj.title;
        im.loading = "lazy";
        slot.appendChild(im);
        slot.addEventListener("click", () => openLightbox(imgObj));
        imageGrid.appendChild(slot);
      });
    } else {
      imageGridWrap.classList.add("hidden");
    }

    // 2. Rich Link Previews & Inline Embeds
    hasActiveEmbed = false;
    const embeds = res.embeds || [];
    embedsStack.innerHTML = "";
    if (embeds.length > 0) {
      embedsStack.classList.remove("hidden");
      embeds.forEach((emb) => renderEmbedCard(emb));
    } else {
      embedsStack.classList.add("hidden");
    }

    // 3. Screen Capture Preview
    if (res.screen_capture_data_url) {
      screenCardImg.src = res.screen_capture_data_url;
      screenCard.classList.remove("hidden");
    } else {
      screenCard.classList.add("hidden");
    }

    // 4. Local Files
    const files = res.files_found || [];
    filesStack.innerHTML = "";
    if (files.length > 0) {
      filesStack.classList.remove("hidden");
      files.slice(0, 6).forEach((fullPath) => {
        const row = document.createElement("div");
        row.className = "file-row";
        const nameEl = document.createElement("span");
        nameEl.className = "file-name";
        nameEl.textContent = fullPath.split(/[/\\]/).pop() || fullPath;
        nameEl.title = fullPath;

        const btns = document.createElement("div");
        btns.className = "file-btns";
        const pv = document.createElement("button");
        pv.className = "a-chip";
        pv.textContent = "Preview";
        pv.addEventListener("click", () => invoke("quicklook_path", { path: fullPath }));

        const rev = document.createElement("button");
        rev.className = "a-chip";
        rev.textContent = isWindows ? "Explorer" : "Finder";
        rev.addEventListener("click", () => invoke("reveal_in_finder", { path: fullPath }));

        btns.append(pv, rev);
        row.append(nameEl, btns);
        filesStack.appendChild(row);
      });
    } else {
      filesStack.classList.add("hidden");
    }

    answerSection.scrollTop = 0;

    const name = settingsCache?.assistant_name || "Jarvis";
    if (imgCount > 0) {
      statusText.textContent = `${name} · ${imgCount} images · ${secs}`;
    } else if (embCount > 0) {
      statusText.textContent = `${name} · ${embCount} source${embCount > 1 ? "s" : ""} · ${secs}`;
    } else {
      statusText.textContent = `${name} · ${secs}`;
    }

    if (settingsCache?.voice_enabled !== false && res.reply) {
      try {
        const wavB64 = await invoke("synthesize_speech_wav", { text: res.reply });
        if (wavB64 && wavB64.length > 44) {
          await aiPlayer.playWavBase64(wavB64);
          return;
        }
      } catch (_) {}
    }

    widgetState = "result";
    statusDot.className = "status-dot";
    setShadersState("result", 0);
    setTimeout(() => {
      if (widgetState === "result") setShadersState("idle", 0);
    }, 1200);
    scheduleAutoRetract();
    syncWindowBounds(false);
  }

  function renderEmbedCard(emb) {
    if (emb.embed_kind === "youtube" && emb.embed_url) {
      const box = document.createElement("div");
      box.className = "embed-video-card";

      const poster = document.createElement("img");
      poster.className = "embed-video-poster";
      poster.src = emb.image_url || "";
      poster.alt = emb.title;

      const playCircle = document.createElement("div");
      playCircle.className = "embed-play-circle";
      playCircle.innerHTML = `<svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor"><polygon points="6,4 20,12 6,20"/></svg>`;

      const cap = document.createElement("div");
      cap.className = "embed-video-caption";
      cap.textContent = `${emb.title} · youtube.com`;

      box.append(poster, playCircle, cap);
      box.addEventListener("click", () => {
        if (!emb.embed_url.startsWith("https://www.youtube-nocookie.com/embed/")) return;
        hasActiveEmbed = true;
        cancelAutoRetract();
        box.innerHTML = "";
        const iframe = document.createElement("iframe");
        iframe.className = "embed-iframe";
        iframe.src = emb.embed_url;
        iframe.allow = "autoplay; encrypted-media; picture-in-picture";
        iframe.allowFullscreen = true;
        box.appendChild(iframe);
      });
      embedsStack.appendChild(box);
      return;
    }

    if (
      emb.embed_kind === "spotify" &&
      emb.embed_url &&
      emb.embed_url.startsWith("https://open.spotify.com/embed/")
    ) {
      const wrap = document.createElement("div");
      wrap.className = "spotify-embed-box";
      const iframe = document.createElement("iframe");
      iframe.className = "embed-iframe";
      iframe.src = emb.embed_url;
      iframe.allow = "autoplay; clipboard-write; encrypted-media; fullscreen; picture-in-picture";
      wrap.appendChild(iframe);
      embedsStack.appendChild(wrap);
      return;
    }

    const card = document.createElement("button");
    card.type = "button";
    card.className = "link-preview-card";

    const thumb = document.createElement("div");
    thumb.className = "link-og-thumb";
    if (emb.image_url) {
      const img = document.createElement("img");
      img.src = emb.image_url;
      img.alt = emb.title;
      img.onerror = () => {
        thumb.textContent = (emb.domain || "WEB").slice(0, 2).toUpperCase();
      };
      thumb.appendChild(img);
    } else {
      thumb.textContent = (emb.domain || "WEB").slice(0, 2).toUpperCase();
    }

    const meta = document.createElement("div");
    meta.className = "link-meta";
    const t = document.createElement("div");
    t.className = "link-title";
    t.textContent = emb.title || emb.domain;
    const d = document.createElement("div");
    d.className = "link-desc";
    d.textContent = emb.description || emb.url;
    const dom = document.createElement("div");
    dom.className = "link-domain";
    dom.textContent = emb.domain;

    meta.append(t, d, dom);
    card.append(thumb, meta);
    card.addEventListener("click", () => invoke("open_external", { target: emb.url }));
    embedsStack.appendChild(card);
  }

  // ==================== BUTTONS, DRAWERS & LIGHTBOX ====================
  orbButton.addEventListener("pointerdown", (e) => {
    orbPointerDown = { x: e.clientX, y: e.clientY };
  });
  orbButton.addEventListener("click", (e) => {
    if (orbPointerDown && Math.hypot(e.clientX - orbPointerDown.x, e.clientY - orbPointerDown.y) > 6) {
      return;
    }
    if (widgetState === "listening") {
      voice.commitNow();
    } else {
      summonWidget({ startListening: true, pttMode: false });
    }
  });

  btnMicToggle.addEventListener("click", () => {
    if (widgetState === "listening") {
      voice.commitNow();
    } else {
      summonWidget({ startListening: true, pttMode: false });
    }
  });

  btnAttachScreen.addEventListener("click", () => {
    attachScreenNext = !attachScreenNext;
    btnAttachScreen.classList.toggle("active", attachScreenNext);
    showToast(attachScreenNext ? "Screen capture attached for next command" : "Screen capture detached");
  });

  document.getElementById("btn-retract").addEventListener("click", retractWidget);

  function openDrawer(name) {
    activeDrawer = activeDrawer === name ? null : name;
    drawerCommands.classList.toggle("hidden", activeDrawer !== "commands");
    drawerSettings.classList.toggle("hidden", activeDrawer !== "settings");
    document.getElementById("btn-commands").classList.toggle("active", activeDrawer === "commands");
    document.getElementById("btn-settings").classList.toggle("active", activeDrawer === "settings");

    if (activeDrawer) {
      cancelAutoRetract();
      if (activeDrawer === "settings") {
        loadSettings().then(() => setTimeout(() => document.getElementById("set-assistant-name").focus(), 40));
      }
    } else if (widgetState === "result") {
      scheduleAutoRetract();
    }
    syncWindowBounds(false);
  }

  document.getElementById("btn-commands").addEventListener("click", () => openDrawer("commands"));
  document.getElementById("btn-close-commands").addEventListener("click", () => openDrawer(null));
  document.getElementById("btn-settings").addEventListener("click", () => openDrawer("settings"));
  document.getElementById("btn-close-settings").addEventListener("click", () => openDrawer(null));
  document.getElementById("btn-quick-gemini").addEventListener("click", () => openDrawer("settings"));

  // Image Grid Chips
  document.getElementById("chip-save-top").addEventListener("click", async () => {
    const top = currentImages[0];
    if (!top) return;
    const saved = await invoke("save_recon_image", { imageUrl: top.image_url, title: top.title });
    showToast(saved ? `Saved to ${saved}` : "Saved to Downloads");
  });

  document.getElementById("chip-open-src").addEventListener("click", () => {
    const top = currentImages[0];
    if (top) invoke("open_external", { target: top.source_url || top.image_url });
  });

  document.getElementById("chip-more-like").addEventListener("click", () => {
    const topic = currentImages[0]?.title || lastImageQuery || "space nebula";
    submitVoiceTranscript(`Search for images of ${topic}`);
  });

  // Lightbox
  const lightboxModal = document.getElementById("modal-lightbox");
  function openLightbox(imgObj) {
    cancelAutoRetract();
    activeLightboxImage = imgObj;
    document.getElementById("lb-title").textContent = imgObj.title;
    document.getElementById("lb-img").src = imgObj.image_url;
    const dims = imgObj.width && imgObj.height ? ` · ${imgObj.width}x${imgObj.height}` : "";
    document.getElementById("lb-meta").textContent = `${imgObj.provider}${dims}`;
    lightboxModal.classList.remove("hidden");
  }

  screenCard.addEventListener("click", () => {
    if (!screenCardImg.src) return;
    openLightbox({
      title: "Live Workspace Capture",
      image_url: screenCardImg.src,
      source_url: "",
      provider: "Skydive Vision",
    });
  });

  document.getElementById("lb-close").addEventListener("click", () => {
    lightboxModal.classList.add("hidden");
    scheduleAutoRetract();
  });
  document.getElementById("lb-save").addEventListener("click", async () => {
    if (!activeLightboxImage) return;
    const saved = await invoke("save_recon_image", {
      imageUrl: activeLightboxImage.image_url,
      title: activeLightboxImage.title,
    });
    showToast(saved ? `Saved: ${saved}` : "Saved to Downloads");
  });
  document.getElementById("lb-open-src").addEventListener("click", () => {
    if (activeLightboxImage?.source_url) {
      invoke("open_external", { target: activeLightboxImage.source_url });
    }
  });

  // ==================== EMERGENCY STOP & SHORTCUTS ====================
  async function triggerEmergencyStop() {
    voice.cancel();
    aiPlayer.stop();
    await invoke("stop_active_task");
    thinkingSection.classList.add("hidden");
    userVoiceSection.classList.add("hidden");
    glassBubble.classList.remove("state-listening", "state-thinking", "ai-speaking");
    btnStop.classList.add("hidden");
    escHint.classList.add("hidden");
    headerHint.classList.remove("hidden");
    widgetState = "result";
    statusDot.className = "status-dot";
    statusText.textContent = "Halted";
    setShadersState("idle", 0);
    scheduleAutoRetract(3);
  }

  btnStop.addEventListener("click", triggerEmergencyStop);

  window.addEventListener("keydown", (e) => {
    if ((e.metaKey || e.ctrlKey) && e.key === ",") {
      e.preventDefault();
      if (widgetState === "hidden") summonWidget({ startListening: false });
      openDrawer("settings");
      return;
    }

    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
      e.preventDefault();
      if (widgetState === "hidden") summonWidget({ startListening: false });
      openDrawer("commands");
      return;
    }

    if (e.key === "Escape") {
      if (!lightboxModal.classList.contains("hidden")) {
        lightboxModal.classList.add("hidden");
        scheduleAutoRetract();
        return;
      }
      const now = Date.now();
      if (widgetState === "listening" || widgetState === "thinking" || widgetState === "speaking") {
        if (now - lastEscTime < 900) {
          e.preventDefault();
          triggerEmergencyStop();
          lastEscTime = 0;
          return;
        }
        lastEscTime = now;
        return;
      }
      if (activeDrawer) {
        openDrawer(null);
        return;
      }
      retractWidget();
    }
  });

  // ==================== VOICE COMMANDS CATALOG ====================
  async function loadCommandCatalog() {
    const items = await invoke("get_command_catalog");
    if (!items) return;
    const listEl = document.getElementById("cmd-catalog-list");
    listEl.innerHTML = "";
    items.slice(0, 36).forEach((item) => {
      const row = document.createElement("div");
      row.className = "cmd-row";
      const name = settingsCache?.assistant_name || "Jarvis";
      row.innerHTML = `
        <div class="cmd-row-top">
          <span class="cmd-row-title">${escapeHtml(item.title)}</span>
        </div>
        <div class="cmd-row-say">"Hej ${escapeHtml(name)}, ${escapeHtml(item.prompt)}"</div>
      `;
      row.addEventListener("click", () => {
        openDrawer(null);
        submitVoiceTranscript(item.prompt);
      });
      listEl.appendChild(row);
    });
  }

  // ==================== SETTINGS ====================
  async function loadSettings() {
    const s = await invoke("get_settings");
    if (!s) return;
    settingsCache = s;

    const name = (s.assistant_name || "Jarvis").trim();
    const pttLabel = formatPttLabel(s.ptt_key);
    document.title = name;
    headerHint.textContent = `Hej ${name} · ${pttLabel}`;
    document.getElementById("activation-summary").textContent = `Hej ${name} · Hold ${pttLabel}`;

    const hasKey = Boolean(s.api_key && s.api_key.trim().length > 0);
    geminiSetupStrip.classList.toggle("hidden", hasKey);

    document.getElementById("set-assistant-name").value = name;
    document.getElementById("set-ptt-key").value = s.ptt_key || "right_shift";
    document.getElementById("set-apikey").value = s.api_key || "";
    document.getElementById("set-model").value = s.model || "gemini-3.5-flash-lite";
    document.getElementById("set-retract-secs").value = String(s.auto_retract_secs ?? 5);
    document.getElementById("set-wake-on").checked = s.wake_word_enabled !== false;
    document.getElementById("set-voice-on").checked = s.voice_enabled !== false;
    document.getElementById("set-img-notif").checked = s.image_notifications !== false;
    document.getElementById("set-aot").checked = s.always_on_top !== false;
  }

  document.getElementById("settings-form").addEventListener("submit", async (e) => {
    e.preventDefault();
    const updated = {
      provider: settingsCache?.provider || "gemini",
      api_key: document.getElementById("set-apikey").value.trim(),
      model: document.getElementById("set-model").value.trim() || "gemini-3.5-flash-lite",
      ollama_url: settingsCache?.ollama_url || "http://127.0.0.1:11434",
      voice_enabled: document.getElementById("set-voice-on").checked,
      voice_name: settingsCache?.voice_name || (isWindows ? "George" : "Daniel"),
      speech_rate: settingsCache?.speech_rate || 192,
      always_on_top: document.getElementById("set-aot").checked,
      image_notifications: document.getElementById("set-img-notif").checked,
      allow_shell_commands: settingsCache?.allow_shell_commands ?? true,
      widget_mode: "orb",
      assistant_name: document.getElementById("set-assistant-name").value.trim() || "Jarvis",
      wake_word_enabled: document.getElementById("set-wake-on").checked,
      ptt_key: document.getElementById("set-ptt-key").value,
      auto_retract_secs: parseInt(document.getElementById("set-retract-secs").value, 10) || 0,
    };
    await invoke("update_settings", { settings: updated });
    await loadSettings();
    await loadCommandCatalog();
    openDrawer(null);
    showToast(`Saved · Say "Hej ${updated.assistant_name}" or hold ${formatPttLabel(updated.ptt_key)}`);
  });

  // ==================== WAKE WORD & GLOBAL HOLD-TO-TALK EVENTS ====================
  function handleWakeWord(trailingCommand) {
    if (trailingCommand && trailingCommand.trim().length > 1) {
      summonWidget({ startListening: false });
      submitVoiceTranscript(trailingCommand.trim());
    } else {
      summonWidget({ startListening: true, pttMode: false });
    }
  }

  if (tauriEvent) {
    tauriEvent.listen("jarvis://ptt-start", () => {
      summonWidget({ startListening: true, pttMode: true });
    });

    tauriEvent.listen("jarvis://ptt-release", () => {
      if (widgetState === "listening") {
        voice.commitNow();
      }
    });

    tauriEvent.listen("jarvis://wake-triggered", (ev) => {
      const cmd = ev.payload?.command || "";
      handleWakeWord(cmd);
    });

    tauriEvent.listen("jarvis://summon-voice", () => {
      summonWidget({ startListening: true, pttMode: false });
    });

    tauriEvent.listen("jarvis://retract-or-listen", () => {
      if (widgetState === "listening") {
        voice.commitNow();
      } else if (widgetState === "result") {
        retractWidget();
      } else {
        summonWidget({ startListening: true, pttMode: false });
      }
    });

    tauriEvent.listen("jarvis://open-settings", () => {
      summonWidget({ startListening: false });
      if (activeDrawer !== "settings") openDrawer("settings");
    });

    tauriEvent.listen("jarvis://open-commands", () => {
      summonWidget({ startListening: false });
      if (activeDrawer !== "commands") openDrawer("commands");
    });

    tauriEvent.listen("jarvis://task-stopped", () => {
      triggerEmergencyStop();
    });

    tauriEvent.listen("jarvis://notification", (ev) => {
      if (ev.payload?.body) showToast(ev.payload.body);
    });
  }

  function showToast(text) {
    const el = document.getElementById("bubble-toast");
    document.getElementById("toast-msg").textContent = text;
    el.classList.remove("hidden");
    if (toastTimer) clearTimeout(toastTimer);
    toastTimer = setTimeout(() => el.classList.add("hidden"), 4000);
    syncWindowBounds(false);
  }

  // Boot sequence: load settings, slide down smoothly, and begin listening automatically
  (async () => {
    await loadSettings();
    await loadCommandCatalog();
    requestAnimationFrame(() => {
      summonWidget({ startListening: true, pttMode: false });
    });
  })();
}

function formatPttLabel(code) {
  switch (code) {
    case "right_alt":
      return "Right Alt";
    case "right_meta":
      return "Right Cmd/Ctrl";
    case "disabled":
      return "Off";
    default:
      return "Right Shift";
  }
}

function escapeHtml(str) {
  return String(str)
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function formatRichText(raw) {
  let html = escapeHtml(raw);
  html = html.replace(/```([\s\S]*?)```/g, (_, code) => `<pre><code>${code.trim()}</code></pre>`);
  html = html.replace(/`([^`]+)`/g, "<code>$1</code>");
  html = html.replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>");
  html = html.replace(/\*([^*]+)\*/g, "<em>$1</em>");
  html = html.replace(/\[([^\]]+)\]\((https?:\/\/[^\s)]+)\)/g, (_, label, url) => {
    return `<a href="#" class="inline-link" data-open-url="${url}">${label}</a>`;
  });
  html = html.replace(/(^|[\s(>])(https?:\/\/[^\s<)"']+)/g, (m, prefix, url) => {
    return `${prefix}<a href="#" class="inline-link" data-open-url="${url}">${url}</a>`;
  });
  return html;
}
