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
     on screen, overlay position (bottom/top center and four corners) and monitor. *Primary
     monitor* follows the system's primary display; pick a named monitor to pin the overlay to it.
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
take focus, and is hidden from the taskbar and Alt+Tab. Its window is sized to the rendered subtitle
stack, including wrapped lines, and capped to the monitor, so long sentences stay fully visible up
to the usable screen height. The window width is also capped to the monitor's usable width. Top and
bottom presets anchor the stack to that edge, and left and right presets align it to that side.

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
- Free-form overlay dragging is not available: the overlay uses six position presets and a monitor
  selector.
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
- [ ] **Start/Stop and failures:** Start with a selected source begins capture and shows the
      overlay; Stop ends capture (status returns to Stopped). Starting with a missing or corrupt
      model, or with a dead source, shows a clear status/error and does not leave capture running.
      With a saved source and a corrupt model, auto-start opens the settings window instead of
      capturing silently.
- [ ] **Translation toggle:** with translation on, final lines show Russian. Toggle it off and
      Save → pending "…" lines immediately become English and later finals stay English. Toggle it
      back on and Save → later finals translate to Russian.
- [ ] **Secondary monitor:** with two monitors, pick the secondary monitor and each position
      preset, Save → the overlay moves to that monitor and anchor. Select *Primary monitor* → it
      follows the system primary. Disconnect the selected monitor and Save → it falls back to the
      primary.
- [ ] **Discord on a communications endpoint:** make the headset/call device the default
      communications device, start a Discord call using it, refresh the source list → Discord
      appears for that endpoint; Start captions the call audio.
- [ ] **Source process exit:** while capturing, close Discord (or kill the source process) →
      status shows a clear error and capture stops. Relaunch Discord and Start again → capture
      resumes for the new process.
- [ ] **Persistence:** change font size, opacity, line count, lifetime, position, monitor,
      translation, threads and low-CPU mode, Save, quit and relaunch → all settings are restored.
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

- `src/` — SvelteKit frontend; the settings window is labelled `main`, the overlay `overlay`
- `src-tauri/` — Tauri Rust application
- `src-tauri/native/` — C ABI shim around CTranslate2 and SentencePiece
- `scripts/` — native and model preparation scripts
- `.native/` — git-ignored prepared CTranslate2/SentencePiece dependencies (`prepare-native.ps1`)
- `src-tauri/capabilities/default.json` — capabilities for the `main` and `overlay` windows
- `tinyasr/` — git-ignored TinyASR path dependency (clone commit `c2e03f2` of
  `dkaraush/tinyasr`; see Preparation)

All user-facing interface text is in English.

## Acknowledgements

- [TinyASR](https://github.com/dkaraush/tinyasr) — speech recognition
- [CTranslate2](https://github.com/OpenNMT/CTranslate2) — inference runtime
- [SentencePiece](https://github.com/google/sentencepiece) — tokenization
- [OPUS-MT en→ru](https://huggingface.co/Helsinki-NLP/opus-mt-en-ru) — translation model
- [Tauri](https://tauri.app/), [Svelte](https://svelte.dev/), [shadcn-svelte](https://www.shadcn-svelte.com/) — application framework and UI
