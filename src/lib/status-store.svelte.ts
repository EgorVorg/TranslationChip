import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { settingsStore, type AudioSource } from "./settings-store.svelte";

/** Lifecycle state of the capture pipeline (mirror of `CaptureState`). */
export type CaptureState = "stopped" | "starting" | "running" | "error";

/** Snapshot of the capture pipeline (mirror of `CaptureStatus`). */
export interface CaptureStatus {
  state: CaptureState;
  source: AudioSource | null;
  message: string | null;
}

/** Result of checking the models folder (mirror of `ModelStatus`). */
export interface ModelStatus {
  dir: string;
  asr: boolean;
  vad: boolean;
  ct2: boolean;
  missing: string[];
}

/** Reply of the `get_status` command. */
export interface AppStatus {
  capture: CaptureStatus;
  models: ModelStatus;
}

/** Latest capture status, updated by `capture-status` events. */
export const captureStatus = $state<CaptureStatus>({
  state: "stopped",
  source: null,
  message: null,
});

/** Latest model check; `current` stays null until `get_status` resolves. */
export const modelsStatus = $state<{ current: ModelStatus | null }>({ current: null });

let initialization: Promise<void> | null = null;
let unlisten: UnlistenFn | null = null;
/** Counts status events so a slow `get_status` reply cannot overwrite a newer one. */
let statusEvents = 0;

function applyCapture(status: CaptureStatus): void {
  captureStatus.state = status.state;
  captureStatus.source = status.source ? { ...status.source } : null;
  captureStatus.message = status.message;
}

/**
 * Subscribes to `capture-status` and then loads the current status via
 * `get_status`. Listening first means no event that arrives during the initial
 * load is lost. Safe to call more than once.
 */
export function initStatusStore(): Promise<void> {
  initialization ??= (async () => {
    unlisten = await listen<CaptureStatus>("capture-status", (event) => {
      statusEvents += 1;
      applyCapture(event.payload);
    });
    await refreshStatus();
  })().catch((error: unknown) => {
    unlisten?.();
    unlisten = null;
    initialization = null;
    throw error;
  });

  return initialization;
}

/**
 * Re-reads the capture and model status. The capture snapshot is ignored when
 * a `capture-status` event arrived while the request was in flight.
 */
export async function refreshStatus(): Promise<void> {
  const seen = statusEvents;
  const status = await invoke<AppStatus>("get_status");
  modelsStatus.current = status.models;
  if (statusEvents === seen) {
    applyCapture(status.capture);
  }
}

/** Starts capture for the selected source. */
export async function startCapture(): Promise<void> {
  const source = settingsStore.source;
  if (!source) {
    throw new Error("Select an audio source first.");
  }
  await invoke("start_capture", { source });
}

/** Stops capture and ends the recognition session. */
export async function stopCapture(): Promise<void> {
  await invoke("stop_capture");
}

/** Opens the models folder, creating it if necessary. */
export async function openModelsFolder(): Promise<void> {
  await invoke("open_models_folder");
}

/** Releases the event subscription (for tests / hot reload). */
export function destroyStatusStore(): void {
  unlisten?.();
  unlisten = null;
  initialization = null;
}
