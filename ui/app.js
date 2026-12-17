import { ArcReactorRenderer } from "./arc-reactor.js";
import { VoiceController } from "./voice.js";

const tauriCore = window.__TAURI__?.core;
const tauriEvent = window.__TAURI__?.event;
const tauriWindow = window.__TAURI__?.window;

async function invoke(cmd, args = {}) {
  if (!tauriCore) {
    console.warn("Tauri bridge unavailable in standalone browser mode:", cmd, args);
    return null;
  }
  return tauriCore.invoke(cmd, args);
}

// ==================== CHECK FOR HOLOGRAPHIC OVERLAY MODE (?overlay=1) ====================
const urlParams = new URLSearchParams(window.location.search);
if (urlParams.get("overlay") === "1") {
  document.getElementById("hud-shell").classList.add("hidden");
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
  initJarvisHud();
}

function initJarvisHud() {
  // Arc Reactors across all 3 widget layouts
  const reactors = [
    new ArcReactorRenderer(document.getElementById("arc-canvas-deck")),
    new ArcReactorRenderer(document.getElementById("arc-canvas-pill")),
    new ArcReactorRenderer(document.getElementById("arc-canvas-corner")),
  ];

  const setReactorsState = (st) => reactors.forEach((r) => r.setState(st));
  const setReactorsAudio = (lvl) => reactors.forEach((r) => r.setAudioLevel(lvl));

  // App State & OS Detection
  const isWindows = /Win/i.test(navigator.userAgent || navigator.platform || "");
  if (isWindows) {
    const shHint = document.querySelector(".shortcut-hint");
    if (shHint) shHint.textContent = "Ctrl+Space • Ctrl+D • Esc×2";
    const cmdSearch = document.getElementById("cmd-search-input");
    if (cmdSearch) cmdSearch.placeholder = "Search 80+ commands, protocols & installed apps (Ctrl+K)…";
  }
  let currentMode = "deck"; // "deck" | "pill" | "corner"
  let attachScreenNext = false;
  let isBusy = false;
  let catalogItems = [];
  let selectedCategory = "All";
  let currentReconImages = [];
  let activeLightboxImage = null;
  let settingsCache = null;
  let lastEscTime = 0;
  let toastTimer = null;

  // DOM References
  const viewDeck = document.getElementById("view-deck");
  const viewPill = document.getElementById("view-pill");
  const viewCorner = document.getElementById("view-corner");
  const chatStream = document.getElementById("chat-stream");
  const inputDeck = document.getElementById("input-deck");
  const inputPill = document.getElementById("input-pill");
  const inputCorner = document.getElementById("input-corner");
  const pillTicker = document.getElementById("pill-ticker");
  const stateBadge = document.getElementById("jarvis-state-badge");
  const statusLine = document.getElementById("reactor-status-line");
  const btnAttachScreen = document.getElementById("btn-attach-screen");
  const btnStopDeck = document.getElementById("btn-stop-deck");
  const btnStopPill = document.getElementById("btn-stop-pill");
  const btnVoiceTts = document.getElementById("btn-voice-tts");

  // ==================== VOICE CONTROLLER (Cmd+D) ====================
  const micButtons = [
    document.getElementById("btn-mic-deck"),
    document.getElementById("btn-mic-pill"),
    document.getElementById("btn-mic-corner"),
  ];

  const voice = new VoiceController({
    onTranscript: (finalText) => {
      getActiveInput().value = finalText;
      submitPrompt(finalText);
    },
    onInterim: (interim) => {
      getActiveInput().value = interim;
      pillTicker.textContent = `Listening: "${interim}"`;
    },
    onStateChange: (listening, msg) => {
      micButtons.forEach((b) => b.classList.toggle("active", listening));
      if (listening) {
        setReactorsState("listening");
        stateBadge.textContent = "VOICE UPLINK ACTIVE";
        statusLine.textContent = msg;
      } else if (!isBusy) {
        setReactorsState("idle");
        stateBadge.textContent = "SYSTEMS NOMINAL";
        if (msg && msg.includes("Tip:")) {
          showToast("Voice Input Tip", msg);
        }
      }
    },
    onAudioLevel: (lvl) => setReactorsAudio(lvl),
  });

  micButtons.forEach((btn) =>
    btn.addEventListener("click", () => {
      voice.toggle();
    })
  );

  function getActiveInput() {
    if (currentMode === "pill") return inputPill;
    if (currentMode === "corner") return inputCorner;
    return inputDeck;
  }

  // ==================== WELCOME MESSAGE ====================
  appendJarvisMessage({
    reply:
      "Good day, sir. **J.A.R.V.I.S. Mark VII** online in floating widget mode.\n• Ask **\"Search for an image of …\"** — I will populate your **Visual Recon Widget** and dispatch a **native macOS Notification** upon replying with visuals.\n• Press **⌃Space** (or **⌥Space**) anytime to summon/hide, **⌘D** to toggle Voice/Typing, **⌘K** to browse 80+ Skydive & Workshop commands, or **Esc twice** to abort any task immediately.",
    mode_used: "STARK HUD BOOT",
    images: [],
    traces: [],
    files_found: [],
    notification_sent: false,
  });

  // ==================== WIDGET MODE SWITCHING ====================
  async function switchWidgetMode(mode, notifyBackend = true) {
    currentMode = mode;
    document.body.className = `mode-${mode}`;
    viewDeck.classList.toggle("hidden", mode !== "deck");
    viewPill.classList.toggle("hidden", mode !== "pill");
    viewCorner.classList.toggle("hidden", mode !== "corner");

    document.querySelectorAll("[data-set-mode]").forEach((btn) => {
      if (btn.classList.contains("mode-btn")) {
        btn.classList.toggle("active", btn.dataset.setMode === mode);
      }
    });

    if (notifyBackend) {
      await invoke("set_widget_mode", { mode });
    }
    setTimeout(() => getActiveInput()?.focus(), 60);
  }

  document.querySelectorAll("[data-set-mode]").forEach((btn) => {
    btn.addEventListener("click", () => switchWidgetMode(btn.dataset.setMode, true));
  });

  document.getElementById("btn-pill-recon").addEventListener("click", async () => {
    await switchWidgetMode("deck", true);
    activateWidgetTab("recon");
  });

  document.getElementById("btn-hide-window").addEventListener("click", async () => {
    if (tauriWindow) {
      await tauriWindow.getCurrentWindow().hide();
    }
  });

  // ==================== WIDGET DOCK TABS ====================
  function activateWidgetTab(tabId) {
    document.querySelectorAll(".w-tab").forEach((t) => {
      t.classList.toggle("active", t.dataset.widgetTab === tabId);
    });
    document.querySelectorAll(".widget-panel").forEach((p) => {
      p.classList.toggle("active", p.id === `wpanel-${tabId}`);
    });
  }

  document.querySelectorAll(".w-tab").forEach((tab) => {
    tab.addEventListener("click", () => activateWidgetTab(tab.dataset.widgetTab));
  });

  // ==================== SUBMITTING COMMANDS ====================
  btnAttachScreen.addEventListener("click", () => {
    attachScreenNext = !attachScreenNext;
    btnAttachScreen.classList.toggle("active", attachScreenNext);
    showToast(
      "Skydive Optical Feed",
      attachScreenNext
        ? "Live screen frame will be attached to your next command."
        : "Live screen attachment disabled."
    );
  });

  [
    [document.getElementById("command-form-deck"), inputDeck],
    [document.getElementById("command-form-pill"), inputPill],
    [document.getElementById("command-form-corner"), inputCorner],
  ].forEach(([form, input]) => {
    form.addEventListener("submit", (e) => {
      e.preventDefault();
      const text = input.value.trim();
      if (!text) return;
      input.value = "";
      submitPrompt(text);
    });
  });

  // Quick Prompt Chips
  document.addEventListener("click", (e) => {
    const chip = e.target.closest("[data-quick-prompt]");
    if (chip) {
      submitPrompt(chip.dataset.quickPrompt);
    }
  });

  // Recon Widget dedicated image search bar
  document.getElementById("recon-quick-form").addEventListener("submit", (e) => {
    e.preventDefault();
    const qInput = document.getElementById("recon-query-input");
    const q = qInput.value.trim();
    if (!q) return;
    qInput.value = "";
    submitPrompt(`Search for an image of ${q}`);
  });

  async function submitPrompt(promptText) {
    appendUserMessage(promptText);
    isBusy = true;
    setBusyUi(true);
    setReactorsState("processing");
    stateBadge.textContent = "EXECUTING PROTOCOL";
    statusLine.textContent = `Processing: "${promptText}"…`;
    pillTicker.textContent = `Working: ${promptText}…`;

    const useScreen = attachScreenNext;
    attachScreenNext = false;
    btnAttachScreen.classList.remove("active");

    try {
      const res = await invoke("process_command", {
        prompt: promptText,
        attachScreen: useScreen,
      });

      if (res) {
        appendJarvisMessage(res);
        const firstLine = res.reply.split("\n")[0].replace(/\*\*/g, "");
        pillTicker.textContent = firstLine;
        statusLine.textContent = firstLine.slice(0, 145) + (firstLine.length > 145 ? "…" : "");

        if (res.screen_capture_data_url) {
          updateScreenPreview(res.screen_capture_data_url);
        }

        if (res.images && res.images.length > 0) {
          setReactorsState("recon");
          populateReconWidget(res.images, res.notification_sent);
          activateWidgetTab("recon");
          setTimeout(() => {
            if (!isBusy) setReactorsState("idle");
          }, 2200);
        }
      }
    } catch (err) {
      appendJarvisMessage({
        reply: `Diagnostic fault: ${String(err)}`,
        mode_used: "FAULT HANDLER",
        images: [],
        traces: [],
        files_found: [],
        notification_sent: false,
      });
      pillTicker.textContent = `Error: ${String(err)}`;
    } finally {
      isBusy = false;
      setBusyUi(false);
      stateBadge.textContent = "SYSTEMS NOMINAL";
      if (!voice.listening) setReactorsState("idle");
    }
  }

  function setBusyUi(busy) {
    btnStopDeck.classList.toggle("hidden", !busy);
    btnStopPill.classList.toggle("hidden", !busy);
  }

  // ==================== EMERGENCY STOP (Esc × 2 within 1s, just like OpenAI Skydive!) ====================
  async function triggerEmergencyStop() {
    voice.stop();
    await invoke("stop_active_task");
    isBusy = false;
    setBusyUi(false);
    setReactorsState("idle");
    stateBadge.textContent = "TASK HALTED";
    pillTicker.textContent = "Halted active task & voice output.";
    showToast("Emergency Stop (Esc × 2)", "Halted active J.A.R.V.I.S. task and speech output.");
  }

  btnStopDeck.addEventListener("click", triggerEmergencyStop);
  btnStopPill.addEventListener("click", triggerEmergencyStop);

  window.addEventListener("keydown", (e) => {
    // OpenAI Skydive: Cmd+D toggles between Voice & Typing!
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "d") {
      e.preventDefault();
      if (!voice.listening) {
        voice.start();
      } else {
        voice.stop();
        getActiveInput()?.focus();
      }
    }

    // Cmd+K jumps directly to Endless Command Matrix Search
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
      e.preventDefault();
      if (currentMode !== "deck") {
        switchWidgetMode("deck", true);
      }
      activateWidgetTab("commands");
      document.getElementById("cmd-search-input").focus();
    }

    // Double-Esc within 900ms stops task & speech immediately
    if (e.key === "Escape") {
      // Close modals first if open
      const openModal = document.querySelector(".modal-backdrop:not(.hidden)");
      if (openModal) {
        openModal.classList.add("hidden");
        return;
      }
      const now = Date.now();
      if (now - lastEscTime < 900) {
        e.preventDefault();
        triggerEmergencyStop();
        lastEscTime = 0;
      } else {
        lastEscTime = now;
      }
    }
  });

  // ==================== RENDER MESSAGES & VISUAL RECON ====================
  function appendUserMessage(text) {
    const card = document.createElement("div");
    card.className = "msg-card user";
    card.textContent = text;
    chatStream.appendChild(card);
    chatStream.scrollTop = chatStream.scrollHeight;
  }

  function appendJarvisMessage(turn) {
    const card = document.createElement("div");
    card.className = "msg-card jarvis";

    const header = document.createElement("div");
    header.className = "msg-header";
    const leftSpan = document.createElement("span");
    leftSpan.textContent = `J.A.R.V.I.S. // ${turn.mode_used || "TACTICAL CORE"}`;
    header.appendChild(leftSpan);

    if (turn.notification_sent) {
      const notifSpan = document.createElement("span");
      notifSpan.className = "notif-pill";
      notifSpan.textContent = "🔔 Image Notification Sent";
      header.appendChild(notifSpan);
    }
    card.appendChild(header);

    const body = document.createElement("div");
    body.className = "msg-body";
    body.innerHTML = formatRichText(turn.reply || "");
    card.appendChild(body);

    // Executed Tool Traces
    if (turn.traces && turn.traces.length > 0) {
      const traceWrap = document.createElement("div");
      traceWrap.className = "trace-list";
      turn.traces.forEach((tr) => {
        const b = document.createElement("span");
        b.className = "trace-badge";
        b.textContent = `✓ ${tr.tool}: ${tr.summary}`;
        traceWrap.appendChild(b);
      });
      card.appendChild(traceWrap);
    }

    // Inline Image Strip (click to view in Full-Res Lightbox)
    if (turn.images && turn.images.length > 0) {
      const strip = document.createElement("div");
      strip.className = "inline-img-strip";
      turn.images.slice(0, 6).forEach((imgObj) => {
        const box = document.createElement("div");
        box.className = "inline-img-thumb";
        const im = document.createElement("img");
        im.src = imgObj.thumbnail_url || imgObj.image_url;
        im.alt = imgObj.title;
        im.loading = "lazy";
        box.appendChild(im);
        box.addEventListener("click", () => openLightbox(imgObj));
        strip.appendChild(box);
      });
      card.appendChild(strip);
    }

    // Spotlight File Cards
    if (turn.files_found && turn.files_found.length > 0) {
      const fWrap = document.createElement("div");
      fWrap.className = "file-results";
      turn.files_found.slice(0, 7).forEach((fullPath) => {
        const row = document.createElement("div");
        row.className = "file-row";
        const nameEl = document.createElement("span");
        nameEl.className = "file-name";
        nameEl.textContent = fullPath.split("/").pop() || fullPath;
        nameEl.title = fullPath;

        const btns = document.createElement("div");
        btns.className = "file-btns";

        const qlBtn = document.createElement("button");
        qlBtn.className = "mini-action-btn";
        qlBtn.textContent = "👁 Preview";
        qlBtn.addEventListener("click", () => invoke("quicklook_path", { path: fullPath }));

        const revBtn = document.createElement("button");
        revBtn.className = "mini-action-btn";
        revBtn.textContent = isWindows ? "Explorer" : "Finder";
        revBtn.addEventListener("click", () => invoke("reveal_in_finder", { path: fullPath }));

        btns.append(qlBtn, revBtn);
        row.append(nameEl, btns);
        fWrap.appendChild(row);
      });
      card.appendChild(fWrap);
    }

    chatStream.appendChild(card);
    chatStream.scrollTop = chatStream.scrollHeight;
  }

  function populateReconWidget(images, notifSent) {
    currentReconImages = images;
    const countBadge = document.getElementById("recon-count-badge");
    const pillReconBtn = document.getElementById("btn-pill-recon");
    const pillImgCount = document.getElementById("pill-img-count");
    const emptyEl = document.getElementById("recon-empty");
    const galleryEl = document.getElementById("recon-gallery");
    const notifBanner = document.getElementById("recon-notif-banner");

    countBadge.textContent = String(images.length);
    countBadge.classList.toggle("hidden", images.length === 0);
    pillImgCount.textContent = String(images.length);
    pillReconBtn.classList.toggle("hidden", images.length === 0);
    emptyEl.classList.toggle("hidden", images.length > 0);
    notifBanner.classList.toggle("hidden", !notifSent);

    galleryEl.innerHTML = "";
    images.forEach((imgObj) => {
      const card = document.createElement("div");
      card.className = "recon-card";

      const wrap = document.createElement("div");
      wrap.className = "recon-img-wrap";
      const im = document.createElement("img");
      im.src = imgObj.thumbnail_url || imgObj.image_url;
      im.alt = imgObj.title;
      im.loading = "lazy";
      wrap.appendChild(im);
      wrap.addEventListener("click", () => openLightbox(imgObj));

      const meta = document.createElement("div");
      meta.className = "recon-card-meta";

      const title = document.createElement("div");
      title.className = "recon-card-title";
      title.textContent = imgObj.title;
      title.title = imgObj.title;

      const acts = document.createElement("div");
      acts.className = "recon-card-actions";

      const saveBtn = document.createElement("button");
      saveBtn.className = "mini-action-btn";
      saveBtn.textContent = "⬇ Save";
      saveBtn.addEventListener("click", async () => {
        saveBtn.textContent = "Saving…";
        try {
          const saved = await invoke("save_recon_image", {
            imageUrl: imgObj.image_url,
            title: imgObj.title,
          });
          saveBtn.textContent = "✓ Saved";
          showToast("Visual Saved to Downloads", saved || "Saved successfully");
        } catch (e) {
          saveBtn.textContent = "Retry";
        }
      });

      const srcBtn = document.createElement("button");
      srcBtn.className = "mini-action-btn";
      srcBtn.textContent = "↗ Source";
      srcBtn.addEventListener("click", () =>
        invoke("open_external", { target: imgObj.source_url || imgObj.image_url })
      );

      acts.append(saveBtn, srcBtn);
      meta.append(title, acts);
      card.append(wrap, meta);
      galleryEl.appendChild(card);
    });
  }

  // ==================== LIGHTBOX MODAL ====================
  const lightboxModal = document.getElementById("modal-lightbox");
  function openLightbox(imgObj) {
    activeLightboxImage = imgObj;
    document.getElementById("lb-title").textContent = imgObj.title;
    document.getElementById("lb-img").src = imgObj.image_url;
    const dims =
      imgObj.width && imgObj.height ? ` • ${imgObj.width}×${imgObj.height}` : "";
    document.getElementById("lb-meta").textContent = `${imgObj.provider}${dims}`;
    lightboxModal.classList.remove("hidden");
  }

  document.getElementById("lb-close").addEventListener("click", () => {
    lightboxModal.classList.add("hidden");
  });

  document.getElementById("lb-save").addEventListener("click", async () => {
    if (!activeLightboxImage) return;
    const saved = await invoke("save_recon_image", {
      imageUrl: activeLightboxImage.image_url,
      title: activeLightboxImage.title,
    });
    showToast("Visual Saved", saved || "Saved to ~/Downloads");
  });

  document.getElementById("lb-open-src").addEventListener("click", () => {
    if (!activeLightboxImage) return;
    invoke("open_external", {
      target: activeLightboxImage.source_url || activeLightboxImage.image_url,
    });
  });

  // ==================== SKYDIVE CONTROL WIDGET ACTIONS ====================
  function updateScreenPreview(dataUrl) {
    const img = document.getElementById("screen-preview-img");
    const placeholder = document.querySelector(".screen-placeholder");
    img.src = dataUrl;
    img.classList.remove("hidden");
    if (placeholder) placeholder.classList.add("hidden");
  }

  document.getElementById("btn-refresh-screen").addEventListener("click", async () => {
    try {
      const url = await invoke("capture_screen_now");
      if (url) {
        updateScreenPreview(url);
        showToast("Skydive Optical Feed", "Captured live primary display.");
      }
    } catch (e) {
      showToast("Screen Recording Permission", String(e));
    }
  });

  document.querySelectorAll("[data-guide]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const [x, y, label] = btn.dataset.guide.split(",");
      const msg = await invoke("trigger_screen_guide", {
        xPct: parseFloat(x),
        yPct: parseFloat(y),
        label,
      });
      if (msg) showToast("Holographic Guide Active", msg);
    });
  });

  document.querySelectorAll("[data-tile]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const msg = await invoke("quick_window_tile", { action: btn.dataset.tile });
      if (msg) showToast("Window Geometry", msg);
    });
  });

  document.querySelectorAll("[data-media]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const msg = await invoke("quick_media_action", { action: btn.dataset.media });
      if (msg) showToast("Media Control", msg);
    });
  });

  // ==================== ENDLESS COMMANDS CATALOG & PROTOCOL FORGE ====================
  const cmdSearchInput = document.getElementById("cmd-search-input");
  const cmdCategoryBar = document.getElementById("cmd-category-bar");
  const cmdCatalogList = document.getElementById("cmd-catalog-list");

  async function loadCommandCatalog() {
    const items = await invoke("get_command_catalog");
    if (!items) return;
    catalogItems = items;
    document.getElementById("cmd-count-badge").textContent = `${items.length}`;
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
      const el = document.createElement("div");
      el.className = "cmd-item";
      el.innerHTML = `
        <div class="cmd-item-top">
          <span class="cmd-item-title">${escapeHtml(item.title)}</span>
          <span class="cmd-item-badge">${escapeHtml(item.badge)}</span>
        </div>
        <div class="cmd-item-desc">${escapeHtml(item.description)}</div>
      `;
      el.addEventListener("click", () => submitPrompt(item.prompt));
      cmdCatalogList.appendChild(el);
    });
  }

  cmdSearchInput.addEventListener("input", renderCatalog);

  // Protocol Forge Modal
  const protoModal = document.getElementById("modal-protocol");
  document.getElementById("btn-new-protocol").addEventListener("click", () => {
    protoModal.classList.remove("hidden");
  });
  document.getElementById("proto-close").addEventListener("click", () => {
    protoModal.classList.add("hidden");
  });
  document.getElementById("proto-form").addEventListener("submit", async (e) => {
    e.preventDefault();
    const name = document.getElementById("proto-name").value.trim();
    const trigger = document.getElementById("proto-trigger").value.trim();
    const kind = document.getElementById("proto-kind").value;
    const value = document.getElementById("proto-value").value.trim();
    const reply = document.getElementById("proto-reply").value.trim();

    const protocol = {
      id: `custom-${Date.now()}`,
      name,
      trigger_phrase: trigger,
      description: `Custom Stark Protocol (${kind}: ${value})`,
      category: "Stark Protocols",
      steps: [{ kind, value }],
      jarvis_reply: reply,
    };

    await invoke("save_custom_protocol", { protocol });
    protoModal.classList.add("hidden");
    e.target.reset();
    await loadCommandCatalog();
    showToast("Protocol Forged", `"${name}" added! Trigger anytime by saying "${trigger}".`);
  });

  // ==================== SETTINGS & VOICE TOGGLE ====================
  const settingsModal = document.getElementById("modal-settings");

  async function loadSettings() {
    const s = await invoke("get_settings");
    if (!s) return;
    settingsCache = s;
    btnVoiceTts.classList.toggle("active", s.voice_enabled);
    btnVoiceTts.textContent = s.voice_enabled ? "🔊 Voice" : "🔇 Muted";

    document.getElementById("set-provider").value = s.provider || "auto";
    document.getElementById("set-apikey").value = s.api_key || "";
    document.getElementById("set-model").value = s.model || "";
    document.getElementById("set-voice-name").value = s.voice_name || "Daniel";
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

  document.getElementById("btn-open-settings").addEventListener("click", async () => {
    await loadSettings();
    settingsModal.classList.remove("hidden");
  });

  document.getElementById("settings-close").addEventListener("click", () => {
    settingsModal.classList.add("hidden");
  });

  document.getElementById("settings-form").addEventListener("submit", async (e) => {
    e.preventDefault();
    const updated = {
      provider: document.getElementById("set-provider").value,
      api_key: document.getElementById("set-apikey").value.trim(),
      model: document.getElementById("set-model").value.trim(),
      ollama_url: settingsCache?.ollama_url || "http://127.0.0.1:11434",
      voice_enabled: document.getElementById("set-voice-on").checked,
      voice_name: document.getElementById("set-voice-name").value.trim() || "Daniel",
      speech_rate: settingsCache?.speech_rate || 192,
      always_on_top: document.getElementById("set-aot").checked,
      image_notifications: document.getElementById("set-img-notif").checked,
      allow_shell_commands: document.getElementById("set-shell").checked,
      widget_mode: currentMode,
    };
    await invoke("update_settings", { settings: updated });
    settingsModal.classList.add("hidden");
    await loadSettings();
    showToast("Configuration Saved", "Neural matrix and HUD preferences updated.");
  });

  // ==================== TELEMETRY POLLING (LOW FREQUENCY FOR MINIMAL CPU) ====================
  async function refreshTelemetry() {
    if (document.hidden) return;
    const t = await invoke("get_telemetry");
    if (!t) return;

    document.getElementById("footprint-pill").textContent = `RUST • ${t.jarvis_ram_mb} MB RAM`;
    document.getElementById("active-app-badge").textContent = `FOCUS: ${t.frontmost_app}`;

    document.getElementById("tele-jarvis-mb").textContent = `${t.jarvis_ram_mb} MB`;
    document.getElementById("tele-cpu").textContent = `${t.cpu_usage_pct}%`;
    document.getElementById("meter-cpu").style.width = `${Math.min(100, t.cpu_usage_pct)}%`;
    document.getElementById("tele-ram").textContent = `${t.ram_used_gb} / ${t.ram_total_gb} GB`;
    document.getElementById("meter-ram").style.width = `${Math.min(100, t.ram_pct)}%`;
    document.getElementById("tele-disk").textContent = `${t.disk_free_gb} GB Free`;
    document.getElementById("tele-battery").textContent =
      t.battery_pct !== null
        ? `Power Cells: ${t.battery_pct}% (${t.battery_charging ? "Charging ⚡" : "Battery"})`
        : "Power Cells: Direct AC Mains";
    document.getElementById("tele-front-app").textContent = t.frontmost_app;
    document.getElementById("tele-uptime").textContent = `System Uptime: ${t.uptime_hours} hrs`;

    // Corner Mini Widget stats
    document.getElementById("c-cpu").textContent = `${t.cpu_usage_pct}%`;
    document.getElementById("c-ram").textContent = `${Math.round(t.ram_pct)}%`;
    document.getElementById("c-jarvis").textContent = `${Math.round(t.jarvis_ram_mb)}MB`;
    document.getElementById("c-app").textContent = t.frontmost_app;
  }

  // ==================== TAURI EVENTS ====================
  if (tauriEvent) {
    tauriEvent.listen("jarvis://notification", (ev) => {
      const p = ev.payload;
      if (p) {
        showToast(p.title, `${p.subtitle ? p.subtitle + " — " : ""}${p.body}`);
      }
    });

    tauriEvent.listen("jarvis://widget-mode", (ev) => {
      if (ev.payload && ev.payload !== currentMode) {
        switchWidgetMode(String(ev.payload), false);
      }
    });

    tauriEvent.listen("jarvis://focus-input", () => {
      setTimeout(() => getActiveInput()?.focus(), 50);
    });

    tauriEvent.listen("jarvis://task-stopped", () => {
      voice.stop();
      isBusy = false;
      setBusyUi(false);
      setReactorsState("idle");
    });
  }

  // ==================== TOAST HELPER ====================
  const toastEl = document.getElementById("hud-toast");
  document.getElementById("toast-close").addEventListener("click", () => {
    toastEl.classList.add("hidden");
  });

  function showToast(title, text) {
    document.getElementById("toast-title").textContent = title;
    document.getElementById("toast-text").textContent = text;
    toastEl.classList.remove("hidden");
    if (toastTimer) clearTimeout(toastTimer);
    toastTimer = setTimeout(() => toastEl.classList.add("hidden"), 5200);
  }

  // Initial boot sequence
  loadSettings();
  loadCommandCatalog();
  refreshTelemetry();
  setInterval(refreshTelemetry, 3000);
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
  // Code blocks ```...```
  html = html.replace(/```([\s\S]*?)```/g, (_, code) => `<pre><code>${code.trim()}</code></pre>`);
  // Inline `code`
  html = html.replace(/`([^`]+)`/g, "<code>$1</code>");
  // Bold **text**
  html = html.replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>");
  // Italic *text*
  html = html.replace(/\*([^*]+)\*/g, "<em>$1</em>");
  return html;
}
