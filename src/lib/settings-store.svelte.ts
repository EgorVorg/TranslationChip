import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

/** Identifies an audio endpoint plus the process using it. */
export interface AudioSource {
  endpoint_id: string;
  endpoint_name: string;
  process_name: string;
  pid: number;
  display_name: string;
}

/** Anchor of the overlay on its monitor (snake_case to match serde). */
export type OverlayPosition =
  | "bottom_center"
  | "top_center"
  | "bottom_left"
  | "bottom_right"
  | "top_left"
  | "top_right";

/** How the caption backdrop is sized and positioned (snake_case to match serde). */
export type CaptionStyle = "fit_text" | "fixed_box";

/** Mirror of `src-tauri/src/settings.rs::Settings`. */
export interface Settings {
  source: AudioSource | null;
  translate: boolean;
  font_size: number;
  preliminary_opacity: number;
  position: OverlayPosition;
  monitor: string | null;
  caption_style: CaptionStyle;
  box_x: number | null;
  box_y: number | null;
  box_width: number;
  box_height: number;
  max_lines: number;
  line_ttl_secs: number;
  threads: number;
  low_cpu: boolean;
}

/** Default settings matching the Rust implementation. */
export function defaultSettings(): Settings {
  return {
    source: null,
    translate: true,
    font_size: 28,
    preliminary_opacity: 0.55,
    position: "bottom_center",
    monitor: null,
    caption_style: "fit_text",
    box_x: null,
    box_y: null,
    box_width: 1200,
    box_height: 240,
    max_lines: 3,
    line_ttl_secs: 12,
    threads: 2,
    low_cpu: false,
  };
}

/** Live settings shared with the backend, updated by `settings-updated`. */
export const settingsStore = $state<Settings>(defaultSettings());

let initialization: Promise<void> | null = null;
let unlisten: UnlistenFn | null = null;

function apply(settings: Settings): void {
  settingsStore.source = settings.source ? { ...settings.source } : null;
  settingsStore.translate = settings.translate;
  settingsStore.font_size = settings.font_size;
  settingsStore.preliminary_opacity = settings.preliminary_opacity;
  settingsStore.position = settings.position;
  settingsStore.monitor = settings.monitor;
  settingsStore.caption_style = settings.caption_style;
  settingsStore.box_x = settings.box_x;
  settingsStore.box_y = settings.box_y;
  settingsStore.box_width = settings.box_width;
  settingsStore.box_height = settings.box_height;
  settingsStore.max_lines = settings.max_lines;
  settingsStore.line_ttl_secs = settings.line_ttl_secs;
  settingsStore.threads = settings.threads;
  settingsStore.low_cpu = settings.low_cpu;
}

/**
 * Loads settings via `get_settings` and subscribes to `settings-updated`.
 * Safe to call more than once.
 */
export function initSettingsStore(): Promise<void> {
  initialization ??= Promise.all([
    invoke<Settings>("get_settings").then(apply),
    listen<Settings>("settings-updated", (event) => apply(event.payload)).then((fn) => {
      unlisten = fn;
    }),
  ])
    .then(() => undefined)
    .catch((error: unknown) => {
      initialization = null;
      throw error;
    });

  return initialization;
}

/** Persists the given settings through `set_settings` and mirrors them locally. */
export async function saveSettings(settings: Settings): Promise<void> {
  const snapshot: Settings = { ...settings };
  await invoke("set_settings", { settings: snapshot });
  apply(snapshot);
}

/** Releases the event subscription (for tests / hot reload). */
export function destroySettingsStore(): void {
  unlisten?.();
  unlisten = null;
  initialization = null;
}
