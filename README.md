# TranslationChip

Windows overlay that shows live subtitles of Discord audio. Preliminary lines are the English
original; finalized lines are the Russian translation (or the English original when translation is
off).

This repository currently contains the application scaffold: Tauri 2, Svelte 5 (SvelteKit with the
static adapter), Tailwind CSS v4, and shadcn-svelte.

## Requirements

- Windows 10 2004 or newer
- [WebView2](https://developer.microsoft.com/microsoft-edge/webview2/)
- [Node.js](https://nodejs.org/) and npm
- Rust 1.85 or newer (the crate uses edition 2024)
- Python 3.12 and [uv](https://docs.astral.sh/uv/) for the one-time native and model preparation
- Visual Studio 2022 Build Tools with the "Desktop development with C++" workload (for the C++
  translation shim)

## Native prerequisites and models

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

Then prepare the models:

```powershell
.\scripts\prepare-models.ps1
.\scripts\prepare-models.ps1 -Check
```

`prepare-models.ps1` downloads the TinyASR `en-ru-uk.tzf` and `silero_vad.onnx` models and converts
`Helsinki-NLP/opus-mt-en-ru` to an INT8 CTranslate2 model. Models go to
`%APPDATA%\com.translationchip.desktop\models` by default; pass `-OutDir` to choose another
directory. The application uses that directory, or `TRANSLATIONCHIP_MODELS_DIR` when the environment
variable is set. Preparation needs network access; the application itself runs offline once the
models are present.

If PowerShell blocks local scripts because of the execution policy, run them with a process-scoped
bypass, for example:

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\prepare-native.ps1
```

Translate one sentence directly with the probe:

```powershell
cd src-tauri
cargo run --bin translate_probe -- "Hello, how are you?"
```

## Getting started

```powershell
npm install
npm run tauri dev
```

Build the frontend only:

```powershell
npm run build
```

Run the Rust tests in `src-tauri`:

```powershell
cd src-tauri
cargo test
cargo test -- --ignored
```

The ignored test and `translate_probe` need the prepared models and the native shim.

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

- `src/` — SvelteKit frontend; the main window is labelled `main`
- `src-tauri/` — Tauri Rust application
- `src-tauri/native/` — C ABI shim around CTranslate2 and SentencePiece
- `scripts/` — native and model preparation scripts
- `.native/` — git-ignored prepared CTranslate2/SentencePiece dependencies (`prepare-native.ps1`)
- `src-tauri/capabilities/default.json` — capabilities for the `main` and `overlay` windows
- `tinyasr/` — git-ignored TinyASR path dependency (not part of this scaffold commit)

All user-facing interface text is in English.
