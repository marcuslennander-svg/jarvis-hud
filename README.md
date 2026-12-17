# J.A.R.V.I.S. Mark VIII — Voice-Only Auto-Retracting Skydive Widget (Windows & macOS)

A pure **voice-only**, ultra-low-resource, cross-platform (**Windows 10/11 & macOS**) floating AI desktop widget designed in **Figma** (`https://www.figma.com/design/vLxF1T1eeQVVPL4Z9muLWl`) and built natively in **Rust + Tauri v2** — featuring **Paper Shaders** (`grain-gradient` and `heatmap`), real-time voice & AI audio-reactive physics, automatic top-edge slide-in/slide-out dismissal, configurable wake word (`"Hej <name>"`), and global hold-to-talk (**Right Shift**).

---

## Activation & Automatic Flow

1. **Wake Word (`"Hej <Assistant Name>"`):** Say `"Hej Jarvis …"` (or rename your assistant anytime in Settings to trigger on `"Hej <YourName>"`). Runs natively on-device on macOS via Apple's Speech framework (`jarvis-wake`) and on Windows via WebView SpeechRecognition.
2. **Global Hold-to-Talk (`Right Shift`):** Hold **Right Shift** (>= 180 ms so normal typing never misfires) from inside any app — the widget glides smoothly down from the top edge of your screen, listens with a live 60 fps **User Voice Wave**, and immediately sends your voice command the instant you release **Right Shift**.
3. **Global Shortcut (`Ctrl + Space` / `Opt + Space`):** Summons from anywhere or collapses back up.
4. **Paper Shaders Visual Signaling:**
   - **Listening / Speaking (`shaders.paper.design/grain-gradient`):** Iridescent, organic domain-warped grain gradient orb + top aura strip.
   - **Thinking / Searching / Executing (`shaders.paper.design/heatmap`):** Shifts smoothly into Paper's thermal Heatmap contour palette while Gemini 2.5 Flash or computer-use tools run.
5. **Audio-Reactive Bubble & Auto-Retract:**
   - When the assistant speaks back, the orb and frosted glass bubble physically pulse, glow, and animate a live **AI Vocal Resonance Wave** synced to the synthesized speech WAV.
   - Once finished speaking (after your configured delay), the widget automatically slides **upward and out of the desktop** and pauses all WebGL shaders (`0.0%` idle CPU/GPU usage). Hovering the bubble or playing an embedded video pauses auto-retract automatically.

---

## Quick Launch

### Windows 10 / Windows 11
- Double-click **`J.A.R.V.I.S.-Windows-x64.exe`** or **`launch_jarvis_windows.bat`**.
- Build from source: `.\build_jarvis_windows.ps1`

### macOS
- Double-click **`J.A.R.V.I.S..app`** or **`launch_jarvis.command`**.
- Build from source: `./build_jarvis.sh`

---

## Configuration (`Cmd + ,` on macOS / `Ctrl + ,` on Windows / Tray Menu)
- **Rename Assistant:** Change `Assistant Name` (updates the `"Hej <name>"` wake word, notifications, and AI persona immediately).
- **Gemini API Key:** Paste your Gemini key (`AIza...`) for direct multimodal voice audio understanding (`gemini-2.5-flash` with `thinkingBudget: 0` fast path), Swedish/English auto-language replies, and tool calling.
- **Visual Recon & Rich Embeds:** Ask to search for any image to display a 3-column grid + native desktop notification, or ask for topics/links/YouTube/Spotify to render rich OpenGraph cards and inline players right inside the bubble.

---

## Shortcuts
| Windows | macOS | Action |
| --- | --- | --- |
| Hold `Right Shift` | Hold `Right Shift` | Global Push-to-Talk |
| `Ctrl + Space` / `Alt + Space` | `Ctrl + Space` / `Opt + Space` | Summon & Listen / Retract |
| `Ctrl + ,` | `Cmd + ,` | Open Assistant Name & Gemini Settings |
| `Ctrl + K` | `Cmd + K` | Open Voice Commands Reference |
| `Esc` `Esc` *(within 0.9s)* | `Esc` `Esc` *(within 0.9s)* | Emergency Stop active task & voice |
