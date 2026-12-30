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
```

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
- `src-tauri/capabilities/default.json` — capabilities for the `main` and `overlay` windows
- `tinyasr/` — git-ignored TinyASR path dependency (not part of this scaffold commit)

All user-facing interface text is in English.
