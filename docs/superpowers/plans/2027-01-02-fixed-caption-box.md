# Fixed Caption Box Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Добавить режим фиксированного бокса субтитров с модальным полноэкранным редактором размера и положения, сохранив текущий режим «подложка по тексту».

**Architecture:** `Settings` получает `caption_style` и логическую геометрию бокса. Чистые Rust-функции нормализуют геометрию и переводят её в физические координаты; бэкенд применяет её к окну оверлея. Фронтенд рисует общую поверхность субтитров в двух режимах (fit и box), а редактор — отдельное окно `overlay-edit` с пунктирным боксом и drag/resize. Сессия редактора модальна: скрывает главное окно и оверлей, закрепляет монитор и блокирует конкурирующие команды; закрытие восстанавливает видимость.

**Tech Stack:** Tauri 2 (Rust), Svelte 5, Tailwind CSS v4, shadcn-svelte, Node 24 (TypeScript stripping) tests, Cargo offline.

**Spec:** [docs/superpowers/specs/2027-01-02-fixed-caption-box-design.md](../specs/2027-01-02-fixed-caption-box-design.md)

## Global Constraints

- Только Windows 10 2004+; macOS/Linux — нет.
- Все пользовательские надписи (настройки, редактор, ошибки) — только на английском.
- Tauri 2, Svelte 5, shadcn-svelte пресет `b6ZR0yFgO`; без новых некэшированных крейтов. Cargo запускать с `CARGO_HOME=C:\Users\georg\.cargo` и `--offline`; npm-кэш держать внутри workspace.
- Rust 1.90+; dev-профиль TinyASR остаётся оптимизированным.
- `caption_style`: `fit_text` (по умолчанию) или `fixed_box`. Старые `settings.json` без новых полей должны загружаться, сохраняя старые значения; новые поля получают дефолты.
- Геометрия бокса — логические px относительно выбранного монитора. Отступ от краёв 24 px, минимум 320×80, дефолтный размер 1200×240. `box_x/box_y: Option<f64>`, `box_width/box_height: f64`; нормализация в одной геометрии.
- Режим `fit_text` не меняется: авто-высота по тексту, ширина до 1200, шесть пресетов Position, центрированный текст.
- В `fixed_box`: окно оверлея = бокс, подложка на всё окно; бокс показывается только при наличии текста; шрифт заданный, без автоуменьшения; новые строки внизу, старые обрезаются сверху; текст выровнен влево; `max_lines` по-прежнему ограничивает число финальных строк; предварительная строка внизу.
- Редактор — модальное полноэкранное окно `overlay-edit` на выбранном мониторе: drag/resize, Apply/Cancel, ограничение теми же отступами/минимумами. На время сессии главное окно и оверлей скрыты и восстанавливаются; целевой монитор закреплён; команды настроек/захвата, трей-показ/переключение, хоткей и второй инстанс не обходят модальность; Quit из трея работает.
- Проверка: `cargo test --offline` (в `src-tauri`), `npm test`, `npm run check`, `npm run build`. GUI headless не запускается; ручной чек-лист — в README, выполняет владелец. Коммит на задачу.
- Ошибки и UI-сообщения — на английском; существующие паттерны `Settings`, `settings-updated`, `overlay` сохраняются.

## Review Focus

- **Старые настройки и зеркало фронтенда:** старый `settings.json` без новых полей и `set_settings`/Start из UI не должны сбрасывать размер бокса и режим; Task 1 покрывает миграцию и roundtrip Rust-тестами, Task 7 проверяет зеркало через `npm run check`, Task 8 — сохранение после перезапуска.
- **Текст в фиксированном боксе:** длинные/перенесённые строки и предварительная строка не должны выходить за бокс, старые строки уходят сверху, пустой бокс скрыт; Task 3 реализует, Task 8 — ручные проверки.
- **Модальность и очистка редактора:** настройки скрыты и заблокированы, оверлей/главное окно восстанавливаются после Apply/Cancel/Alt+F4, сессия не остаётся, второй редактор не создаётся; Task 5 реализует, Task 8 — ручные проверки.
- **Монитор, DPI и границы:** координаты относительно выбранного монитора, прижатие к отступам/минимумам, корректная физическая геометрия при scale ≠ 1, fallback на primary; Task 2 покрывает чистыми тестами, Task 8 — вторичный монитор/DPI.
- **Drag/resize редактора:** перетаскивание и ресайз ограничены, при ресайзе левый верхний угол неподвижен; Task 6 покрывает Node-тестами, Task 8 — ручной проверкой у краёв.

## File Structure

