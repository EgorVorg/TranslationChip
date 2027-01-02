# TranslationChip

Windows overlay that shows live English subtitles of Discord audio and, optionally, Russian
translations. It captures the playback audio of a chosen application, runs TinyASR locally for
speech recognition, translates finalized sentences with OPUS-MT (CTranslate2 INT8) and draws the
result in a transparent, click-through overlay above borderless games.

Everything runs locally. There is no cloud service, no recording and no history.

## Requirements

- Windows 10 version 2004 or newer (per-process WASAPI loopback)
- [WebView2](https://developer.microsoft.com/microsoft-edge/webview2/)
- [Node.js](https://nodejs.org/) and npm
- [Git](https://git-scm.com/) (to clone the TinyASR dependency)
- Rust **1.90 or newer** (the Tauri global-shortcut and single-instance plugins require it)
- Python 3.12 via [uv](https://docs.astral.sh/uv/) for the one-time native and model preparation
- Visual Studio 2022 Build Tools with the "Desktop development with C++" workload (for the C++
  translation shim, built by `scripts/prepare-native.ps1`)

## Preparation (once)

### TinyASR

The speech recognizer is a git-ignored path dependency in `tinyasr/`, taken from commit `c2e03f2`
of [dkaraush/tinyasr](https://github.com/dkaraush/tinyasr). Clone that revision into the repository
root before building:

```powershell
git clone https://github.com/dkaraush/tinyasr.git tinyasr
git -C tinyasr checkout c2e03f2
```

The TinyASR model downloads in `prepare-models.ps1` are pinned to the same commit.

### Native translation shim

The C++ translation shim in `src-tauri/native` wraps CTranslate2 and SentencePiece. It does not use
vcpkg: `scripts/prepare-native.ps1` prepares the dependencies in the git-ignored `.native/`
directory.

```powershell
.\scripts\prepare-native.ps1
```

The script installs the CTranslate2 4.9.5 runtime DLLs from the official Python wheel, downloads the
matching headers, generates `ctranslate2.lib` from the DLL exports, and builds the static
SentencePiece 0.1.99 library from source with CMake 3.31.10 (from `scripts/.venv`) and the Visual
Studio 2022 Build Tools. It needs network access. `cargo build` then builds `ct2_shim.dll` and
copies `ct2_shim.dll`, `ctranslate2.dll` and `libiomp5md.dll` next to the development executable.

### Models

```powershell
.\scripts\prepare-models.ps1
.\scripts\prepare-models.ps1 -Check
```

`-Check` verifies that the models are present and that the downloaded TinyASR files match the
pinned SHA-256 hashes.

`prepare-models.ps1` downloads the TinyASR `en-ru-uk.tzf` and `silero_vad.onnx` models and converts
`Helsinki-NLP/opus-mt-en-ru` to an INT8 CTranslate2 model. The TinyASR downloads are pinned to
commit `c2e03f2` and checked against known SHA-256 hashes. Models go to
`%APPDATA%\com.translationchip.desktop\models` by default; pass `-OutDir` to choose another
directory. For the repository's real-model tests, prepare them under the git-ignored `models/`
directory:

```powershell
.\scripts\prepare-models.ps1 -OutDir models
```

The application uses the chosen directory, or `TRANSLATIONCHIP_MODELS_DIR` when the environment
variable is set. Preparation needs network access; the application itself runs offline once the
models are present.

If PowerShell blocks local scripts because of the execution policy, run them with a process-scoped
bypass, for example:

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\prepare-native.ps1
```

Translate one sentence directly with the probe (needs the prepared models and native shim):

```powershell
cd src-tauri
cargo run --bin translate_probe -- "Hello, how are you?"
```

## Running

```powershell
npm install
npm run tauri dev
```

The dev profile compiles the CPU-heavy TinyASR dependency with optimizations, so live
captions keep up during development. For the production frontend and the fastest build,
use `npm run tauri build` (or `npm run tauri dev -- --release`).

Build the frontend only:

```powershell
npm run build
```

The app starts in the tray. With no saved audio source it opens the settings window. If the saved
source is running and the required models are present and load successfully, capture starts
silently and only the overlay is shown; if the saved source is not running or the models fail to
load, the settings window opens instead.

## Usage

1. Start a Discord call (or any application playing audio).
2. Open the settings window from the tray ("Settings") if it is not already open.
3. In **Audio source**, pick the application and playback device to caption and click **Refresh** if
   needed.
4. Adjust the other sections:
   - **Translation** — *Translate to Russian*. With it on, finalized lines are translated; with it
     off, finalized lines stay in English. Preliminary lines are always English.
   - **Subtitles** — font size, preliminary opacity, number of visible final lines, line lifetime
     on screen, *Fixed caption box* and monitor. In the default fit-text mode (the switch off),
     the overlay position (bottom/top center and four corners) is available and the backdrop
     grows with the text. In fixed-box mode, the box position and size are set with **Edit
     box…** (see below). *Primary monitor* follows the system's primary display; pick a named
     monitor to pin the overlay to it.
   - **Performance** — transcription threads (1–8) and *Low CPU mode*.
   - **Models** — model status, models folder, and buttons to open the folder or re-check.
5. Click **Save** to persist settings, or **Start** to save the current controls and begin
   captioning. **Stop** ends capture. **Preview subtitles** shows a sample snapshot without
   capturing anything.
6. While capture runs, the overlay shows preliminary English text and finalized lines (Russian
   with translation on, English with it off). The newest final line is brightest.
7. Closing the settings window hides it to the tray; the app keeps running. Use the tray menu
   (*Toggle overlay*, *Settings*, *Quit*) or **Ctrl+Shift+O** to toggle the overlay.

Most settings take effect on the next **Save** (the subtitle line limit and the translation toggle
also update lines that are already on screen). Transcription threads and **Low CPU mode** apply to
the next recognition session, so they take effect on the next **Start**. **Start** saves the current
controls first, so unsaved edits are not lost.

Capture follows the selected application's process tree: all audio played by that application and
its child processes is captured. The selected playback device identifies the source, supplies the
audio format and is used to detect default-device changes; it does not limit capture to audio routed
to that device.

The overlay is transparent when there is nothing to show, click-through, always on top, does not
take focus, and is hidden from the taskbar and Alt+Tab. In the default fit-text mode, its window is
sized to the rendered subtitle stack, including wrapped lines, and capped to the monitor, so long
sentences stay fully visible up to the usable screen height. The window width is also capped to the
monitor's usable width. Top and bottom presets anchor the stack to that edge, and left and right
presets align it to that side.

**Fixed caption box.** Turn on *Fixed caption box* in **Subtitles** and click **Edit box…**. The
editor opens full-screen on the selected monitor with a dashed box and the subtitle sample. Drag
the box to move it, drag its bottom-right corner to resize it, then click **Apply** or press Enter
to save; **Cancel**, Esc, or closing the editor with Alt+F4 discards the changes. The editor is
modal: the settings window and the normal overlay are hidden while it is open. When it closes, the
settings window returns and the overlay returns to its previous visibility. Tray *Settings* and
*Toggle overlay*, Ctrl+Shift+O, and a second launch of the app are ignored while the editor is
open; tray *Quit* still exits. **Edit box…** saves the current controls before opening, so unsaved
edits to the other subtitle controls are kept.

In this mode the overlay window is the box itself. Text keeps the configured font size, wraps
inside the box and is clipped at the top: the newest final lines and the preliminary line stay
visible at the bottom, and older final lines drop off. The text is left-aligned. The box is not
drawn when there is no text. *Position* is hidden because the box position is set in the editor;
*Monitor* remains and selects the monitor for both the overlay and the editor. To move the box to
another monitor, select that monitor and open **Edit box…** again. Font size, preliminary opacity,
visible final lines and line lifetime apply in both modes.

## Limitations (v1)

- The overlay does not appear over **exclusive fullscreen** games; use borderless-windowed or
  windowed mode.
- Browser audio is captured per application, so all tabs of the browser are mixed together.
  Selecting a specific browser tab requires a Chrome extension and is planned for a later phase.
- **Speakers can cause echo in voice calls.** TranslationChip never captures your microphone, but
  if you use speakers for a call, other participants may hear the call audio through your
  microphone. Headphones avoid this.
- Speech recognition is English; translation is English → Russian. No other languages are
  supported.
- Free-form dragging of the live overlay is not available. In fit-text mode the overlay uses six
  position presets and a monitor selector; in fixed-box mode the box is positioned and resized in
  the separate **Edit box…** editor.
- In fixed-box mode the font size is fixed: there is no automatic shrinking and no scrolling.
  Text wraps inside the box and older final lines are clipped at the top, so only the lines that
  fit and the preliminary line stay visible. The box is not drawn when there is no text.
- The editor opens only on the selected monitor; the box cannot be dragged to another monitor
  inside the editor. To move it, select the other monitor in the settings and open **Edit box…**
  again.
- The box must stay at least 24 px from the monitor edges, defaults to 1200 × 240 px, and can be
  resized down to 320 × 80 px. On a smaller monitor it is limited to the usable area.
- Speech recognition runs on the CPU. The dev profile optimizes TinyASR, but a busy machine can
  still fall behind; increase **Transcription threads** in Performance or use a release build.
  Audio that arrives faster than the recognizer can process is dropped to keep latency bounded.

## Privacy

- All recognition and translation run locally. The application makes no network requests at
  runtime; network access is only needed for the one-time preparation scripts.
- Nothing is recorded and no conversation history is kept. The only data on disk is
  `settings.json` (in `%APPDATA%\com.translationchip.desktop`) and the prepared models.
- The user interface (settings, tray, statuses, error messages) is English-only.

## Testing

From the repository root, run the Rust unit tests:

```powershell
cd src-tauri
cargo test --offline
```

The ignored real-model tests need the prepared native shim and models. Also starting from the
repository root, prepare the models under `models/` and point the tests at that directory:

```powershell
.\scripts\prepare-models.ps1 -OutDir models
$env:TRANSLATIONCHIP_MODELS_DIR = (Resolve-Path .\models).Path
cd src-tauri
cargo test --offline -- --ignored --test-threads=1
```

Frontend layout helper tests (from the repository root):

```powershell
npm test
```

Types and frontend build (from the repository root):

```powershell
npm run check
npm run build
```

`--offline` works when the Cargo cache already holds the dependencies; omit it if you need to
fetch them.

## Manual verification checklist

These checks need the real desktop session and the prepared models/native shim; they cannot run
headless.

- [ ] **Tray:** launch without a saved source → settings window opens. Close it → the app stays in
      the tray. Tray *Toggle overlay* shows/hides the overlay; *Settings* restores the window;
      *Quit* exits the app and stops capture.
- [ ] **Hotkey:** Ctrl+Shift+O toggles the overlay (one toggle per key press). If another app owns
      the shortcut, the tray toggle still works.
- [ ] **Auto-start:** with a saved, running audio source and models present, relaunch → capture
      starts without opening the settings window and the overlay appears. With the saved source
      closed, relaunch → the settings window opens.
- [ ] **Overlay:** while capturing, preliminary English and finalized lines appear. The overlay
      stays above a borderless game, clicks pass through to the game, it is not in the taskbar or
      Alt+Tab, and it never takes focus. With no lines, nothing is drawn (fully transparent).
- [ ] **Large subtitles / alignment:** set font size 48 and visible final lines 5, Save, then
      capture or preview speech: five final lines plus the preliminary line are fully visible
      without clipping. A top preset puts the subtitles at the top of the screen and a bottom
      preset at the bottom. A left preset aligns the backdrop to the left edge and a right preset
      to the right edge, not to the center of the overlay window.
- [ ] **Wrapped long sentences:** with the default 28 px font and one visible final line, preview
      or capture a sentence long enough to wrap onto several lines (for example a long Discord
      message) together with a preliminary line. Every wrapped line and the preliminary line stay
      fully visible with no line clipped at the top or bottom, in both a top and a bottom preset.
      Repeat with a 48 px font and five visible final lines.
- [ ] **Fixed caption box:** turn on *Fixed caption box*, Save, and click **Preview subtitles**;
      then repeat while capturing. The sample or live text renders inside the fixed box at the
      chosen font size. As text accumulates, the box size and position do not change. The newest
      final lines and the preliminary line stay visible at the bottom; older final lines are
      clipped at the top. The font does not shrink and the text is left-aligned. With no lines and
      no preliminary text, the box and its backdrop are not drawn (fully transparent).
- [ ] **Edit box:** with *Fixed caption box* on, show the overlay (start capturing or click
      **Preview subtitles**), then click **Edit box…** → the full-screen editor opens on the
      selected monitor with the sample box, while the settings window and normal overlay are
      hidden. Drag the box and resize it from the bottom-right corner; it stops at the 24 px
      margins, the 320 × 80 px minimum, and the monitor edge. Click **Apply** or press Enter → the
      editor closes, the settings window returns with the new `W × H px` size, and the overlay
      returns to its previous visibility with the new box. Repeat and try **Cancel**, Esc and
      Alt+F4 → each closes the editor without applying the box geometry, and the settings window
      and overlay return. After leaving the editor, the overlay is click-through and always on top
      again.
- [ ] **Edit box modality:** while the editor is open, tray *Settings* and *Toggle overlay*,
      Ctrl+Shift+O, and a second launch of the app do not show the settings window or toggle the
      overlay. Tray *Quit* still exits.
- [ ] **Fit-text mode:** turn off *Fixed caption box* and Save → *Position* is visible again and
      **Edit box…** disappears. Preview and capture still use the auto-height backdrop, centered
      text, and the six position presets as before.
- [ ] **Mode switching:** switch *Fixed caption box* on and off and Save while capture is running →
      the display changes without restarting capture or losing the current subtitle state.
- [ ] **Start/Stop and failures:** Start with a selected source begins capture and shows the
      overlay; Stop ends capture (status returns to Stopped). Starting with a missing or corrupt
      model, or with a dead source, shows a clear status/error and does not leave capture running.
      With a saved source and a corrupt model, auto-start opens the settings window instead of
      capturing silently.
- [ ] **Editor during capture:** start captioning, then open **Edit box…**. Capture keeps running;
      the editor shows the sample rather than live subtitles. After leaving the editor, live
      captions appear on the overlay again and the status still reads `Running: <process>`.
- [ ] **Translation toggle:** with translation on, final lines show Russian. Toggle it off and
      Save → pending "…" lines immediately become English and later finals stay English. Toggle it
      back on and Save → later finals translate to Russian.
- [ ] **Secondary monitor:** with two monitors, pick the secondary monitor and each position
      preset, Save → the overlay moves to that monitor and anchor. Select *Primary monitor* → it
      follows the system primary. Disconnect the selected monitor and Save → it falls back to the
      primary.
- [ ] **Fixed box monitors and DPI:** with two monitors at different scales (for example 100% and
      150%), select the second monitor with *Fixed caption box* on and open **Edit box…** → the
      editor covers that monitor and the sample box appears there. Drag the box against each edge
      and resize it to the minimum; it stops at the 24 px margins and 320 × 80 px. Apply and
      preview → the overlay box matches the editor sample in position and size on that monitor.
      Disconnect the selected monitor and click Save, then open the editor again → the box is
      clamped inside the primary monitor. Select another monitor and open **Edit box…** again →
      the editor opens on the newly selected monitor with the box clamped to it.
- [ ] **Discord on a communications endpoint:** make the headset/call device the default
      communications device, start a Discord call using it, refresh the source list → Discord
      appears for that endpoint; Start captions the call audio.
- [ ] **Source process exit:** while capturing, close Discord (or kill the source process) →
      status shows a clear error and capture stops. Relaunch Discord and Start again → capture
      resumes for the new process.
- [ ] **Persistence:** change font size, opacity, line count, lifetime, position, monitor,
      translation, threads and low-CPU mode, Save, quit and relaunch → all settings are restored.
- [ ] **Fixed box persistence and old settings:** in fixed-box mode, move or resize the box, Apply,
      quit and relaunch → the mode and box size/position are restored. A `settings.json` written
      before this feature (without `caption_style` or `box_*` fields) still loads with its old
      values; the app starts in fit-text mode and can switch to the fixed box without losing the
      other settings.
- [ ] **Offline:** with everything prepared, disconnect the network and run a full capture →
      recognition, translation and overlay still work.

## Stack

- Tauri 2 (Rust), app identifier `com.translationchip.desktop`
- Svelte 5 + SvelteKit (static adapter, SPA mode; `ssr = false`, `prerender = true`)
- Tailwind CSS v4 via `@tailwindcss/vite`
- shadcn-svelte, initialized with preset `b6ZR0yFgO` (style `lyra`, base color `olive`, icon library
  `phosphor`, font Space Grotesk)

Installed UI components live in `src/lib/components/ui`: `badge`, `button`, `card`, `label`,
`select`, `separator`, `slider`, and `switch`. Add more with:

```powershell
npx shadcn-svelte@latest add <component>
```

## Project layout

- `src/` — SvelteKit frontend; the settings window is labelled `main`, the overlay `overlay`, and
  the caption box editor `overlay-edit`
- `src-tauri/` — Tauri Rust application
- `src-tauri/native/` — C ABI shim around CTranslate2 and SentencePiece
- `scripts/` — native and model preparation scripts
- `.native/` — git-ignored prepared CTranslate2/SentencePiece dependencies (`prepare-native.ps1`)
- `src-tauri/capabilities/default.json` — capabilities for the `main`, `overlay` and `overlay-edit`
  windows
- `tinyasr/` — git-ignored TinyASR path dependency (clone commit `c2e03f2` of
  `dkaraush/tinyasr`; see Preparation)

All user-facing interface text is in English.

## Acknowledgements

- [TinyASR](https://github.com/dkaraush/tinyasr) — speech recognition
- [CTranslate2](https://github.com/OpenNMT/CTranslate2) — inference runtime
- [SentencePiece](https://github.com/google/sentencepiece) — tokenization
- [OPUS-MT en→ru](https://huggingface.co/Helsinki-NLP/opus-mt-en-ru) — translation model
- [Tauri](https://tauri.app/), [Svelte](https://svelte.dev/), [shadcn-svelte](https://www.shadcn-svelte.com/) — application framework and UI
