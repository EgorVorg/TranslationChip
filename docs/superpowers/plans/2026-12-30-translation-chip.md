# TranslationChip Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Windows-приложение с оверлеем, которое в реальном времени показывает субтитры речи собеседников из Discord: предварительные — английский оригинал, окончательные — перевод на русский (или оригинал, если перевод выключен).

**Architecture:** Один процесс Tauri 2. Rust-бэкенд: per-process WASAPI loopback → 16 кГц mono → TinyASR (Rust-крейт) → состояние субтитров → OPUS-MT en→ru через CTranslate2 INT8 (C++ FFI) → Tauri-события. Два окна: settings и прозрачный клико-сквозной overlay; фронтенд Svelte 5 + shadcn-svelte.

**Tech Stack:** Rust 1.85+, Tauri 2, Svelte 5 (SvelteKit static), shadcn-svelte (preset `b6ZR0yFgO`), TinyASR (path-зависимость `tinyasr/`), CTranslate2 + SentencePiece (C++ шим, CMake + vcpkg), windows crate (WASAPI), crossbeam-channel, serde, tauri-plugin-global-shortcut, tauri-plugin-single-instance.

**Spec:** docs/superpowers/specs/2026-12-30-translation-chip-design.md

## Global Constraints

- Только Windows 10 2004+; macOS/Linux — нет.
- Весь текст интерфейса (настройки, трей, статусы, подписи, ошибки) — только на английском.
- Tauri 2, Svelte 5, shadcn-svelte с пресетом `b6ZR0yFgO`.
- Rust 1.85+ (TinyASR использует edition 2024).
- TinyASR — path-зависимость `tinyasr/` (клон dkaraush/tinyasr, коммит c2e03f2), язык сессии `"en"`; окончательные = `Event::Commit`, предварительные = `Event::Partial`, `Event::Eou` — диагностика; свои VAD/эндпоинтинг не пишем; `tinypar`/`tinylid` не грузим.
- OPUS-MT en→ru (`Helsinki-NLP/opus-mt-en-ru`), CTranslate2 INT8, SentencePiece; перевод только по `Commit`; C++ FFI только для CTranslate2 + SentencePiece.
- Захват только системного звука выбранного приложения; микрофон не захватываем.
- В рантайме сеть не нужна; история/запись не сохраняются; на диске — только настройки и модели.
- Оверлей: прозрачный, always-on-top, клики сквозь, без фокуса, не в taskbar/alt-tab; поверх borderless-windowed, не поверх exclusive fullscreen.
- Дефолты: перевод вкл; 3 финальные строки; 12 с; низ по центру; основной монитор; шрифт 28 px; прозрачность предварительной строки 0.55; 2 потока ASR; `low_cpu` выкл.
- Модели: `%APPDATA%\com.translationchip.desktop\models` (переопределение env `TRANSLATIONCHIP_MODELS_DIR`).
- Тесты: `cargo test` в `src-tauri`; фронтенд проверяется вручную; коммит на задачу.

## Review Focus

1. **Тишина/шум вместо речи** — субтитров быть не должно (никаких пустых/мусорных финалов). Тест: 5 с нулей в `Session` не дают `Commit` (задача 7).
2. **Перевод недоступен или упал** — финалы остаются на английском, статус `Failed`, приложение не падает; в настройках видно, что модели нет. Тест: `apply_translation(id, Err(...))` (задача 7).
3. **Discord на не-дефолтном эндпоинте** — список источников видит сессии со всех render-эндпоинтов, захват идёт с сохранённого эндпоинта. Проверка: ручная, Discord на communications-устройстве (задача 5).
4. **Процесс-источник завершился / сменилось устройство вывода** — захват останавливается со статусом `Error`, приложение не виснет. Проверка: убить Discord во время захвата (задачи 6 и 8).
5. **Второй монитор / масштабирование** — оверлей на выбранном мониторе, не обрезан. Тест: `compute_overlay_position` с offset-монитором (задача 3); ручная проверка (задача 9).

## File Structure

```
src-tauri/
  build.rs                 # tauri_build + CMake для ct2_shim, копирование DLL
  vcpkg.json               # зависимости шима: ctranslate2, sentencepiece
  native/                  # C++ шим CTranslate2 + SentencePiece
  src/
    main.rs                # точка входа
    lib.rs                 # setup: окна, трей, хоткей, воркеры, команды
    commands.rs            # Tauri-команды
    state.rs               # AppState, StatusInner, CaptureStatus
    settings.rs            # Settings, load/save
    models.rs              # пути и проверка моделей
    overlay.rs             # окно оверлея, позиция, видимость
    tray.rs                # трей
    audio/{mod,sessions,capture,resample}.rs
    asr/mod.rs             # AsrWorker, join_words
    subtitle/{mod,actor}.rs
    translate/{mod,ffi,worker}.rs
    bin/{capture_probe,asr_probe,translate_probe}.rs
  src/
    routes/+page.svelte    # выбор вьюхи по label окна
    lib/ipc.ts             # типы + invoke/listen
    lib/subtitle-store.svelte.ts
    lib/settings-store.svelte.ts
    lib/components/overlay/*
    lib/components/settings/*
scripts/
  prepare-models.ps1
  convert_opus_mt.py
  make-fixture.ps1
fixtures/hello.wav
models/                    # gitignored, готовится скриптом
tinyasr/                   # gitignored, path-зависимость
```

---

### Task 1: Скаффолд Tauri 2 + Svelte 5 + shadcn-svelte