- `src-tauri/src/settings.rs` — `CaptionStyle`, новые поля `Settings`, дефолты и тесты миграции/roundtrip.
- `src-tauri/src/overlay.rs` — константы/структура `OverlayBox`, чистая геометрия, применение раскладки, физическая геометрия окна, доступ к `MonitorDescriptor` для редактора.
- `src-tauri/src/editor.rs` (новый) — команды и сессия редактора, окно `overlay-edit`, `cleanup`, `session_open`.
- `src-tauri/src/state.rs` — `EditorSession` и поле `AppState.editor`.
- `src-tauri/src/commands.rs` — применение раскладки в `set_settings`, игнор content-height в `fixed_box`, гейтинг команд на время редактора.
- `src-tauri/src/lib.rs` — регистрация команд/модуля, старт с новой раскладкой, закрытие редактора, гейтинг `show_main_window` и хоткея.
- `src-tauri/src/tray.rs` — гейтинг Toggle overlay во время редактора.
- `src-tauri/capabilities/default.json` — окно `overlay-edit`.
- `src/lib/settings-store.svelte.ts` — тип/дефолты/копирование новых полей.
- `src/lib/ipc.ts` — `OverlayBoxLayout`, команды редактора.
- `src/lib/caption-box.ts` (новый) и `scripts/caption-box.test.mjs` (новый) — чистая геометрия drag/resize/clamp и тесты.
- `src/lib/components/overlay/CaptionSurface.svelte` (новый), `SubtitleStack.svelte`, `PreliminaryLine.svelte`, `Overlay.svelte` — общая поверхность субтитров и режимы fit/box.
- `src/lib/components/overlay/OverlayEditor.svelte` (новый) — UI редактора.
- `src/routes/+page.svelte` — маршрут `overlay-edit`.
- `src/lib/components/settings/SettingsView.svelte` — переключатель Fixed caption box, сводка бокса, Edit box, скрытие Position.
- `package.json` — `npm test` включает новые Node-тесты.
- `README.md` — описание режима/редактора, ограничения, ручной чек-лист.

---

### Task 1: Settings model and migration

**Files:**
- Modify: `src-tauri/src/settings.rs`
- Modify: `src/lib/settings-store.svelte.ts`
- Test: тесты в `src-tauri/src/settings.rs`

**Interfaces:**
- Consumes: `OverlayPosition` из `overlay.rs`.
- Produces: `pub enum CaptionStyle { FitText, FixedBox }` (`#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]`, `#[serde(rename_all = "snake_case")]`, `#[default]` на `FitText`); поля `Settings`: `caption_style: CaptionStyle`, `box_x: Option<f64>`, `box_y: Option<f64>`, `box_width: f64`, `box_height: f64`; дефолты `FitText`, `None`, `None`, `1200.0`, `240.0`. На фронтенде: `export type CaptionStyle = "fit_text" | "fixed_box"`, `Settings` с теми же полями (`box_x/box_y: number | null`), `defaultSettings()` и `apply()` в `settings-store.svelte.ts`.

- [ ] **Step 1: Write failing settings tests**

В `mod tests` файла `src-tauri/src/settings.rs` обновить `defaults_match_spec` (добавить проверки новых полей) и добавить:

```rust
#[test]
fn old_settings_without_caption_box_fields_load_with_defaults() {
    let dir = std::env::temp_dir().join(format!("tc-settings-box-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.json");
    std::fs::write(&path, r#"{"translate":false,"font_size":40,"max_lines":5}"#).unwrap();
    let s = load(&path);
    assert!(!s.translate);
    assert_eq!(s.font_size, 40);
    assert_eq!(s.max_lines, 5);
    assert_eq!(s.caption_style, CaptionStyle::FitText);
    assert_eq!(s.box_x, None);
    assert_eq!(s.box_y, None);
    assert_eq!(s.box_width, 1200.0);
    assert_eq!(s.box_height, 240.0);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn box_fields_roundtrip_through_file() {
    let dir = std::env::temp_dir().join(format!(
        "tc-settings-box-roundtrip-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.json");
    let s = Settings {
        caption_style: CaptionStyle::FixedBox,
        box_x: Some(360.0),
        box_y: Some(816.0),
        box_width: 1000.0,
        box_height: 200.0,
        ..Settings::default()
    };
    save(&path, &s).unwrap();
    assert_eq!(load(&path), s);
    std::fs::remove_dir_all(&dir).unwrap();
}
```

В `defaults_match_spec` добавить:

```rust
assert_eq!(s.caption_style, CaptionStyle::FitText);
assert_eq!(s.box_x, None);
assert_eq!(s.box_y, None);
assert_eq!(s.box_width, 1200.0);
assert_eq!(s.box_height, 240.0);
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test --offline settings::tests` (из `src-tauri`).
Expected: ошибка компиляции — `CaptionStyle` и новые поля ещё не определены.

- [ ] **Step 3: Implement the settings fields and the frontend mirror**

В `settings.rs` добавить `CaptionStyle` (с `Serialize`, `Deserialize`, `Serialize`/`Deserialize` через `snake_case`, `Default` с `#[default]` на `FitText`) и поля/дефолты из Interfaces. Соседний `#[serde(default)]` на `Settings` сохраняет загрузку старых файлов.

В `src/lib/settings-store.svelte.ts`: добавить тип `CaptionStyle`, новые поля в `Settings`, в `defaultSettings()` и копирование в `apply()`. Не менять поведение остальных полей.

- [ ] **Step 4: Run tests and checks**

Run: `cargo test --offline settings::tests` — PASS.
Run: `npm run check` — 0 errors/warnings.

- [ ] **Step 5: Commit**

```powershell
git add src-tauri/src/settings.rs src/lib/settings-store.svelte.ts
git commit -m "feat: add caption style and box settings"
```

---

### Task 2: Box geometry helpers

**Files:**
- Modify: `src-tauri/src/overlay.rs`
- Test: тесты в `src-tauri/src/overlay.rs`

