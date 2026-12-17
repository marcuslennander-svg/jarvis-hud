# J.A.R.V.I.S. Mark VII — Skydive + Siri Top-Bubble Widget (Windows & macOS • Rust + Tauri v2)

An ultra-low-resource, cross-platform (**Windows 10/11 & macOS**) **J.A.R.V.I.S.** floating desktop widget designed in **Figma** (`https://www.figma.com/design/vLxF1T1eeQVVPL4Z9muLWl`) and built natively in **Rust + Tauri v2** — combining **OpenAI Skydive**'s top-center overlay speed with **Siri / Apple Intelligence**'s glowing orb and frosted glass expanding bubble.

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

## Figma-Designed Top-Center Orb + Expanding Glass Bubble

Designed directly from [`J.A.R.V.I.S. Skydive Orb Widget`](https://www.figma.com/design/vLxF1T1eeQVVPL4Z9muLWl):
1. **Idle Orb + Hint Pill:** Minimal floating iridescent orb at the top-center of your display with a compact `⌃ Space · Ask J.A.R.V.I.S.` pill underneath. Drag anywhere or click to expand.
2. **Listening State:** Audio-reactive gradient waveform bars + live interim speech quote inside the frosted bubble.
3. **Visual Recon Image Grid + Desktop Notifications:** Ask *"Search for an image of Carina Nebula"* — J.A.R.V.I.S. pulls live high-resolution imagery from Wikipedia, Openverse & Wikimedia Commons concurrently, renders a 3-column thumbnail grid with **Save**, **Open source**, and **More like this** chips, and **dispatches a native Windows Toast / macOS Notification** whenever it replies with an image.
4. **Rich Links & Inline Embeds:** Answers and pasted URLs automatically render **OpenGraph link preview cards** (`og:image`, title, description, domain) plus **clickable inline YouTube video players** and **Spotify embeds** right inside the bubble.

---

## Gemini AI Fast Path + Endless Commands

- **Google Gemini (`gemini-2.5-flash`) Default:** Open **Settings (`⚙`)** inside the bubble and paste your Gemini API key (`AIza...`) — or set `GEMINI_API_KEY` in your environment. Uses `thinkingBudget: 0` on `gemini-2.5-flash`, multi-turn conversation history, and concurrent image search + captioning for sub-second responses.
- **Zero-Latency Local Computer-Use (<50ms):** Deterministic commands bypass network round-trips automatically — app launching/quitting (auto-discovers macOS `/Applications` and Windows Start Menu), window tiling (`Tile window left/right`, `Maximize`, `Center`), Dark Mode toggling, audio volume/media controls, screen capture & click-through holographic **Skydive Screen Guide** reticles, timers, Spotlight/Explorer file search, clipboard UUID/key generation, pure-Rust scientific math, Wikipedia archive cards, `$ <shell>` commands, and custom **Protocols**.

### Keyboard Shortcuts
| Windows | macOS | Action |
| --- | --- | --- |
| `Ctrl + Space` / `Alt + Space` | `Ctrl + Space` / `Opt + Space` | Summon / hide widget from anywhere |
| `Ctrl + D` | `Cmd + D` | Toggle **Voice Input** vs **Typing** |
| `Ctrl + K` | `Cmd + K` | Open **80+ Commands & Skydive Drawer** |
| `Esc` | `Esc` | Close drawer or collapse to **Idle Orb** |
| `Esc` `Esc` *(within 0.9s)* | `Esc` `Esc` *(within 0.9s)* | **Emergency Stop** — abort task & voice |