**Files:**
- Create: `package.json`, `svelte.config.js`, `vite.config.ts`, `tsconfig.json`, `src/app.html`, `src/routes/+layout.ts`, `src/routes/+page.svelte`, `src/app.css`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`, `src-tauri/build.rs`, `src-tauri/src/main.rs`, `src-tauri/src/lib.rs`, `src-tauri/capabilities/default.json`, `src-tauri/icons/*`, `.gitignore`, `README.md`.

**Interfaces:**
- Produces: Tauri-приложение с identifier `com.translationchip.desktop`; главное окно label `main`; `npm run build` и `cargo test` в `src-tauri` работают.

- [ ] **Step 1: git init и .gitignore**

`git init` в корне. `.gitignore`: `.worktrees/`, `node_modules/`, `build/`, `.svelte-kit/`, `src-tauri/target/`, `models/`, `tinyasr/`, `scripts/.venv/`, `src-tauri/native/build/`, `src-tauri/native/ct2_shim.dll`, `*.log`.

- [ ] **Step 2: Скаффолд Tauri + Svelte**

`npm create tauri-app@latest` во временной папке (шаблон svelte-ts, npm, identifier `com.translationchip.desktop`), перенести файлы в корень, удалить временную папку. В `src-tauri/tauri.conf.json`: `productName: "TranslationChip"`, `identifier: "com.translationchip.desktop"`, главное окно `label: "main"`, `title: "TranslationChip"`, `width: 860`, `height: 720`.

- [ ] **Step 3: shadcn-svelte с пресетом**

`npx shadcn-svelte@latest init --preset b6ZR0yFgO`; затем `npx shadcn-svelte@latest add button switch select slider card label badge`. Если CLI не принимает `--preset`, применить тему пресета вручную и записать это в README.

- [ ] **Step 4: Очистить шаблон**

`src/routes/+layout.ts`: `export const ssr = false; export const prerender = true;`. `+page.svelte` — минимальная заглушка. `src/app.css` — токены shadcn. Удалить примеры из шаблона. `capabilities/default.json`: окна `["main", "overlay"]`, permissions `["core:default"]`.

- [ ] **Step 5: Проверка и коммит**

Run: `npm install && npm run build` — успех; `cd src-tauri && cargo test` — успех; `npm run tauri dev` — открывается окно (вручную).
Commit: `git add -A && git commit -m "chore: scaffold Tauri 2 + Svelte 5 + shadcn-svelte"`

---

### Task 2: Модели, CTranslate2-шим и воркер перевода

**Files:**
- Create: `scripts/prepare-models.ps1`, `scripts/convert_opus_mt.py`, `src-tauri/vcpkg.json`, `src-tauri/native/CMakeLists.txt`, `src-tauri/native/ct2_shim.h`, `src-tauri/native/ct2_shim.cpp`, `src-tauri/src/models.rs`, `src-tauri/src/translate/mod.rs`, `src-tauri/src/translate/ffi.rs`, `src-tauri/src/translate/worker.rs`, `src-tauri/src/bin/translate_probe.rs`.
- Modify: `src-tauri/Cargo.toml`, `src-tauri/build.rs`, `src-tauri/src/lib.rs`, `src-tauri/tauri.conf.json`.

**Interfaces:**
- Produces:
  - `models::{ModelPaths, ModelStatus, resolve_models_dir, default_app_data_dir, paths, check}`
  - `translate::{Translator, Ct2Translator, TranslationHandle, TranslateJob, TranslationResult, spawn_translation_worker, spawn_translation_worker_with}`
  - `Ct2Translator::new(model_dir: &Path, threads: usize) -> Result<Self, String>`, `Ct2Translator::translate(&self, text: &str) -> Result<String, String>`
  - FFI: `ct2_shim_create`, `ct2_shim_free`, `ct2_shim_translate`, `ct2_shim_free_string`
  - Раскладка моделей: `en-ru-uk.tzf`, `silero_vad.onnx`, `opus-mt-en-ru-ct2/{model.bin,config.json,source.spm,target.spm}`.

- [ ] **Step 1: Скрипты подготовки моделей**

`scripts/convert_opus_mt.py`:

```python
from ctranslate2.converters import TransformersConverter
import sys

out = sys.argv[1]
conv = TransformersConverter(
    "Helsinki-NLP/opus-mt-en-ru",
    copy_files=["source.spm", "target.spm"],
)
conv.convert(out, quantization="int8", force=True)
```

`scripts/prepare-models.ps1`: параметры `-OutDir` (по умолчанию `%APPDATA%\com.translationchip.desktop\models`), `-Check`, `-Python` (по умолчанию `python`). Скачивает `en-ru-uk.tzf.gz` и `silero_vad.onnx.gz` с `https://raw.githubusercontent.com/dkaraush/tinyasr/main/models/`, распаковывает gzip; создаёт venv `scripts/.venv` и ставит `ctranslate2 transformers sentencepiece torch`; запускает `convert_opus_mt.py` в `opus-mt-en-ru-ct2`. `-Check` только проверяет наличие файлов и печатает итог. Если у системного Python нет колёс для конвертации, использовать Python 3.12 (`py -3.12` / `uv`).

Run: `pwsh scripts/prepare-models.ps1`; затем `pwsh scripts/prepare-models.ps1 -Check` — все три пункта присутствуют.

- [ ] **Step 2: Тесты для `models` и воркера перевода**

`models.rs`:

```rust
#[test]
fn check_reports_missing_files() {
    let dir = std::env::temp_dir().join(format!("tc-models-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let s = check(&dir);
    assert!(!s.asr && !s.vad && !s.ct2);
    assert_eq!(s.missing.len(), 3);
    std::fs::write(dir.join("en-ru-uk.tzf"), b"x").unwrap();
    assert!(check(&dir).asr);
    std::fs::remove_dir_all(&dir).unwrap();
}
```

`translate/worker.rs`:

```rust
struct Echo;
impl Translator for Echo {
    fn translate(&self, text: &str) -> Result<String, String> { Ok(format!("ru:{text}")) }
}

#[test]
fn worker_returns_result_with_id() {
    let (tx, rx) = crossbeam_channel::unbounded();
    let handle = spawn_translation_worker_with(
        Box::new(|| Ok(Box::new(Echo) as Box<dyn Translator>)), tx);
    handle.send(TranslateJob { id: 7, text: "hi".into() });
    let r = rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(r, TranslationResult { id: 7, result: Ok("ru:hi".into()) });
}

#[test]
fn worker_reports_model_failure() {
    let (tx, rx) = crossbeam_channel::unbounded();
    let handle = spawn_translation_worker_with(
        Box::new(|| Err("no model".into())), tx);
    handle.send(TranslateJob { id: 1, text: "x".into() });
    assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap().result, Err("no model".into()));
}
```

Run: `cd src-tauri && cargo test worker_ models::` — FAIL (типов/функций нет).

- [ ] **Step 3: Реализовать `models` и воркер**

`models.rs`: `default_app_data_dir()` = `%APPDATA%\com.translationchip.desktop`; `resolve_models_dir(app_data_dir)` уважает `TRANSLATIONCHIP_MODELS_DIR`; `paths(dir)` → `ModelPaths { asr, vad, ct2 }`; `check(dir)` → `ModelStatus { dir, asr, vad, ct2, missing }`. Воркер: поток, ленивая фабрика `Box<dyn FnOnce() -> Result<Box<dyn Translator>, String> + Send>`, при ошибке фабрики каждый job получает ту же ошибку; результат — `TranslationResult { id, result }` в переданный канал. `TranslationHandle::send(&self, TranslateJob)`.

Run: `cargo test worker_ models::` — PASS.

- [ ] **Step 4: C++-шим и FFI**

`ct2_shim.h` — C-API: `ct2_shim_create(const char*, int threads, char* err, size_t err_len)`, `ct2_shim_free`, `ct2_shim_translate(Ct2Shim*, const char*, char* err, size_t err_len)` (возвращает malloc-строку), `ct2_shim_free_string`. `ct2_shim.cpp`: грузит `ctranslate2::Translator` из `model_dir` (CPU, INT8, `intra_threads = threads`), `sentencepiece::SentencePieceProcessor` для `source.spm`/`target.spm`; encode → `translate_batch` (beam 4) → decode; ошибки в `err`. `CMakeLists.txt`: `add_library(ct2_shim SHARED ct2_shim.cpp)`, линковка с импортируемыми целями ctranslate2/sentencepiece из vcpkg. `vcpkg.json`: зависимости `ctranslate2`, `sentencepiece`, зафиксированный `builtin-baseline`. `build.rs`: `tauri_build::build()`; CMake с `CMAKE_TOOLCHAIN_FILE` из `VCPKG_ROOT` и triplet `x64-windows-static-md`; копировать `ct2_shim.dll` рядом с dev-exe и в `src-tauri/native/ct2_shim.dll`; `cargo:rustc-link-lib=dylib=ct2_shim`. В `tauri.conf.json`: `bundle.resources: ["native/ct2_shim.dll"]`. В `ffi.rs` — безопасная обёртка; строку освобождать через `ct2_shim_free_string`.

```rust
#[test]
#[ignore]
fn translates_hello_when_model_present() {
    let dir = models::paths(&models::resolve_models_dir(&models::default_app_data_dir())).ct2;
    let t = Ct2Translator::new(&dir, 2).unwrap();
    let out = t.translate("Hello, how are you?").unwrap();
    assert!(out.chars().any(|c| ('\u{0400}'..='\u{04FF}').contains(&c)), "got {out}");
}
```

Run: `cargo test translates_hello -- --ignored` — PASS (после сборки шима).

- [ ] **Step 5: Проба и коммит**

`src-tauri/src/bin/translate_probe.rs`: печатает `Ct2Translator::translate` для argv[1]. Run: `cargo run --bin translate_probe -- "Hello, how are you?"` — непустой русский текст.
Commit: `git add -A && git commit -m "feat: OPUS-MT translation via CTranslate2 C++ shim"`

---

### Task 3: Окно оверлея и статичная отрисовка

**Files:**
- Create: `src-tauri/src/overlay.rs`, `src-tauri/src/commands.rs`, `src/lib/ipc.ts`, `src/lib/subtitle-store.svelte.ts`, `src/lib/components/overlay/Overlay.svelte`, `src/lib/components/overlay/SubtitleStack.svelte`, `src/lib/components/overlay/PreliminaryLine.svelte`.
- Modify: `src-tauri/src/lib.rs`, `src/routes/+page.svelte`, `src-tauri/tauri.conf.json`, `src-tauri/capabilities/default.json`.

**Interfaces:**
- Produces: `overlay::OverlayPosition` (`BottomCenter`, `TopCenter`, `BottomLeft`, `BottomRight`, `TopLeft`, `TopRight`; serde snake_case, Default = `BottomCenter`); `overlay::compute_overlay_position(monitor_pos: (i32, i32), monitor_size: (u32, u32), window_size: (u32, u32), position: OverlayPosition, margin: i32) -> (i32, i32)`; `overlay::create_overlay(app: &AppHandle)`; `overlay::set_visible(app: &AppHandle, visible: bool)`; команда `set_overlay_visible(visible: bool)`; фронт: `SubtitleSnapshot { finals: FinalLine[], preliminary: string | null }`, `FinalLine { id, english, russian, status }`, `FinalStatus = "english_only" | "pending" | "translated" | "failed"`.

- [ ] **Step 1: Тест позиционирования**

```rust
#[test]
fn computes_anchor_positions() {
    use OverlayPosition::*;
    let w = (1200, 260);
    assert_eq!(compute_overlay_position((0, 0), (1920, 1080), w, BottomCenter, 24), (360, 796));
    assert_eq!(compute_overlay_position((0, 0), (1920, 1080), w, TopCenter, 24), (360, 24));
    assert_eq!(compute_overlay_position((0, 0), (1920, 1080), w, BottomLeft, 24), (24, 796));
    assert_eq!(compute_overlay_position((0, 0), (1920, 1080), w, BottomRight, 24), (696, 796));
    assert_eq!(compute_overlay_position((1920, 0), (2560, 1440), w, BottomCenter, 24), (2600, 1156));
}
```

Run: `cargo test computes_anchor` — FAIL.

- [ ] **Step 2: Реализовать `overlay.rs`**

Окно `overlay`: `transparent(true)`, `decorations(false)`, `always_on_top(true)`, `skip_taskbar(true)`, `shadow(false)`, `focused(false)`, `resizable(false)`, `visible(false)`, размер 1200×260; URL `WebviewUrl::App("/".into())`. `set_ignore_cursor_events(true)`. На Windows — `WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW` через `SetWindowLongPtrW`. `set_visible(true)` — показ без активации (`SW_SHOWNOACTIVATE`). Команда `set_overlay_visible`. В `lib.rs` — создать окно в setup и зарегистрировать команду.

Run: `cargo test computes_anchor` — PASS.

- [ ] **Step 3: Фронтенд оверлея**

`src/routes/+page.svelte`: `const label = getCurrentWindow().label;` → `label === "overlay"` рендерит `Overlay`, иначе заглушку настроек. `ipc.ts` — типы и `listen<SubtitleSnapshot>("subtitles", ...)`. `subtitle-store.svelte.ts` — `$state` со snapshot, `initSubtitleStore()`. `Overlay.svelte` — финалы стопкой (старше сверху), предварительная строка снизу; фон прозрачный; тень/подложка для читаемости. Кнопка «Preview subtitles» на странице настроек: `emit("subtitles", sample)` + `invoke("set_overlay_visible", { visible: true })`.

- [ ] **Step 4: Ручная проверка и коммит**

Run: `npm run tauri dev`; нажать «Preview subtitles» — оверлей с образцом виден поверх borderless-игры; клики проходят; окна нет в alt-tab; фокус не крадётся.
Commit: `git add -A && git commit -m "feat: transparent click-through subtitle overlay"`

---

### Task 4: Настройки, персистентность и каркас окна настроек

**Files:**
- Create: `src-tauri/src/settings.rs`, `src-tauri/src/state.rs`, `src-tauri/src/audio/mod.rs` (только `AudioSource`), `src/lib/settings-store.svelte.ts`, `src/lib/components/settings/SettingsView.svelte`.
- Modify: `src-tauri/src/lib.rs`, `src-tauri/src/commands.rs`, `src/routes/+page.svelte`.

**Interfaces:**
- Produces: `AudioSource { endpoint_id, endpoint_name, process_name, pid, display_name }` (serde, Clone, PartialEq, Eq); `Settings { source: Option<AudioSource>, translate: bool, font_size: u32, preliminary_opacity: f32, position: OverlayPosition, monitor: Option<String>, max_lines: usize, line_ttl_secs: u64, threads: usize, low_cpu: bool }`; `settings::{load, save, settings_path}`; `AppState { settings: Mutex<Settings> }`; команды `get_settings`, `set_settings`; событие `settings-updated`.

- [ ] **Step 1: Тесты дефолтов и файла**

```rust
#[test]
fn defaults_match_spec() {
    let s = Settings::default();
    assert!(s.translate);
    assert_eq!(s.max_lines, 3);
    assert_eq!(s.line_ttl_secs, 12);
    assert_eq!(s.position, OverlayPosition::BottomCenter);
    assert_eq!(s.monitor, None);
    assert_eq!(s.font_size, 28);
    assert!((s.preliminary_opacity - 0.55).abs() < 1e-6);
    assert_eq!(s.threads, 2);
    assert!(!s.low_cpu);
    assert_eq!(s.source, None);
}

#[test]
fn settings_roundtrip_through_file() {
    let dir = std::env::temp_dir().join(format!("tc-settings-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.json");
    let mut s = Settings::default();
    s.translate = false;
    s.font_size = 40;
    save(&path, &s).unwrap();
    assert_eq!(load(&path), s);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn missing_file_gives_defaults() {
    let path = std::env::temp_dir().join("tc-no-such-settings.json");
    let _ = std::fs::remove_file(&path);
    assert_eq!(load(&path), Settings::default());
}
```

Run: `cargo test settings::` — FAIL.

- [ ] **Step 2: Реализовать `settings.rs`, `state.rs`, команды**

`Settings` с `#[serde(default)]`; `load` отсутствующий файл → дефолт; `save` создаёт родителя. `settings_path(app)` = `app_config_dir()/settings.json`. В setup: загрузить, `app.manage(AppState { settings: Mutex::new(settings) })`. `set_settings` сохраняет, обновляет state, эмитит `settings-updated`.

Run: `cargo test settings::` — PASS.

- [ ] **Step 3: Каркас UI настроек**

`settings-store.svelte.ts`: загрузка через `get_settings`, подписка на `settings-updated`, `save()` через `set_settings`. `SettingsView.svelte` — секции-заглушки (Audio source, Translation, Subtitles, Performance, Models), кнопка Save, все подписи на английском.

- [ ] **Step 4: Ручная проверка и коммит**

Run: изменить размер шрифта, Save, перезапустить — значение сохранилось.
Commit: `git add -A && git commit -m "feat: settings model, persistence and settings shell"`

---

### Task 5: Перечисление аудиоисточников и выбор приложения

**Files:**
- Create: `src-tauri/src/audio/sessions.rs`, `src/lib/components/settings/SourcePicker.svelte`.
- Modify: `src-tauri/src/audio/mod.rs`, `src-tauri/src/commands.rs`, `src-tauri/src/lib.rs`, `src-tauri/Cargo.toml`, `src/lib/components/settings/SettingsView.svelte`.

**Interfaces:**
- Produces: `audio::list_sources() -> Result<Vec<AudioSource>, String>`; `audio::dedupe_sources(Vec<AudioSource>) -> Vec<AudioSource>`; команда `list_sources`.

- [ ] **Step 1: Интеграционный тест (ignored) и тест дедупликации**

```rust
#[test]
#[ignore]
fn lists_sources_on_dev_machine() {
    let v = list_sources().unwrap();
    for s in &v { println!("{} | {} | pid={}", s.endpoint_name, s.process_name, s.pid); }
}

#[test]
fn dedupes_same_endpoint_and_pid() {
    let a = AudioSource { endpoint_id: "e1".into(), endpoint_name: "Speakers".into(),
        process_name: "Discord.exe".into(), pid: 10, display_name: "Discord".into() };
    let b = AudioSource { display_name: "Discord".into(), ..a.clone() };
    let c = AudioSource { endpoint_id: "e2".into(), pid: 10, ..a.clone() };
    let out = dedupe_sources(vec![a.clone(), b, c.clone()]);
    assert_eq!(out.len(), 2);
    assert!(out.contains(&a) && out.contains(&c));
}
```

Run: `cargo test dedupes_same` — FAIL.

- [ ] **Step 2: Реализовать перечисление**

Через `windows` crate: `MMDeviceEnumerator::EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)` (все эндпоинты, не только default); для каждого `Activate::<IAudioSessionManager2>` → `GetSessionEnumerator` → `IAudioSessionControl2`: `GetProcessId`, `GetDisplayName`, состояние (пропускать Expired); имя процесса через `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` + `QueryFullProcessImageNameW`; id/имя эндпоинта через `GetId` и `PKEY_Device_FriendlyName`. Дедупликация по `(endpoint_id, pid)`, сортировка по `process_name`/`display_name`. `list_sources` — блокирующая, команда вызывает её через `spawn_blocking`.

Run: `cargo test dedupes_same` — PASS; `cargo test lists_sources -- --ignored --nocapture` с запущенным Discord в звонке — Discord в списке.

- [ ] **Step 3: UI выбора**

`SourcePicker.svelte`: список (process_name, endpoint_name), кнопка Refresh, выбор сохраняет `settings.source`; пустое состояние: «No applications are playing audio. Start a call or play a video, then refresh.». Все подписи на английском.

- [ ] **Step 4: Ручная проверка (включая communications-эндпоинт) и коммит**

Проверить: Discord на отдельном communications-устройстве тоже виден в списке (Review Focus 3).
Commit: `git add -A && git commit -m "feat: enumerate audio applications and pick a source"`

---

### Task 6: Захват процесса, ресемплер, статус и проба

**Files:**
- Create: `src-tauri/src/audio/capture.rs`, `src-tauri/src/audio/resample.rs`, `src-tauri/src/bin/capture_probe.rs`.
- Modify: `src-tauri/src/audio/mod.rs`, `src-tauri/src/state.rs` (статус), `src-tauri/src/lib.rs`, `src-tauri/Cargo.toml`.

**Interfaces:**
- Produces: `audio::downmix(samples: &[f32], channels: u16) -> Vec<f32>`; `Resampler::new(in_rate, out_rate)` + `process(&mut self, &[f32]) -> Vec<f32>`; `Chunker::new(len)` + `push(&mut self, &[f32]) -> Vec<Vec<f32>>`; `state::{CaptureStatus, CaptureState, StatusInner}`; `audio::start_capture(source: &AudioSource, sink: crossbeam_channel::Sender<Vec<f32>>, on_status: Box<dyn Fn(CaptureStatus) + Send + Sync>) -> Result<CaptureHandle, String>`; `CaptureHandle::stop(self)`; `audio::{process_alive, resolve_pid}`.

- [ ] **Step 1: Тесты DSP**

```rust
#[test]
fn downmix_averages_channels() {
    assert_eq!(downmix(&[1.0, 0.5, -1.0, -0.5], 2), vec![0.75, -0.75]);
    assert_eq!(downmix(&[0.25, 0.75], 1), vec![0.25, 0.75]);
}

#[test]
fn resamples_48k_to_16k() {
    let mut r = Resampler::new(48_000, 16_000);
    let input: Vec<f32> = (0..48_000)
        .map(|i| (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 48_000.0).sin())
        .collect();
    let out = r.process(&input);
    assert!((out.len() as i32 - 16_000).abs() <= 64);
    let rms = (out[2000..].iter().map(|x| x * x).sum::<f32>() / (out.len() - 2000) as f32).sqrt();
    assert!(rms > 0.5, "1 kHz passband, rms={rms}");

    let mut r = Resampler::new(48_000, 16_000);
    let input: Vec<f32> = (0..48_000)
        .map(|i| (2.0 * std::f32::consts::PI * 20_000.0 * i as f32 / 48_000.0).sin())
        .collect();
    let out = r.process(&input);
    let rms = (out[2000..].iter().map(|x| x * x).sum::<f32>() / (out.len() - 2000) as f32).sqrt();
    assert!(rms < 0.05, "20 kHz stopband, rms={rms}");
}

#[test]
fn chunker_emits_fixed_chunks() {
    let mut c = Chunker::new(320);
    assert_eq!(c.push(&vec![0.0; 500]), vec![vec![0.0; 320]]); // осталось 180
    assert_eq!(c.push(&vec![0.0; 200]).len(), 1);              // 380 -> 1 чанк, осталось 60
    assert_eq!(c.push(&vec![0.0; 260]).len(), 1);              // 320 -> 1 чанк, осталось 0
    assert_eq!(c.push(&vec![0.0; 100]).len(), 0);              // осталось 100
}
```

Run: `cargo test downmix resamples chunker` — FAIL.

- [ ] **Step 2: Реализовать DSP**

Downmix — среднее по каналам. `Resampler` — потоковый windowed-sinc FIR (Blackman, cutoff ~7.2 кГц для выхода 16 кГц), линейная интерполяция фазы; для `in_rate == out_rate` — passthrough. `Chunker` — копит и отдаёт куски по `len` (20 мс = 320 сэмплов), остаток держит.

Run: `cargo test downmix resamples chunker` — PASS.

- [ ] **Step 3: Захват per-process loopback**

Поток с COM MTA: `ActivateAudioInterfaceAsync` с `VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK` и `AUDIOCLIENT_ACTIVATION_PARAMS { ActivationType: PROCESS_LOOPBACK, ProcessLoopbackParams: { TargetProcessId, PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE } }`; `IAudioClient::Initialize` в shared mode с loopback-флагами; `GetMixFormat`; `IAudioCaptureClient`; событие + `WaitForSingleObject` с таймаутом ~20 мс. Каждый буфер → `downmix` → `Resampler` → `Chunker` → `sink.try_send(chunk)` (канал ограниченный, при переполнении дропать). Проверка `process_alive` и смены default-эндпоинта раз в ~500 мс/1 с; при смерти процесса или смене эндпоинта — `on_status(CaptureStatus::error(...))` и выход. `resolve_pid` — по имени процесса (приоритет сессии на нужном эндпоинте, иначе первый процесс с таким именем). `StatusInner::set` обновляет состояние и эмитит `capture-status`.

- [ ] **Step 4: Проба и ручная проверка**

`capture_probe`: `--list`, `--app <exe>`, `--pid <n>`, `--seconds <n>`, `--out <wav>` (WAV 16 кГц mono 16-bit). Run с Discord в звонке, прослушать запись. Убить Discord во время записи — проба завершается со статусом Error (Review Focus 4).
Commit: `git add -A && git commit -m "feat: per-process WASAPI loopback capture with resampling"`

---

### Task 7: Состояние субтитров и воркер TinyASR

**Files:**
- Create: `src-tauri/src/subtitle/mod.rs`, `src-tauri/src/subtitle/actor.rs`, `src-tauri/src/asr/mod.rs`, `src-tauri/src/bin/asr_probe.rs`, `fixtures/hello.wav`, `scripts/make-fixture.ps1`.
- Modify: `src-tauri/src/lib.rs`, `src-tauri/Cargo.toml`.

**Interfaces:**
- Consumes: `StatusInner` (задача 6), `TranslationHandle`/`TranslationResult` (задача 2), `Settings` (задача 4).
- Produces:
  - `asr::join_words(&[tinyasr::Word]) -> String`; `asr::{AsrWorker, AsrConfig, spawn_asr_worker}`; `AsrWorker::{start, stop, audio_tx}`; `AsrConfig { low_cpu, threads, beam }`.
  - `subtitle::{FinalStatus, FinalLine, SubtitleSnapshot, SubtitleConfig, Action, SubtitleState, SubtitleMsg, SubtitleHandle, spawn_subtitle_actor, spawn_subtitle_actor_with}`; `From<&Settings> for SubtitleConfig`.
  - `SubtitleState::{new, apply_asr, apply_translation, tick, snapshot, reset, set_config}`.
  - `spawn_subtitle_actor_with(emit: Box<dyn Fn(SubtitleSnapshot) + Send>, config: SubtitleConfig, rx: Receiver<SubtitleMsg>, translation_rx: Receiver<TranslationResult>, translation: TranslationHandle) -> SubtitleHandle`.

- [ ] **Step 1: Тесты `join_words` и `SubtitleState`**

```rust
fn w(text: &str) -> tinyasr::Word {
    tinyasr::Word { text: text.into(), start: 0.0, end: 0.0, join: false }
}
fn joined(text: &str) -> tinyasr::Word {
    tinyasr::Word { join: true, ..w(text) }
}

#[test]
fn joins_with_space_unless_join_flag() {
    assert_eq!(join_words(&[w("Hello,"), w("world"), joined("!")]), "Hello, world!");
    assert_eq!(join_words(&[]), "");
}

#[test]
fn partial_becomes_preliminary_and_commit_becomes_final() {
    let cfg = SubtitleConfig { translate: true, max_lines: 3, line_ttl: Duration::from_secs(12) };
    let mut s = SubtitleState::new(cfg);
    let now = Instant::now();
    s.apply_asr(tinyasr::Event::Partial { open: vec![w("Hello")], tail: vec![w("there")] }, now);
    assert_eq!(s.snapshot().preliminary.as_deref(), Some("Hello there"));
    let actions = s.apply_asr(tinyasr::Event::Commit(vec![w("Hello"), w("there.")]), now);
    let snap = s.snapshot();
    assert_eq!(snap.preliminary, None);
    assert_eq!(snap.finals.len(), 1);
    assert_eq!(snap.finals[0].english, "Hello there.");
    assert_eq!(snap.finals[0].status, FinalStatus::Pending);
    assert_eq!(actions, vec![Action::RequestTranslation { id: snap.finals[0].id, text: "Hello there.".into() }]);
}

#[test]
fn translation_off_keeps_english() {
    let cfg = SubtitleConfig { translate: false, max_lines: 3, line_ttl: Duration::from_secs(12) };
    let mut s = SubtitleState::new(cfg);
    let actions = s.apply_asr(tinyasr::Event::Commit(vec![w("Hi.")]), Instant::now());
    assert!(actions.is_empty());
    assert_eq!(s.snapshot().finals[0].status, FinalStatus::EnglishOnly);
}

#[test]
fn translation_result_and_failure() {
    let cfg = SubtitleConfig { translate: true, max_lines: 3, line_ttl: Duration::from_secs(12) };
    let mut s = SubtitleState::new(cfg);
    let now = Instant::now();
    s.apply_asr(tinyasr::Event::Commit(vec![w("Hi.")]), now);
    let id = s.snapshot().finals[0].id;
    s.apply_translation(id, Ok("Привет.".into()), now);
    assert_eq!(s.snapshot().finals[0].status, FinalStatus::Translated);
    assert_eq!(s.snapshot().finals[0].russian.as_deref(), Some("Привет."));
    s.apply_translation(id, Err("boom".into()), now);
    assert_eq!(s.snapshot().finals[0].status, FinalStatus::Failed);
    assert_eq!(s.snapshot().finals[0].english, "Hi.");
}

#[test]
fn max_lines_and_expiry() {
    let cfg = SubtitleConfig { translate: false, max_lines: 3, line_ttl: Duration::from_secs(12) };
    let mut s = SubtitleState::new(cfg);
    let now = Instant::now();
    for i in 0..4 {
        s.apply_asr(tinyasr::Event::Commit(vec![w(&format!("s{i}."))]), now);
    }
    assert_eq!(s.snapshot().finals.len(), 3);
    s.tick(now + Duration::from_secs(13));
    assert!(s.snapshot().finals.is_empty());
}
```

Run: `cargo test subtitle::` — FAIL.

- [ ] **Step 2: Реализовать состояние**

`Partial` → `preliminary = Some(join(open+tail))` (пусто → None). `Commit` → игнорировать пустой; финал; `Pending` + `Action` при переводе, иначе `EnglishOnly`; очистить preliminary; лимит `max_lines`. `apply_translation` — только при включённом переводе и существующем id; `Ok` → `Translated`, `Err` → `Failed` (английский остаётся). `tick` удаляет строки старше `line_ttl`. `Event::Eou` и `Replace` — no-op.

Run: `cargo test subtitle::` — PASS.

- [ ] **Step 3: Фикстура и проба ASR**

`scripts/make-fixture.ps1`: SAPI-голосом (английский) синтезировать «Hello, how are you today?» в `fixtures/hello.wav` (16 кГц mono 16-bit); если английского голоса нет — положить любой английский WAV 16 кГц mono. `asr_probe`: грузит модели, создаёт `Session`, кормит WAV кусками по 20 мс, печатает события. Run: `cargo run --bin asr_probe -- fixtures/hello.wav` — виден `Commit` со словом «hello» и `Eou`. Добавить ignored-тест `silence_produces_no_commits` (5 с нулей → нет `Commit`) и `hello_wav_commits` (Review Focus 1).

- [ ] **Step 4: Воркер ASR**

Поток владеет `Option<Box<Models>>`; при `Start` грузит модели (если ещё нет), `set_threads`, создаёт `Session<'_, Models>` в внутреннем цикле; `select!` по аудио-каналу (bounded, ёмкость 16) и командному; `Audio` → `session.push` → `SubtitleMsg::Asr`; `Stop` → `session.finish()` → события, выход из сессии; `Shutdown` → finish и выход. Модели живут дольше сессии, потому что цикл сессии вложен в ветку `Start` и заимствует `models`. Ошибка загрузки/сессии → `status.set(CaptureStatus::error(...))`. Когда сессии нет, аудио из канала вычитывается и выбрасывается. Тест (ignored, с моделью): `Start` → куски `fixtures/hello.wav` → `Stop` → в канале субтитров есть `Commit` с «hello».

- [ ] **Step 5: Актёр субтитров**

Поток с `select!` по `SubtitleMsg` и `TranslationResult` + таймаут 250 мс → `tick`. При `Action::RequestTranslation` шлёт `TranslateJob` в `TranslationHandle`. Эмитит снапшот при изменении (ревизия). Тест с fake-emit: `Partial` → снапшот с preliminary; `Commit` (translate=true) → job в канале перевода; ответ перевода → снапшот с `Translated`.

- [ ] **Step 6: Коммит**

Run: `cargo test` (все unit), `cargo test -- --ignored` (с моделями).
Commit: `git add -A && git commit -m "feat: subtitle state machine and TinyASR worker"`

---

### Task 8: Сборка пайплайна, трей, хоткей, команды

**Files:**
- Create: `src-tauri/src/tray.rs`.
- Modify: `src-tauri/src/state.rs` (`AppState` целиком), `src-tauri/src/commands.rs`, `src-tauri/src/lib.rs`, `src-tauri/Cargo.toml`, `src/lib/components/settings/SettingsView.svelte`, `src/lib/settings-store.svelte.ts`.

**Interfaces:**
- Produces: `AppState { settings, status, asr, subtitle, translation, capture }`; команды `start_capture`, `stop_capture`, `get_status`, `open_models_folder`; `AppStatus { capture: CaptureStatus, models: ModelStatus }`; события `capture-status`, `subtitles`, `settings-updated`.

- [ ] **Step 1: Собрать `AppState` и setup**

В `setup`: загрузить настройки; `StatusInner`; `(sub_tx, sub_rx)` и `(tr_tx, tr_rx)`; `spawn_translation_worker(paths.ct2, 2, tr_tx)`; `spawn_subtitle_actor(app.handle().clone(), SubtitleConfig::from(&settings), sub_rx, tr_rx, translation.clone())`; `spawn_asr_worker(models_dir, status.clone())`; `app.manage(AppState { ... })`; создать оверлей; трей; хоткей; single-instance; зарегистрировать команды. Главное окно скрыть. Если сохранённый `settings.source` резолвится в живой процесс (`resolve_pid`) — тихо запустить захват и показать оверлей; иначе показать главное окно настроек.

- [ ] **Step 2: Команды захвата**

`start_capture(source)`: остановить текущий; проверить модели (`check`); `resolve_pid` (если процесса нет — `Err("{name} is not running")`); `status.set(starting)`; `subtitle.reset()`; `asr.start(AsrConfig { low_cpu, threads, beam: 4 }, subtitle.tx())`; `audio::start_capture(&source, asr.audio_tx(), on_status)`; сохранить `source` в настройках и эмитить `settings-updated`; показать оверлей. `stop_capture`: взять handle, `stop()`, `asr.stop()`, `status.set(stopped)`. `get_status`: `AppStatus`. `open_models_folder`: создать папку и открыть `explorer`. `set_settings` дополнить: `subtitle.set_config(SubtitleConfig::from(&settings))` и перепозиционирование оверлея.

- [ ] **Step 3: Трей, хоткей, single-instance**

Трей: пункты «Toggle overlay», «Settings», «Quit» (английский); «Settings» показывает главное окно, «Quit» — `app.exit(0)`. Хоткей `Ctrl+Shift+O` через `tauri-plugin-global-shortcut` переключает видимость оверлея. `tauri-plugin-single-instance`: повторный запуск показывает окно настроек.

- [ ] **Step 4: UI запуска и статуса**

В настройках: Start/Stop, статус (`Stopped` / `Starting…` / `Running: Discord.exe` / `Error: …`), список моделей и подсказка запустить `scripts/prepare-models.ps1`; «Preview subtitles». Подписка на `capture-status` и `settings-updated`. Все подписи на английском.

- [ ] **Step 5: Ручная проверка и коммит**

Run: Discord-звонок + borderless-игра → Start → предварительные английские, финальные русские; перевод выключен → финальные английские; Stop/Start; убить Discord → статус Error; трей и хоткей работают.
Commit: `git add -A && git commit -m "feat: wire capture, ASR, translation and overlay; tray and hotkey"`

---

### Task 9: Настройки, полировка оверлея, документация и приёмка

**Files:**
- Create/Modify: `src/lib/components/settings/*.svelte`, `src/lib/components/settings/SettingsView.svelte`, `src/lib/components/overlay/Overlay.svelte`, `src-tauri/src/overlay.rs`, `src-tauri/src/commands.rs`, `README.md`.

**Interfaces:**
- Produces: команда `list_monitors() -> Vec<MonitorInfo>`; `MonitorInfo { name, width, height, is_primary }`; выбор монитора в настройках.

- [ ] **Step 1: Мониторы**

`list_monitors`: `app.available_monitors()` → `MonitorInfo`; primary — сравнение с `app.primary_monitor()`. В настройках — селект монитора; при сохранении оверлей перепозиционируется на выбранный монитор (`apply_overlay_position`), иначе основной.

- [ ] **Step 2: Секции настроек**

Audio source (пикер), Translation (Switch «Translate to Russian»), Subtitles (Font size 16–48, Preliminary opacity 0.2–1.0, Visible final lines 1–5, Line lifetime 5–30 s, Position, Monitor), Performance (Transcription threads 1–8, Low CPU mode), Models (статус, путь, Open models folder), кнопки Save / Preview subtitles / Start / Stop, статус. Все подписи и ошибки — на английском.

- [ ] **Step 3: Полировка оверлея**

Шрифт из `settings.font_size`; предварительная строка с `opacity = settings.preliminary_opacity`; финальные строки: `Pending` → английский + «…», `Translated` → русский, `EnglishOnly`/`Failed` → английский; последняя строка ярче старых; тёмная полупрозрачная подложка, тень текста; пустой снапшот — ничего не рисуется.

- [ ] **Step 4: README**

Требования (Win10 2004+, WebView2, Rust 1.85+, Node, Python для конвертации), подготовка моделей, запуск, использование, ограничения (exclusive fullscreen, вкладка браузера — фаза 2, эхо в колонках), приватность, английский UI.

- [ ] **Step 5: Приёмка**

Run: `cargo test`; `npm run build`; ручной чек-лист из спецификации §10: предварительные/финальные, перевод вкл/выкл, выбор источника, оверлей поверх borderless-игры, клики сквозь, второй монитор, трей/хоткей, персистентность настроек, ошибка при завершении Discord, офлайн-работа после подготовки моделей.
Commit: `git add -A && git commit -m "feat: settings UI, overlay polish, docs and acceptance"`

---

## Self-Review

- **Spec coverage:** захват приложения (5, 6, 8), partial/final (7), перевод вкл/выкл (2, 7, 8, 9), оверлей (3, 9), настройки (4, 9), трей/хоткей (8), модели (2), выбор источника (5), монитор/позиция (3, 9), статусы/ошибки (6, 8), приёмка (9). Вкладка браузера — вне v1 по спеке.
- **Type consistency:** `AudioSource` (4), `OverlayPosition` (3), `CaptureStatus`/`StatusInner` (6), `TranslationResult` (2), `SubtitleMsg` (7) — имена совпадают между задачами.
- **Review Focus:** тесты/проверки добавлены в задачи 3, 5, 6, 7, 9.