**Interfaces:**
- Consumes: `Settings`, `OverlayPosition`, `OVERLAY_MARGIN`.
- Produces:
  - `pub const BOX_MARGIN: f64` (= 24.0), `pub const BOX_MIN_WIDTH: f64` (= 320.0), `pub const BOX_MIN_HEIGHT: f64` (= 80.0), `pub const BOX_DEFAULT_WIDTH: f64` (= 1200.0), `pub const BOX_DEFAULT_HEIGHT: f64` (= 240.0);
  - `#[derive(Debug, Clone, Copy, PartialEq)] pub struct OverlayBox { pub x: f64, pub y: f64, pub width: f64, pub height: f64 }`;
  - `pub fn clamp_overlay_box(box_: OverlayBox, monitor_logical: (f64, f64)) -> OverlayBox`;
  - `pub fn anchored_overlay_box(size: (f64, f64), monitor_logical: (f64, f64), position: OverlayPosition) -> OverlayBox`;
  - `pub fn effective_overlay_box(settings: &Settings, monitor_logical: (f64, f64)) -> OverlayBox`;
  - `pub fn box_physical_geometry(box_: OverlayBox, monitor_position: (i32, i32), scale: f64) -> ((i32, i32), (u32, u32))` — первая пара это физическая позиция, вторая — физический размер.
  - Семантика: размеры прижимаются к `[min(MIN, available), available]`, где `available = monitor_logical - 2*BOX_MARGIN`; координаты — к `[BOX_MARGIN, monitor_logical - BOX_MARGIN - size]` (нижняя граница не меньше `BOX_MARGIN`). `anchored_overlay_box` использует те же правила привязки, что `compute_overlay_position` (left/top → margin, right/bottom → monitor − size − margin, center → (monitor − size)/2) и затем clamp. `effective_overlay_box`: если `box_x` и `box_y` оба `Some`, clamp явного прямоугольника; иначе anchor по `settings.position`. `box_physical_geometry`: позиция = `monitor_position + round(x/y * scale)`, размер = `round(width/height * scale)`.

- [ ] **Step 1: Write failing geometry tests**

В `mod tests` файла `overlay.rs` добавить (и импортировать `crate::settings::{CaptionStyle, Settings}`):

```rust
fn box_(x: f64, y: f64, width: f64, height: f64) -> OverlayBox {
    OverlayBox { x, y, width, height }
}

#[test]
fn default_box_anchors_bottom_center() {
    let box_ = effective_overlay_box(&Settings::default(), (1920.0, 1080.0));
    assert_eq!(box_, box_(360.0, 816.0, 1200.0, 240.0));
}

#[test]
fn top_right_anchor_uses_margin() {
    let settings = Settings {
        position: OverlayPosition::TopRight,
        box_width: 500.0,
        box_height: 100.0,
        ..Settings::default()
    };
    let box_ = effective_overlay_box(&settings, (1920.0, 1080.0));
    assert_eq!(box_, box_(1396.0, 24.0, 500.0, 100.0));
}

#[test]
fn explicit_box_is_clamped_to_monitor_and_limits() {
    let settings = Settings {
        caption_style: CaptionStyle::FixedBox,
        box_x: Some(-100.0),
        box_y: Some(2000.0),
        box_width: 5000.0,
        box_height: 10.0,
        ..Settings::default()
    };
    let box_ = effective_overlay_box(&settings, (1920.0, 1080.0));
    assert_eq!(box_, box_(24.0, 976.0, 1872.0, 80.0));
}

#[test]
fn tiny_monitor_shrinks_the_box() {
    let box_ = anchored_overlay_box((500.0, 100.0), (400.0, 120.0), OverlayPosition::BottomCenter);
    assert_eq!(box_, box_(24.0, 24.0, 352.0, 72.0));
}

#[test]
fn a_single_missing_coordinate_falls_back_to_the_anchor() {
    let settings = Settings {
        box_x: Some(100.0),
        box_y: None,
        ..Settings::default()
    };
    let box_ = effective_overlay_box(&settings, (1920.0, 1080.0));
    assert_eq!(box_, box_(360.0, 816.0, 1200.0, 240.0));
}

#[test]
fn physical_geometry_uses_monitor_origin_and_scale() {
    assert_eq!(
        box_physical_geometry(box_(100.0, 200.0, 500.0, 150.0), (-1920, 0), 1.5),
        ((-1770, 300), (750, 225))
    );
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test --offline overlay::tests` (из `src-tauri`).
Expected: ошибка компиляции — `OverlayBox` и функции ещё не определены.

- [ ] **Step 3: Implement the constants, struct and helpers**

Реализовать в `overlay.rs` константы, `OverlayBox` и четыре функции с семантикой из Interfaces. Использовать `BOX_MARGIN` как `OVERLAY_MARGIN` (24.0); не менять существующие `overlay_width`, `overlay_height`, `compute_overlay_position` и их тесты. После clamp размеры и координаты всегда конечны; на слишком маленьком мониторе размер равен доступному.

- [ ] **Step 4: Run the tests**

Run: `cargo test --offline overlay::tests` — PASS.

- [ ] **Step 5: Commit**

```powershell
git add src-tauri/src/overlay.rs
git commit -m "feat: add fixed caption box geometry helpers"
```

---

### Task 3: Shared caption surface and fixed-box overlay rendering

**Files:**
- Create: `src/lib/components/overlay/CaptionSurface.svelte`
- Modify: `src/lib/components/overlay/SubtitleStack.svelte`
- Modify: `src/lib/components/overlay/PreliminaryLine.svelte`
- Modify: `src/lib/components/overlay/Overlay.svelte`

