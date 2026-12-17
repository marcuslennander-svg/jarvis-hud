# J.A.R.V.I.S. Mark VII — Stark Floating HUD Widget & Skydive Assistant (Windows + macOS • Rust + Tauri v2)

An ultra-low-resource, cross-platform (**Windows 10/11 & macOS**) **Tony Stark J.A.R.V.I.S.** desktop assistant built in **Rust + Tauri v2** with zero bulky JS framework overhead, floating glassmorphic HUD widget modes, live British voice synthesis, **Visual Recon image search with automatic desktop notifications**, and **OpenAI Skydive-style computer-use & screen guide overlays**.

---

## Quick Launch

### Windows 10 / Windows 11
- **Portable Standalone Executable:** Double-click **`J.A.R.V.I.S.-Windows-x64.exe`** or **`launch_jarvis_windows.bat`** (uses Windows 10/11's built-in Edge WebView2 — zero Node/Electron bloat!).
- **Build from Source on Windows (PowerShell):**
  ```powershell
  .\build_jarvis_windows.ps1
  ```

### macOS (Apple Silicon / Intel)
- **Native `.app` Bundle:** Double-click **`J.A.R.V.I.S..app`** or **`launch_jarvis.command`**.
- **Build from Source on macOS:**
  ```zsh
  ./build_jarvis.sh
  ```

---

## Key Capabilities (Windows & macOS)

### 1. Three Floating HUD Widget Modes + System Tray
Switch seamlessly at any time from the top bar or System Tray / Menu Bar Arc Reactor icon:
- **HUD Deck**: Full glassmorphic Stark Command Deck with live Arc Reactor canvas, tactical chat stream, and 4 modular HUD widgets.
- **Skydive Pill**: Top-center floating capsule widget (inspired by OpenAI Skydive) for zero-clutter voice & text commands over any app.
- **Corner Widget**: Compact `326×196` desktop corner Arc-Reactor telemetry & quick-command widget.
- **Click-Through Holographic Screen Guide Overlay**: Projects a non-blocking Stark targeting reticle directly onto your Windows or macOS display to point out UI areas (`"Show screen guide at top right for System Controls"`).

### 2. Visual Recon Image Widget + Native OS Notification
Whenever you ask J.A.R.V.I.S. to search for an image (e.g., *"Search for an image of the James Webb Carina Nebula"*, *"Find me pictures of an F-22 Raptor"*, or via connected AI tool-calling):
1. Rust queries multiple live high-resolution image APIs concurrently (**Wikipedia Visuals**, **Openverse**, and **Wikimedia Commons** — works immediately with **zero API key**).
2. When J.A.R.V.I.S. replies with an image, it **automatically dispatches a native Windows Toast / macOS Notification** (`J.A.R.V.I.S. • Image Reply Ready`) and populates the **Visual Recon HUD Widget** with lightbox zoom and one-click save to `Downloads`.

### 3. OpenAI Skydive Keyboard Shortcuts
| Windows Shortcut | macOS Shortcut | Action |
| --- | --- | --- |
| `Ctrl + Space` / `Alt + Space` | `Ctrl + Space` / `Opt + Space` | Global summon / hide J.A.R.V.I.S. HUD widget from anywhere |
| `Ctrl + D` | `Cmd + D` | Instant toggle between **Voice Input** and **Typing** |
| `Esc` `Esc` *(within 1s)* | `Esc` `Esc` *(within 1s)* | **Emergency Stop** — immediately aborts active task & halts spoken voice output |
| `Ctrl + K` | `Cmd + K` | Jump straight into the **Endless Command Matrix** search bar |

### 4. Endless Commands (Hybrid AI Brain + 80+ Zero-Key Native Commands)
Works **100% out-of-the-box without an API key** via the built-in Rust **Stark Tactical Router**, and scales to unlimited multimodal computer-use reasoning when you connect **Google Gemini**, **OpenAI**, **Anthropic Claude**, or **Local Ollama** in **Settings (`⚙`)**:
- **Visual Recon**: `"Search for an image of a Tokamak fusion reactor"`
- **Skydive Vision & Screen Guides**: `"Capture my screen"`, `"Show screen guide at top right"`, `"Highlight taskbar"`
- **Dynamic App Control**: Automatically discovers installed apps from Windows Start Menu & macOS `/Applications` (`"Open Notepad"`, `"Open Task Manager"`, `"Open Safari"`, `"Open Calculator"`)
- **Window Tiling & Desktop**: `"Tile window left"`, `"Tile window right"`, `"Maximize window"`, `"Center active window"`, `"Open Task View"` / `"Open Mission Control"`, `"Show desktop"`
- **System & Hardware**: `"Toggle dark mode"` (Windows Registry & macOS System Events), `"Set volume to 40%"`, `"Mute volume"`, `"Full system and battery diagnostics"`, `"Show top CPU processes"`, `"Check network and IP status"`, `"Show listening TCP ports"`
- **Media & Music**: `"Play pause music"`, `"Next track"`, `"What song is playing?"`
- **Local File Search & Preview**: `"Show recent files in Downloads"`, `"Find PDF files on my computer"` (with one-click Preview & Windows Explorer / macOS Finder reveal)
- **Timers, Weather, Knowledge & Pure-Rust Scientific Math**: `"Set a timer for 10 seconds"`, `"What is the weather right now?"`, `"Tell me about Quantum computing"`, `"Calculate sqrt(2 * 6.674e-11 * 5.972e24 / 6.371e6)"`
- **Workshop Shell & Custom Stark Protocols**: Prefix any shell/PowerShell command with `$ ` or click **`+ Protocol`** to forge your own custom voice/text Stark Protocols!
