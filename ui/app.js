import { ArcReactorRenderer } from "./arc-reactor.js";
import { VoiceController } from "./voice.js";

const tauriCore = window.__TAURI__?.core;
const tauriEvent = window.__TAURI__?.event;

async function invoke(cmd, args = {}) {
  if (!tauriCore) {
    console.warn("Tauri bridge unavailable:", cmd, args);
    return null;
  }
  return tauriCore.invoke(cmd, args);
}

// ==================== CHECK FOR HOLOGRAPHIC OVERLAY MODE (?overlay=1) ====================
const urlParams = new URLSearchParams(window.location.search);
if (urlParams.get("overlay") === "1") {
  document.getElementById("widget-root").classList.add("hidden");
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
  initSkydiveBubbleWidget();
}

function initSkydiveBubbleWidget() {
  const isWindows = /Win/i.test(navigator.userAgent || navigator.platform || "");
  const orb = new ArcReactorRenderer(document.getElementById("orb-canvas"));

  // Widget Elements
  const widgetRoot = document.getElementById("widget-root");
  const orbButton = document.getElementById("orb-button");
  const idlePill = document.getElementById("idle-pill");
  const idleShortcutLabel = document.getElementById("idle-shortcut-label");
  const glassBubble = document.getElementById("glass-bubble");
  const statusDot = document.getElementById("status-dot");
  const statusText = document.getElementById("status-text");
  const escHint = document.getElementById("esc-hint");

  const waveformSection = document.getElementById("waveform-section");
  const waveformBarsEl = document.getElementById("waveform-bars");
  const interimQuoteEl = document.getElementById("interim-quote");

  const answerSection = document.getElementById("answer-section");
  const notifSentPill = document.getElementById("notif-sent-pill");
  const answerTextEl = document.getElementById("answer-text");
  const imageGridWrap = document.getElementById("image-grid-wrap");
  const imageGrid = document.getElementById("image-grid");
  const embedsStack = document.getElementById("embeds-stack");
  const screenCard = document.getElementById("screen-card");
  const screenCardImg = document.getElementById("screen-card-img");
  const filesStack = document.getElementById("files-stack");
  const tracesStrip = document.getElementById("traces-strip");

  const drawerCommands = document.getElementById("drawer-commands");
  const drawerSettings = document.getElementById("drawer-settings");
  const drawerProtocol = document.getElementById("drawer-protocol");

  const bubbleForm = document.getElementById("bubble-form");
  const bubbleInput = document.getElementById("bubble-input");
  const btnMic = document.getElementById("btn-mic");
  const btnStop = document.getElementById("btn-stop");
  const btnAttachScreen = document.getElementById("btn-attach-screen");
  const btnVoiceTts = document.getElementById("btn-voice-tts");
  const geminiSetupStrip = document.getElementById("gemini-setup-strip");

  // Platform shortcut labels
  idleShortcutLabel.textContent = isWindows ? "Ctrl+Space" : "⌃ Space";

  // Build 20 gradient waveform bars matching Figma State 2
  const baseHeights = [6, 12, 20, 28, 18, 30, 22, 14, 26, 32, 20, 12, 24, 16, 8, 18, 28, 14, 10, 6];
  const waveBars = baseHeights.map((h) => {
    const bar = document.createElement("div");
    bar.className = "w-bar";
    bar.style.height = `${h}px`;
    waveformBarsEl.appendChild(bar);
    return { el: bar, base: h };
  });

  // State
  let uiMode = "bubble"; // "orb" | "bubble"
  let activeDrawer = null; // null | "commands" | "settings" | "protocol"
  let isBusy = false;
  let attachScreenNext = false;
  let settingsCache = null;
  let catalogItems = [];
  let selectedCategory = "All";
  let currentImages = [];
  let lastImageQuery = "";
  let activeLightboxImage = null;
  let lastEscTime = 0;
  let toastTimer = null;
  let orbPointerDown = null;
  let boundsTimer = null;
  let lastBounds = { w: 0, h: 0 };

  // ==================== WINDOW DYNAMIC AUTO-SIZING ====================
  function syncWindowBounds(recenter = false) {
    if (boundsTimer) clearTimeout(boundsTimer);
    boundsTimer = setTimeout(async () => {
      const targetW = uiMode === "orb" ? 230 : 426;
      const measuredH = Math.ceil(widgetRoot.getBoundingClientRect().height) + 8;
      const targetH = uiMode === "orb" ? Math.max(122, measuredH) : Math.max(160, Math.min(680, measuredH));
      if (!recenter && Math.abs(targetW - lastBounds.w) < 3 && Math.abs(targetH - lastBounds.h) < 4) {
        return;
      }
      lastBounds = { w: targetW, h: targetH };
      await invoke("set_bubble_bounds", {
        width: targetW,
        height: targetH,
        recenter,
      });
    }, 45);
  }

  const resizeObserver = new ResizeObserver(() => syncWindowBounds(false));
  resizeObserver.observe(widgetRoot);

  // ==================== STATE & MODE TRANSITIONS ====================
  function setStatus(dotKind, label, orbState, showEsc = false) {
    statusDot.className = `status-dot ${dotKind}`;
    statusText.textContent = label;
    orb.setState(orbState);
    escHint.classList.toggle("hidden", !showEsc);
  }

  function setMode(nextMode, recenter = false) {
    uiMode = nextMode;
    const isOrb = nextMode === "orb";
    idlePill.classList.toggle("hidden", !isOrb);
    glassBubble.classList.toggle("hidden", isOrb);
    if (!isOrb) {
      setTimeout(() => bubbleInput.focus(), 40);
    }
    syncWindowBounds(recenter);
  }

  function openDrawer(name) {
    activeDrawer = activeDrawer === name ? null : name;
    drawerCommands.classList.toggle("hidden", activeDrawer !== "commands");
    drawerSettings.classList.toggle("hidden", activeDrawer !== "settings");
    drawerProtocol.classList.toggle("hidden", activeDrawer !== "protocol");

    document.getElementById("btn-commands").classList.toggle("active", activeDrawer === "commands");
    document.getElementById("btn-settings").classList.toggle("active", activeDrawer === "settings");

    if (activeDrawer === "commands") {
      setTimeout(() => document.getElementById("cmd-search-input").focus(), 40);
    } else if (activeDrawer === "settings") {
      loadSettings().then(() => {
        setTimeout(() => document.getElementById("set-apikey").focus(), 40);
      });
    }
    syncWindowBounds(false);
  }

  // Distinguish orb drag vs click cleanly
  orbButton.addEventListener("pointerdown", (e) => {
    orbPointerDown = { x: e.clientX, y: e.clientY };
  });
  orbButton.addEventListener("click", (e) => {
    if (orbPointerDown) {
      const dist = Math.hypot(e.clientX - orbPointerDown.x, e.clientY - orbPointerDown.y);
      if (dist > 6) return;
    }
    setMode(uiMode === "orb" ? "bubble" : "orb", false);
  });

  idlePill.addEventListener("click", () => setMode("bubble", false));
  document.getElementById("btn-collapse-orb").addEventListener("click", () => setMode("orb", false));
  document.getElementById("btn-commands").addEventListener("click", () => openDrawer("commands"));
  document.getElementById("btn-close-commands").addEventListener("click", () => openDrawer(null));
  document.getElementById("btn-settings").addEventListener("click", () => openDrawer("settings"));
  document.getElementById("btn-close-settings").addEventListener("click", () => openDrawer(null));
  document.getElementById("btn-open-proto").addEventListener("click", () => openDrawer("protocol"));
  document.getElementById("btn-close-proto").addEventListener("click", () => openDrawer("commands"));
  document.getElementById("btn-quick-gemini").addEventListener("click", () => openDrawer("settings"));

  // ==================== VOICE INPUT & AUDIO-REACTIVE WAVEFORM ====================
  const voice = new VoiceController({
    onTranscript: (finalText) => {
      waveformSection.classList.add("hidden");
      bubbleInput.value = finalText;
      submitPrompt(finalText);
    },
    onInterim: (interim) => {
      interimQuoteEl.textContent = `“${interim}”`;
      bubbleInput.value = interim;
    },
    onStateChange: (listening, msg) => {
      btnMic.classList.toggle("active", listening);
      waveformSection.classList.toggle("hidden", !listening);
      if (listening) {
        if (uiMode === "orb") setMode("bubble", false);
        interimQuoteEl.textContent = "“Listening… speak your command”";
        setStatus("listening", "Listening…", "listening", true);
      } else if (!isBusy) {
        setStatus("ready", "J.A.R.V.I.S. · Ready", "idle", false);
        if (msg && msg.includes("Tip:")) {
          showToast(msg);
        }
      }
      syncWindowBounds(false);
    },
    onAudioLevel: (lvl) => {
      orb.setAudioLevel(lvl);
      const t = performance.now() / 180;
      waveBars.forEach((b, idx) => {
        const wave = Math.sin(t + idx * 0.55) * 0.5 + 0.5;
        const h = Math.max(5, Math.min(34, b.base * (0.45 + lvl * 1.45 * (0.6 + wave))));
        b.el.style.height = `${Math.round(h)}px`;
      });
    },
  });

  btnMic.addEventListener("click", () => voice.toggle());

  // ==================== SUBMITTING COMMANDS ====================
  btnAttachScreen.addEventListener("click", () => {
    attachScreenNext = !attachScreenNext;
    btnAttachScreen.classList.toggle("active", attachScreenNext);
    showToast(attachScreenNext ? "Screen capture attached to next query" : "Screen capture detached");
  });

  bubbleForm.addEventListener("submit", (e) => {
    e.preventDefault();
    const text = bubbleInput.value.trim();
    if (!text) return;
    bubbleInput.value = "";
    submitPrompt(text);
  });

  document.addEventListener("click", (e) => {
    const qp = e.target.closest("[data-quick-prompt]");
    if (qp) {
      submitPrompt(qp.dataset.quickPrompt);
    }
  });

  async function submitPrompt(promptText) {
    if (uiMode === "orb") setMode("bubble", false);
    if (activeDrawer) openDrawer(null);

    if (/image|picture|photo|schematic/i.test(promptText)) {
      lastImageQuery = promptText;
    }

    isBusy = true;
    btnStop.classList.remove("hidden");
    waveformSection.classList.add("hidden");
    setStatus("thinking", "Thinking…", "thinking", true);

    const useScreen = attachScreenNext;
    attachScreenNext = false;
    btnAttachScreen.classList.remove("active");

    try {
      const res = await invoke("process_command", {
        prompt: promptText,
        attachScreen: useScreen,
      });
      if (res) {
        renderAnswerTurn(res);
      }
    } catch (err) {
      renderAnswerTurn({
        reply: `Fault: ${String(err)}`,
        mode_used: "Fault Handler",
        images: [],
        embeds: [],
        files_found: [],
        traces: [],
        notification_sent: false,
        elapsed_ms: 0,
      });
    } finally {
      isBusy = false;
      btnStop.classList.add("hidden");
      syncWindowBounds(false);
    }
  }

  function renderAnswerTurn(res) {
    answerSection.classList.remove("hidden");

    const secs = res.elapsed_ms ? `${(res.elapsed_ms / 1000).toFixed(1)}s` : "fast";
    const imgCount = res.images?.length || 0;
    const embCount = res.embeds?.length || 0;

    if (imgCount > 0) {
      setStatus("ready", `Visual recon · ${imgCount} images · ${secs}`, "result", false);
    } else if (embCount > 0) {
      setStatus("thinking", `Answer · ${embCount} source${embCount > 1 ? "s" : ""} · ${secs}`, "result", false);
    } else {
      setStatus("ready", `${res.mode_used || "J.A.R.V.I.S."} · ${secs}`, "result", false);
    }

    setTimeout(() => {
      if (!isBusy && !voice.listening) orb.setState("idle");
    }, 2400);

    notifSentPill.classList.toggle("hidden", !res.notification_sent);
    answerTextEl.innerHTML = formatRichText(res.reply || "");

    // Wire inline clickable URLs inside answer text
    answerTextEl.querySelectorAll("[data-open-url]").forEach((a) => {
      a.addEventListener("click", (e) => {
        e.preventDefault();
        invoke("open_external", { target: a.dataset.openUrl });
      });
    });

    // 1. 3-Column Image Grid + Action Chips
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

    // 2. Rich Link Previews & YouTube/Spotify Embeds
    const embeds = res.embeds || [];
    embedsStack.innerHTML = "";
    if (embeds.length > 0) {
      embedsStack.classList.remove("hidden");
      embeds.forEach((emb) => renderEmbedCard(emb));
    } else {
      embedsStack.classList.add("hidden");
    }

    // 3. Live Captured Screen Card
    if (res.screen_capture_data_url) {
      screenCardImg.src = res.screen_capture_data_url;
      screenCard.classList.remove("hidden");
    } else {
      screenCard.classList.add("hidden");
    }

    // 4. Local Files Found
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
        pv.className = "h-btn";
        pv.textContent = "Preview";
        pv.addEventListener("click", () => invoke("quicklook_path", { path: fullPath }));

        const rev = document.createElement("button");
        rev.className = "h-btn";
        rev.textContent = isWindows ? "Explorer" : "Finder";
        rev.addEventListener("click", () => invoke("reveal_in_finder", { path: fullPath }));

        btns.append(pv, rev);
        row.append(nameEl, btns);
        filesStack.appendChild(row);
      });
    } else {
      filesStack.classList.add("hidden");
    }

    // 5. Compact Action Traces
    const traces = res.traces || [];
    tracesStrip.innerHTML = "";
    if (traces.length > 0) {
      tracesStrip.classList.remove("hidden");
      traces.slice(0, 4).forEach((tr) => {
        const pill = document.createElement("span");
        pill.className = "trace-pill";
        pill.textContent = `✓ ${tr.tool}: ${tr.summary}`;
        tracesStrip.appendChild(pill);
      });
    } else {
      tracesStrip.classList.add("hidden");
    }

    answerSection.scrollTop = 0;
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
      playCircle.textContent = "▶";

      const cap = document.createElement("div");
      cap.className = "embed-video-caption";
      cap.textContent = `${emb.title} · youtube.com`;

      box.append(poster, playCircle, cap);
      box.addEventListener("click", () => {
        // Only allow verified youtube-nocookie embed URL
        if (!emb.embed_url.startsWith("https://www.youtube-nocookie.com/embed/")) return;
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

    // Standard OG Article / Link Preview Card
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
        thumb.textContent = (emb.domain || "↗").slice(0, 2).toUpperCase();
      };
      thumb.appendChild(img);
    } else {
      thumb.textContent = (emb.domain || "↗").slice(0, 2).toUpperCase();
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

  // Image Grid Action Chips
  document.getElementById("chip-save-top").addEventListener("click", async () => {
    const top = currentImages[0];
    if (!top) return;
    const saved = await invoke("save_recon_image", {
      imageUrl: top.image_url,
      title: top.title,
    });
    showToast(saved ? `Saved to ${saved}` : "Saved top image to Downloads");
  });

  document.getElementById("chip-open-src").addEventListener("click", () => {
    const top = currentImages[0];
    if (!top) return;
    invoke("open_external", { target: top.source_url || top.image_url });
  });

  document.getElementById("chip-more-like").addEventListener("click", () => {
    const topic = currentImages[0]?.title || lastImageQuery || "space nebula";
    submitPrompt(`Search for images of ${topic}`);
  });

  // ==================== LIGHTBOX ====================
  const lightboxModal = document.getElementById("modal-lightbox");
  function openLightbox(imgObj) {
    activeLightboxImage = imgObj;
    document.getElementById("lb-title").textContent = imgObj.title;
    document.getElementById("lb-img").src = imgObj.image_url;
    const dims = imgObj.width && imgObj.height ? ` · ${imgObj.width}×${imgObj.height}` : "";
    document.getElementById("lb-meta").textContent = `${imgObj.provider}${dims}`;
    lightboxModal.classList.remove("hidden");
  }

  screenCard.addEventListener("click", () => {
    if (!screenCardImg.src) return;
    openLightbox({
      title: "Live Desktop Screen Capture",
      image_url: screenCardImg.src,
      source_url: "",
      provider: "Skydive Vision",
    });
  });

  document.getElementById("lb-close").addEventListener("click", () => lightboxModal.classList.add("hidden"));
  document.getElementById("lb-save").addEventListener("click", async () => {
    if (!activeLightboxImage) return;
    const saved = await invoke("save_recon_image", {
      imageUrl: activeLightboxImage.image_url,
      title: activeLightboxImage.title,
    });
    showToast(saved ? `Saved: ${saved}` : "Saved to Downloads");
  });
  document.getElementById("lb-open-src").addEventListener("click", () => {
    if (!activeLightboxImage?.source_url) return;
    invoke("open_external", { target: activeLightboxImage.source_url });
  });

  // ==================== EMERGENCY STOP & KEYBOARD SHORTCUTS ====================
  async function triggerEmergencyStop() {
    voice.stop();
    await invoke("stop_active_task");
    isBusy = false;
    btnStop.classList.add("hidden");
    waveformSection.classList.add("hidden");
    setStatus("ready", "Task halted · Esc×2", "idle", false);
    showToast("Halted active task & voice output");
  }

  btnStop.addEventListener("click", triggerEmergencyStop);

  window.addEventListener("keydown", (e) => {
    // Cmd+D / Ctrl+D: toggle Voice vs Typing
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "d") {
      e.preventDefault();
      if (!voice.listening) {
        voice.start();
      } else {
        voice.stop();
        bubbleInput.focus();
      }
    }

    // Cmd+K / Ctrl+K: toggle Endless Commands drawer
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
      e.preventDefault();
      if (uiMode === "orb") setMode("bubble", false);
      openDrawer("commands");
    }

    // Esc: close modal/drawer or collapse to orb; double-Esc within 900ms stops task
    if (e.key === "Escape") {
      if (!lightboxModal.classList.contains("hidden")) {
        lightboxModal.classList.add("hidden");
        return;
      }
      const now = Date.now();
      if (isBusy || voice.listening) {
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
      if (uiMode === "bubble") {
        setMode("orb", false);
      }
    }
  });

  // ==================== SKYDIVE QUICK BUTTONS & ENDLESS COMMANDS ====================
  document.querySelectorAll("[data-guide]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const [x, y, label] = btn.dataset.guide.split(",");
      const msg = await invoke("trigger_screen_guide", {
        xPct: parseFloat(x),
        yPct: parseFloat(y),
        label,
      });
      if (msg) showToast(msg);
    });
  });

  document.querySelectorAll("[data-tile]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const msg = await invoke("quick_window_tile", { action: btn.dataset.tile });
      if (msg) showToast(msg);
    });
  });

  document.querySelectorAll("[data-media]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const msg = await invoke("quick_media_action", { action: btn.dataset.media });
      if (msg) showToast(msg);
    });
  });

  const cmdSearchInput = document.getElementById("cmd-search-input");
  const cmdCategoryBar = document.getElementById("cmd-category-bar");
  const cmdCatalogList = document.getElementById("cmd-catalog-list");

  async function loadCommandCatalog() {
    const items = await invoke("get_command_catalog");
    if (!items) return;
    catalogItems = items;
    renderCategories();
    renderCatalog();
  }

  function renderCategories() {
    const cats = ["All", ...new Set(catalogItems.map((i) => i.category))];
    cmdCategoryBar.innerHTML = "";
    cats.forEach((cat) => {
      const b = document.createElement("button");
      b.className = `cat-pill ${cat === selectedCategory ? "active" : ""}`;
      b.textContent = cat;
      b.addEventListener("click", () => {
        selectedCategory = cat;
        renderCategories();
        renderCatalog();
      });
      cmdCategoryBar.appendChild(b);
    });
  }

  function renderCatalog() {
    const q = cmdSearchInput.value.trim().toLowerCase();
    const filtered = catalogItems.filter((item) => {
      const matchCat = selectedCategory === "All" || item.category === selectedCategory;
      const matchQ =
        !q ||
        item.title.toLowerCase().includes(q) ||
        item.description.toLowerCase().includes(q) ||
        item.prompt.toLowerCase().includes(q) ||
        item.category.toLowerCase().includes(q);
      return matchCat && matchQ;
    });

    cmdCatalogList.innerHTML = "";
    filtered.forEach((item) => {
      const row = document.createElement("div");
      row.className = "cmd-row";
      row.innerHTML = `
        <div class="cmd-row-top">
          <span class="cmd-row-title">${escapeHtml(item.title)}</span>
          <span class="cmd-row-badge">${escapeHtml(item.badge)}</span>
        </div>
        <div class="cmd-row-desc">${escapeHtml(item.description)}</div>
      `;
      row.addEventListener("click", () => submitPrompt(item.prompt));
      cmdCatalogList.appendChild(row);
    });
  }

  cmdSearchInput.addEventListener("input", renderCatalog);

  // Protocol Forge Form
  document.getElementById("proto-form").addEventListener("submit", async (e) => {
    e.preventDefault();
    const protocol = {
      id: `custom-${Date.now()}`,
      name: document.getElementById("proto-name").value.trim(),
      trigger_phrase: document.getElementById("proto-trigger").value.trim(),
      description: `Custom Protocol (${document.getElementById("proto-kind").value})`,
      category: "Stark Protocols",
      steps: [
        {
          kind: document.getElementById("proto-kind").value,
          value: document.getElementById("proto-value").value.trim(),
        },
      ],
      jarvis_reply: document.getElementById("proto-reply").value.trim(),
    };
    await invoke("save_custom_protocol", { protocol });
    e.target.reset();
    await loadCommandCatalog();
    openDrawer("commands");
    showToast(`Protocol "${protocol.name}" added`);
  });

  // ==================== GEMINI SETTINGS & VOICE TOGGLE ====================
  async function loadSettings() {
    const s = await invoke("get_settings");
    if (!s) return;
    settingsCache = s;
    btnVoiceTts.classList.toggle("active", s.voice_enabled);
    btnVoiceTts.textContent = s.voice_enabled ? "🔊" : "🔇";

    const hasKey = Boolean(s.api_key && s.api_key.trim().length > 0);
    geminiSetupStrip.classList.toggle("hidden", hasKey);

    document.getElementById("set-provider").value = s.provider || "gemini";
    document.getElementById("set-apikey").value = s.api_key || "";
    document.getElementById("set-model").value = s.model || "gemini-2.5-flash";
    document.getElementById("set-voice-name").value = s.voice_name || (isWindows ? "George" : "Daniel");
    document.getElementById("set-ollama-url").value = s.ollama_url || "http://127.0.0.1:11434";
    document.getElementById("set-img-notif").checked = Boolean(s.image_notifications);
    document.getElementById("set-voice-on").checked = Boolean(s.voice_enabled);
    document.getElementById("set-aot").checked = Boolean(s.always_on_top);
    document.getElementById("set-shell").checked = Boolean(s.allow_shell_commands);
  }

  btnVoiceTts.addEventListener("click", async () => {
    if (!settingsCache) await loadSettings();
    if (!settingsCache) return;
    settingsCache.voice_enabled = !settingsCache.voice_enabled;
    await invoke("update_settings", { settings: settingsCache });
    await loadSettings();
  });

  document.getElementById("settings-form").addEventListener("submit", async (e) => {
    e.preventDefault();
    const updated = {
      provider: document.getElementById("set-provider").value,
      api_key: document.getElementById("set-apikey").value.trim(),
      model: document.getElementById("set-model").value.trim() || "gemini-2.5-flash",
      ollama_url: document.getElementById("set-ollama-url").value.trim() || "http://127.0.0.1:11434",
      voice_enabled: document.getElementById("set-voice-on").checked,
      voice_name: document.getElementById("set-voice-name").value.trim() || (isWindows ? "George" : "Daniel"),
      speech_rate: settingsCache?.speech_rate || 192,
      always_on_top: document.getElementById("set-aot").checked,
      image_notifications: document.getElementById("set-img-notif").checked,
      allow_shell_commands: document.getElementById("set-shell").checked,
      widget_mode: uiMode,
    };
    await invoke("update_settings", { settings: updated });
    await loadSettings();
    openDrawer(null);
    showToast("Gemini & HUD settings saved");
  });

  // ==================== LOW-FREQUENCY TELEMETRY ====================
  async function refreshTelemetry() {
    if (document.hidden || activeDrawer !== "commands") return;
    const t = await invoke("get_telemetry");
    if (!t) return;
    document.getElementById("mini-tele-pill").textContent =
      `CPU ${t.cpu_usage_pct}% · ${t.jarvis_ram_mb} MB`;
  }

  // ==================== TAURI EVENTS ====================
  if (tauriEvent) {
    tauriEvent.listen("jarvis://notification", (ev) => {
      const p = ev.payload;
      if (p) showToast(`${p.title}: ${p.body}`);
    });

    tauriEvent.listen("jarvis://widget-mode", (ev) => {
      const m = String(ev.payload || "bubble");
      if (m === "orb" || m === "idle") {
        setMode("orb", true);
      } else {
        setMode("bubble", true);
      }
    });

    tauriEvent.listen("jarvis://focus-input", () => {
      if (uiMode === "orb") setMode("bubble", false);
      setTimeout(() => bubbleInput.focus(), 50);
    });

    tauriEvent.listen("jarvis://open-commands", () => {
      if (uiMode === "orb") setMode("bubble", false);
      if (activeDrawer !== "commands") openDrawer("commands");
    });

    tauriEvent.listen("jarvis://task-stopped", () => {
      voice.stop();
      isBusy = false;
      btnStop.classList.add("hidden");
      setStatus("ready", "Task halted", "idle", false);
    });
  }

  // ==================== TOAST ====================
  const toastEl = document.getElementById("bubble-toast");
  document.getElementById("toast-close").addEventListener("click", () => toastEl.classList.add("hidden"));

  function showToast(text) {
    document.getElementById("toast-msg").textContent = text;
    toastEl.classList.remove("hidden");
    if (toastTimer) clearTimeout(toastTimer);
    toastTimer = setTimeout(() => toastEl.classList.add("hidden"), 4500);
    syncWindowBounds(false);
  }

  // Boot
  loadSettings();
  loadCommandCatalog();
  setInterval(refreshTelemetry, 4000);
  syncWindowBounds(true);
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
  // Convert markdown links [label](https://...) and bare URLs into safe click-delegated anchors
  html = html.replace(/\[([^\]]+)\]\((https?:\/\/[^\s)]+)\)/g, (_, label, url) => {
    return `<a href="#" class="inline-link" data-open-url="${url}">${label}</a>`;
  });
  html = html.replace(/(^|[\s(>])(https?:\/\/[^\s<)"']+)/g, (m, prefix, url) => {
    return `${prefix}<a href="#" class="inline-link" data-open-url="${url}">${url}</a>`;
  });
  return html;
}