**Interfaces:**
- Consumes: `FinalLine`, `SubtitleSnapshot` из `ipc.ts`; поля `settingsStore` (`caption_style`, `font_size`, `preliminary_opacity`, `max_lines`); `verticalAlignment`/`horizontalAlignment` из `overlay-layout.ts` (существующие).
- Produces: `CaptionSurface.svelte` с пропсами:
  ```ts
  let {
    finals,
    preliminary,
    fontSize,
    preliminaryOpacity,
    mode = "fit",
  }: {
    finals: FinalLine[];
    preliminary: string | null;
    fontSize: number;
    preliminaryOpacity: number;
    mode?: "fit" | "box";
  } = $props();
  ```
  `SubtitleStack` и `PreliminaryLine` получают пропс `boxed?: boolean` (по умолчанию `false`). `CaptionSurface` передаёт `boxed={mode === "box"}` и рендерит в `fit` текущую подложку (класс `.overlay-backdrop`) с существующими `SubtitleStack`/`PreliminaryLine`, а в `box` — подложку на всё окно с текстом внизу слева.

- [ ] **Step 1: Implement the shared surface and mode branch**

`CaptionSurface.svelte`: в `fit` сохранить текущую разметку/стили подложки (background `rgb(6 8 12 / 0.66)`, radius 14, padding 10×20, gap 4, max-width `calc(100vw - 56px)`, центрирование). В `box` рендерить `.caption-box`: `width: 100%; height: 100%; box-sizing: border-box; padding: 10px 20px; border-radius: 14px; background: rgb(6 8 12 / 0.66); color: #fff; display: flex; flex-direction: column; justify-content: flex-end; align-items: flex-start; gap: 4px; overflow: hidden;`; текст влево; линии внизу; предварительная строка после финальных; старые финальные строки сверху и обрезаются `overflow: hidden`; шрифт не уменьшать; `max_lines` по-прежнему применяется в вызывающем коде (в `Overlay` уже есть `visibleFinals`).

`SubtitleStack.svelte` / `PreliminaryLine.svelte`: при `boxed = true` — `align-items: flex-start`, `text-align: left`, `max-width: 100%` (вместо текущих ограничений 1100/`100vw - 96px`); при `false` — прежний вид. Пропсы и стили не ломают существующие вызовы.

`Overlay.svelte`: использовать `CaptionSurface` вместо встроенной разметки. Ввести `boxMode = $derived(settingsStore.caption_style === "fixed_box")`. В `fit`: текущие root padding/position-классы, `CaptionSurface mode="fit"`, `fitOverlay` (ResizeObserver на `.overlay-backdrop`) и `set_overlay_content_height`; в `box`: root на всё окно без padding, `CaptionSurface mode="box"`, без `fitOverlay`/set height. При `hasContent = false` по-прежнему ничего не рендерить. Переключение режима должно перезапускать нужную ветку (не оставлять активный ResizeObserver в `box`).

- [ ] **Step 2: Verify compile and build**

Run: `npm run check` — 0 errors/warnings.
Run: `npm run build` — success.

- [ ] **Step 3: Commit**

```powershell
git add src/lib/components/overlay/CaptionSurface.svelte src/lib/components/overlay/SubtitleStack.svelte src/lib/components/overlay/PreliminaryLine.svelte src/lib/components/overlay/Overlay.svelte
git commit -m "feat: render subtitles in a fixed caption box"
```

---

### Task 4: Apply overlay layout in fit and fixed modes

**Files:**
- Modify: `src-tauri/src/overlay.rs`
- Modify: `src-tauri/src/commands.rs`
- Modify: `src-tauri/src/lib.rs`

**Interfaces:**
- Consumes: `OverlayBox`, `effective_overlay_box`, `box_physical_geometry`, `overlay_target_monitor`, `MonitorDescriptor`, `Settings`, `CaptionStyle`; существующие `apply_overlay_size`, `apply_overlay_position`.
- Produces:
  - `pub(crate) struct MonitorDescriptor` с доступными внутри крейта полями (`name`, `position`, `size`, `scale_factor`) и `pub(crate) fn overlay_target_monitor(app: &AppHandle, monitor: Option<&str>) -> tauri::Result<Option<MonitorDescriptor>>` для Task 5;
  - `pub fn apply_overlay_layout(app: &AppHandle, settings: &Settings) -> tauri::Result<()>` — ветка `FitText` вызывает существующие `apply_overlay_size(app, None, settings.monitor.as_deref())?` и `apply_overlay_position(app, settings.position, settings.monitor.as_deref())?`; ветка `FixedBox` находит target, вычисляет `monitor_logical = (target.size.0 / scale, target.size.1 / scale)`, `effective_overlay_box`, вызывает `overlay_box_geometry_for_target`;
  - `pub fn overlay_box_geometry_for_target(app: &AppHandle, box_: OverlayBox, target: &MonitorDescriptor) -> tauri::Result<()>` — если окна `overlay` нет, `Ok(())`; иначе `set_size(PhysicalSize)` и `set_position(PhysicalPosition)` по `box_physical_geometry(box_, target.position, target.scale_factor)` (сначала размер, затем позиция);
  - `set_overlay_content_height` в `commands.rs`: если `settings.caption_style == CaptionStyle::FixedBox`, вернуть `Ok(())`; иначе прежнее поведение;
  - `set_settings` (commands.rs) и старт (lib.rs): после сохранения/обновления настроек применять `overlay::apply_overlay_layout(&app, &settings)` вместо раздельных size/position; существующий `set_config`, `settings-updated` сохранить.

- [ ] **Step 1: Implement overlay layout application**

Сделать `MonitorDescriptor`, его поля и `overlay_target_monitor` доступными внутри крейта; реализовать `apply_overlay_layout` и `overlay_box_geometry_for_target` в `overlay.rs`. Не ломать существующие `apply_overlay_size`/`apply_overlay_position` (их использует content-height и fit-ветка).

- [ ] **Step 2: Wire commands and startup**

В `commands.rs::set_overlay_content_height` добавить проверку режима. В `commands.rs::set_settings` заменить вызовы `apply_overlay_size` + `apply_overlay_position` на `apply_overlay_layout`. В `lib.rs` в `setup` заменить вызовы `apply_overlay_size` + `apply_overlay_position` после создания оверлея на `apply_overlay_layout(&handle, &settings)`. Позиция/размер при `FixedBox` ставятся только по боксу; в `FitText` поведение прежнее.

- [ ] **Step 3: Verify**

Run: `cargo test --offline` (из `src-tauri`) — PASS.
Run: `npm run build` — success.

- [ ] **Step 4: Commit**

```powershell
git add src-tauri/src/overlay.rs src-tauri/src/commands.rs src-tauri/src/lib.rs
git commit -m "feat: apply fixed caption box geometry to the overlay"
```

---

### Task 5: Editor window, session and commands

**Files:**
- Create: `src-tauri/src/editor.rs`
- Modify: `src-tauri/src/state.rs`
- Modify: `src-tauri/src/lib.rs`
- Modify: `src-tauri/src/commands.rs`
- Modify: `src-tauri/src/tray.rs`
- Modify: `src-tauri/capabilities/default.json`
- Test: компиляция/`cargo test` (команды с `AppHandle` не юнит-тестируются; ручные проверки в Task 8)

**Interfaces:**
- Consumes: `MonitorDescriptor`, `overlay_target_monitor`, `overlay::set_visible`, `overlay::is_visible`, `overlay::overlay_box_geometry_for_target`, `OverlayBox`, `clamp_overlay_box`, `effective_overlay_box`, `settings::save`, `Settings`, `AppState`, `CaptionStyle`.
- Produces:
  - `state.rs`:
    ```rust
    #[derive(Debug)]
    pub struct EditorSession {
        pub monitor: crate::overlay::MonitorDescriptor,
        pub overlay_was_visible: bool,
        pub main_was_visible: bool,
    }
    ```
    и поле `pub editor: Mutex<Option<EditorSession>>` в `AppState`;
  - `editor.rs`:
    ```rust
    pub const EDITOR_LABEL: &str = "overlay-edit";

    #[derive(serde::Serialize)]
    pub struct OverlayBoxLayout {
        pub x: f64,
        pub y: f64,
        pub width: f64,
        pub height: f64,
        pub monitor_width: f64,
        pub monitor_height: f64,
        pub margin: f64,
        pub min_width: f64,
        pub min_height: f64,
    }

    #[tauri::command] pub fn open_overlay_box_editor(app: AppHandle) -> Result<(), String>;
    #[tauri::command] pub fn get_overlay_box_layout(app: AppHandle) -> Result<OverlayBoxLayout, String>;
    #[tauri::command] pub fn apply_overlay_box_edit(app: AppHandle, x: f64, y: f64, width: f64, height: f64) -> Result<(), String>;
    #[tauri::command] pub fn close_overlay_box_editor(app: AppHandle) -> Result<(), String>;
    pub fn session_open(app: &AppHandle) -> bool;
    pub fn cleanup(app: &AppHandle);
    ```
    Реализация:
    - `open`: если сессия/окно уже есть — показать/сфокусировать окно `overlay-edit` и вернуться. Иначе получить настройки, разрешить целевой монитор через `overlay_target_monitor`; если монитора нет — `Err("No monitor available for the caption box editor.")`. Создать окно `overlay-edit` скрытым: URL `/`, прозрачное, без декораций, always-on-top, не в taskbar, non-resizable, невидимое; после создания поставить `PhysicalPosition` и `PhysicalSize` целевого монитора; показать и сфокусировать. Если создание/показ не удался — `Err`, видимость окон не менять. Запомнить видимость оверлея (`overlay::is_visible`) и главного окна (`get_webview_window("main").and_then(|w| w.is_visible().ok())`), записать `EditorSession`, скрыть оверлей (`overlay::set_visible(&app, false)`) и главное окно (`window.hide()`), затем показать редактор. При ошибке скрытия/показа вернуть исходную видимость и ошибку.
    - `get_overlay_box_layout`: если есть сессия — взять её монитор, иначе разрешить монитор из сохранённых настроек; `monitor_width/height` = логический размер монитора (`size / scale_factor`); `effective_overlay_box(&settings, logical_size)`; вернуть поля `OverlayBoxLayout` с `margin = overlay::BOX_MARGIN`, `min_width = BOX_MIN_WIDTH`, `min_height = BOX_MIN_HEIGHT`.
    - `apply_overlay_box_edit`: сессия обязательна; взять копию закреплённого монитора (не держать mutex во время закрытия окна); посчитать `monitor_logical`; `clamp_overlay_box(OverlayBox { x, y, width, height }, monitor_logical)`; получить текущие настройки, выставить `caption_style = FixedBox`, `box_x = Some(box.x)`, `box_y = Some(box.y)`, `box_width = box.width`, `box_height = box.height`; сохранить `settings::save(&settings::settings_path(&app), &settings)`; обновить `state.set_settings(settings.clone())`; применить `overlay::overlay_box_geometry_for_target(&app, box_, &monitor)`; отправить `settings-updated` (`app.emit("settings-updated", &settings)`); **не закрывать окно** (закрытие делает фронтенд после успеха, чтобы IPC-ответ дошёл).
    - `close_overlay_box_editor`: если окно `overlay-edit` есть — `window.close()` (закрытие вызовет `cleanup`); если окна нет, но сессия есть — `cleanup`; вернуть `Ok`/ошибку.
    - `cleanup`: взять `EditorSession` из `AppState` (так, чтобы `session_open` стал false), если `overlay_was_visible` — `overlay::set_visible(app, true)`, если `main_was_visible` — `crate::show_main_window(app)` (сессия уже снята, поэтому гейт не мешает); не закрывать редактор (он уже закрывается).
    - `session_open`: `app.try_state::<AppState>()` → `editor.lock().ok().is_some_and(|guard| guard.is_some())`; если состояния ещё нет — `false`.
  - `lib.rs`: `pub mod editor;`; зарегистрировать 4 команды в `generate_handler!`; добавить `editor: Mutex::new(None)` в `AppState` в setup; `show_main_window` должен в начале делать `if editor::session_open(app) { return; }` (cleanup снимает сессию до вызова, поэтому восстановление главного окна проходит); в `on_window_event` добавить ветку для `window.label() == editor::EDITOR_LABEL`: на `CloseRequested` вызвать `editor::cleanup(window.app_handle())` (и не прятать окно в трей); хоткей-обработчик не вызывать `toggle_visible` при `editor::session_open(app)`.
  - `tray.rs`: пункт Toggle overlay не переключает оверлей при `editor::session_open(app)`; Settings по-прежнему вызывает `show_main_window` (гейт внутри); Quit работает.
  - `commands.rs`: `set_settings`, `start_capture`, `stop_capture`, `set_overlay_visible` при `editor::session_open(&app)` возвращают `Err("Close the caption box editor first.".to_owned())`; `set_overlay_content_height` уже является no-op в `FixedBox` (Task 4) и не требует отдельного гейта; команды редактора не гейтить. Минимальные сигнатуры не менять.
  - `capabilities/default.json`: `"windows": ["main", "overlay", "overlay-edit"]`.
  - Примечание: команда `close_overlay_box_editor` заменяет `cancel_overlay_box_edit` из дизайна; Apply не закрывает окно сам — фронтенд вызывает close после успешного apply. Поведение кнопок Apply/Cancel при этом совпадает с дизайном.

- [ ] **Step 1: Add session state and editor module**

Добавить `EditorSession` и поле в `AppState`; новый `editor.rs` с командами/сессией/очисткой по Interfaces; `lib.rs` объявляет модуль и добавляет `editor: Mutex::new(None)`.

- [ ] **Step 2: Window lifecycle, commands, gating, capabilities**

Реализовать открытие/закрытие окна, закрепление монитора, скрытие/восстановление `main` и `overlay`, `cleanup`; зарегистрировать команды; добавить ветку закрытия редактора в `on_window_event`; загейтить `show_main_window`, хоткей, Toggle tray и команды из Interfaces; обновить capability.

- [ ] **Step 3: Verify compile/tests**

Run: `cargo test --offline` (из `src-tauri`) — PASS.
Run: `cargo build --offline` (из `src-tauri`) — success.
Run: `npm run build` — success.

- [ ] **Step 4: Commit**

```powershell
git add src-tauri/src/editor.rs src-tauri/src/state.rs src-tauri/src/lib.rs src-tauri/src/commands.rs src-tauri/src/tray.rs src-tauri/capabilities/default.json
git commit -m "feat: add modal caption box editor session"
```

---

### Task 6: Editor frontend and geometry tests

**Files:**
- Create: `src/lib/caption-box.ts`
- Create: `scripts/caption-box.test.mjs`
- Create: `src/lib/components/overlay/OverlayEditor.svelte`
- Modify: `src/lib/ipc.ts`
- Modify: `src/routes/+page.svelte`
- Modify: `package.json`

**Interfaces:**
- Consumes: команды `get_overlay_box_layout`, `apply_overlay_box_edit`, `close_overlay_box_editor`; `settingsStore`, `initSettingsStore`; `previewSubtitleSnapshot`; `CaptionSurface`; `settingsStore.max_lines/font_size/preliminary_opacity`.
- Produces:
  - `caption-box.ts`:
    ```ts
    export interface BoxRect { x: number; y: number; width: number; height: number; }
    export interface BoxBounds {
      monitor_width: number; monitor_height: number;
      margin: number; min_width: number; min_height: number;
    }
    export function clampBox(box: BoxRect, bounds: BoxBounds): BoxRect;
    export function moveBox(box: BoxRect, dx: number, dy: number, bounds: BoxBounds): BoxRect;
    export function resizeBox(box: BoxRect, dw: number, dh: number, bounds: BoxBounds): BoxRect;
    ```
    Семантика: `available_w = max(0, monitor_width - 2*margin)`, `available_h` аналогично; `min_eff = min(min_width, available_w)`; `clampBox` прижимает `width/height` к `[min_eff, available]`, затем `x/y` к `[margin, max(margin, monitor - margin - size)]`; `moveBox` двигает x/y и прижимает; `resizeBox` меняет только width/height, x/y фиксированы, ширина ограничена также `monitor_width - margin - box.x`, высота — `monitor_height - margin - box.y`, и минимумом.
  - `ipc.ts`: `OverlayBoxLayout` (поля как Rust `OverlayBoxLayout`), `openOverlayBoxEditor(): Promise<void>`, `getOverlayBoxLayout(): Promise<OverlayBoxLayout>`, `applyOverlayBoxEdit(box: BoxRect): Promise<void>` (invoke с `x/y/width/height`), `closeOverlayBoxEditor(): Promise<void>`.
  - `OverlayEditor.svelte`: полноэкранный редактор. На mount — `initSettingsStore()`, `getOverlayBoxLayout()`, начальное состояние box; ошибки показывать. Рендер: корень на весь монитор с лёгким затемнением; пунктирный бокс по `left/top/width/height` с `CaptionSurface mode="box"` и примером `previewSubtitleSnapshot` (финальные строки обрезаны по `settingsStore.max_lines`, как в Overlay), ручка ресайза в правом нижнем углу; верхняя панель: подсказка `Drag to move, drag the corner to resize. Enter to apply, Esc to cancel.` и кнопки `Apply`/`Cancel`; область ошибки. Drag внутри бокса — `moveBox`; drag ручки — `resizeBox`; pointer capture; ограничение на лету через `BoxBounds` из layout. Apply: `await applyOverlayBoxEdit(box)`; при ошибке показать и не закрывать; при успехе `void closeOverlayBoxEditor().catch(() => {})`. Cancel/Esc — `void closeOverlayBoxEditor().catch(() => {})`. Enter — Apply (кроме случая, когда фокус на кнопке). Alt+F4/закрытие окна — закрытие обрабатывает бэкенд. Текст примера не выделяется. На `html`/`body` добавлять и снимать класс `overlay-edit-window`; глобальный CSS с этим классом делает фон документа прозрачным (`margin: 0; background: transparent; overflow: hidden`), аналогично `overlay-window` у оверлея.
  - `+page.svelte`: ветка `label === "overlay-edit"` → `<OverlayEditor />`; `overlay` → `<Overlay />`; иначе `<SettingsView />`.
  - `package.json`: `"test": "node scripts/overlay-layout.test.mjs && node scripts/caption-box.test.mjs"`.

- [ ] **Step 1: Write the failing geometry test**

Создать `scripts/caption-box.test.mjs`:

```js
import assert from "node:assert/strict";
import { clampBox, moveBox, resizeBox } from "../src/lib/caption-box.ts";

const bounds = {
  monitor_width: 1920,
  monitor_height: 1080,
  margin: 24,
  min_width: 320,
  min_height: 80,
};
const base = { x: 360, y: 816, width: 1200, height: 240 };

assert.deepEqual(
  clampBox({ x: -100, y: 2000, width: 500, height: 10 }, bounds),
  { x: 24, y: 976, width: 500, height: 80 },
);
assert.deepEqual(
  moveBox(base, -500, 500, bounds),
  { x: 24, y: 816, width: 1200, height: 240 },
);
assert.deepEqual(
  resizeBox(base, 1000, 1000, bounds),
  { x: 360, y: 816, width: 1536, height: 240 },
);
assert.deepEqual(
  resizeBox(base, -10000, -10000, bounds),
  { x: 360, y: 816, width: 320, height: 80 },
);
console.log("caption-box tests passed");
```

- [ ] **Step 2: Run it to verify it fails**

Run: `node scripts/caption-box.test.mjs`.
Expected: `ERR_MODULE_NOT_FOUND` / отсутствие `caption-box.ts` или экспортов.

- [ ] **Step 3: Implement caption-box.ts, IPC and the editor UI**

Реализовать `caption-box.ts` по Interfaces; добавить типы/функции в `ipc.ts`; создать `OverlayEditor.svelte` по Interfaces; обновить `+page.svelte` и `package.json`.

- [ ] **Step 4: Run tests and checks**

Run: `npm test` — оба файла, PASS.
Run: `npm run check` — 0 errors/warnings.
Run: `npm run build` — success.

- [ ] **Step 5: Commit**

```powershell
git add src/lib/caption-box.ts scripts/caption-box.test.mjs src/lib/ipc.ts src/lib/components/overlay/OverlayEditor.svelte src/routes/+page.svelte package.json
git commit -m "feat: add caption box editor UI"
```

---

### Task 7: Settings UI and Edit box integration

**Files:**
- Modify: `src/lib/components/settings/SettingsView.svelte`
- Test: `npm run check`, `npm run build`; ручные проверки — Task 8

**Interfaces:**
- Consumes: `settingsStore.caption_style`, `settingsStore.box_width`, `settingsStore.box_height`; `saveSettings` (существующая); `openOverlayBoxEditor` из `ipc.ts`; `Switch`, `Button`, `Select` (существующие UI-компоненты).
- Produces: в карточке Subtitles переключатель `Fixed caption box`; при включённом режиме — строка `Box` с размером `W × H px` и кнопка `Edit box…`; `Position` скрыт; `Monitor` остаётся; обработчик Edit box сохраняет текущие настройки и открывает редактор; ошибки в `actionError`; состояние занятости кнопки.

- [ ] **Step 1: Add the switch and conditional fields**

В `SettingsView.svelte` в карточке Subtitles перед полями (или после Line lifetime) добавить:

```svelte
<div class="flex items-center justify-between gap-4">
  <div class="flex flex-col gap-1">
    <Label for="fixed-caption-box">Fixed caption box</Label>
    <p class="text-muted-foreground text-xs">
      Keep a fixed translucent box and fit the text inside it. Position and size are set
      with Edit box.
    </p>
  </div>
  <Switch
    id="fixed-caption-box"
    checked={settingsStore.caption_style === "fixed_box"}
    onCheckedChange={(checked) => {
      settingsStore.caption_style = checked ? "fixed_box" : "fit_text";
    }}
    aria-label="Fixed caption box"
  />
</div>
```

В блоке Position/Monitor: `{#if settingsStore.caption_style === "fit_text"}` рендерить существующий Select `Position`; `{:else}` — блок `Box` с текстом `${Math.round(settingsStore.box_width)} × ${Math.round(settingsStore.box_height)} px` и кнопкой `Edit box…`. `Monitor` рендерить в обоих режимах (сетка 1/2 колонок адаптируется). Обновить `CardDescription` карточки Subtitles, упомянув caption style.

- [ ] **Step 2: Implement the Edit handler and busy state**

Добавить `let openingEditor = $state(false);` и:

```ts
async function handleEditBox(): Promise<void> {
  openingEditor = true;
  actionError = null;
  try {
    await saveSettings(settingsStore);
    await openOverlayBoxEditor();
  } catch (err) {
    actionError = errorMessage(err);
  } finally {
    openingEditor = false;
  }
}
```

Кнопка `Edit box…` вызывает `handleEditBox`, `disabled={saving || openingEditor}`. Ошибка отображается существующей областью `actionError` в карточке Capture/настроек. `import { openOverlayBoxEditor } from "$lib/ipc";` (или из существующего импорта `ipc`). `Save`, `Preview subtitles`, `Start` не менять по поведению; Start по-прежнему сохраняет настройки.

- [ ] **Step 3: Verify compile/build**

Run: `npm run check` — 0 errors/warnings.
Run: `npm run build` — success.

- [ ] **Step 4: Commit**

```powershell
git add src/lib/components/settings/SettingsView.svelte
git commit -m "feat: add fixed caption box settings"
```

---

### Task 8: Documentation and acceptance verification

**Files:**
- Modify: `README.md`

**Interfaces:**
- Consumes: реализованный функционал Tasks 1–7.
- Produces: обновлённая английская документация и ручной чек-лист; результат полной проверки в отчёте задачи.

- [ ] **Step 1: Update README**

В README (английский):
- В Usage добавить описание `Fixed caption box`: включение в Subtitles; `Edit box…` открывает полноэкранный редактор на выбранном мониторе (drag/resize, Apply/Esc, главное окно настроек скрыто на время); в этом режиме `Position` скрыт, `Monitor` остаётся; текст фиксированного шрифта переносится и обрезается внутри бокса, старые строки уходят сверху; пустой бокс не показывается.
- В Limitations: фиксированный шрифт без автоуменьшения/прокрутки; старые строки обрезаются; редактор работает только на выбранном мониторе (перенос на другой — через выбор монитора и повторный Edit); пустой бокс скрыт.
- В Manual verification checklist добавить пункты:
  - Fixed caption box: Preview/реальный текст в фиксированном боксе; размер не меняется при росте текста; старые строки обрезаются, новые и предварительная видны; пустой бокс скрыт; шрифт не уменьшается; левое выравнивание.
  - Edit box: модальный редактор на выбранном мониторе; главное окно настроек скрыто; обычный оверлей скрыт; drag/resize с ограничениями; Apply; Cancel/Esc; Alt+F4; после выхода окно настроек и оверлей возвращаются; оверлей клик-сквозной и always-on-top; трей Settings/Toggle и Ctrl+Shift+O не обходят модальность; Quit работает.
  - Редактор при запущенном захвате: захват идёт, редактор показывает пример, после выхода живой текст появляется снова.
  - Мониторы/DPI: второй монитор и масштаб ≠ 100%; прижатие к отступам/минимумам; fallback на primary при отключённом мониторе; смена монитора в Fixed box.
  - Сохранение: размер/положение/режим переживают перезапуск; старые `settings.json` загружаются, старые настройки не сброшены.
  - `fit_text` не изменился: Position снова виден, авто-высота, центрирование.
  - Режимы переключаются без перезапуска и без потери состояния захвата.
- В Testing/Usage не добавлять русский текст; все надписи — английские.

- [ ] **Step 2: Run the full headless verification**

Run from the repository root, unless noted:
- `cargo fmt --check` (в `src-tauri`; ожидается pass; исправить форматирование при необходимости).
- `cargo test --offline` в `src-tauri` — PASS.
- `npm test` — PASS (оба Node-теста).
- `npm run check` — 0 errors/warnings.
- `npm run build` — success.
- Если модели подготовлены: `TRANSLATIONCHIP_MODELS_DIR=<worktree>\models; cargo test --offline -- --ignored --test-threads=1` — PASS (функция не меняет ASR/перевод, но полный прогон полезен).
- GUI headless не запускать; ручные пункты — владельцу.

- [ ] **Step 3: Commit**

```powershell
git add README.md
git commit -m "docs: document the fixed caption box and editor"
```

- [ ] **Step 4: Record verification results in the task report**

Записать выполненные команды и результаты; перечислить, что осталось на ручную проверку владельцу (GUI).
