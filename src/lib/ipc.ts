import { invoke } from "@tauri-apps/api/core";
import { emit, listen, type UnlistenFn } from "@tauri-apps/api/event";

/** Processing state of a finalized subtitle line. */
export type FinalStatus = "english_only" | "pending" | "translated" | "failed";

/** A finalized (committed) sentence shown in the overlay. */
export interface FinalLine {
  id: number;
  english: string;
  russian: string | null;
  status: FinalStatus;
}

/** Full subtitle state emitted by the backend on the `subtitles` event. */
export interface SubtitleSnapshot {
  finals: FinalLine[];
  preliminary: string | null;
}

/** A display monitor returned by the `list_monitors` command. */
export interface MonitorInfo {
  name: string;
  width: number;
  height: number;
  is_primary: boolean;
}

/** Lists the monitors available to the overlay. */
export function listMonitors(): Promise<MonitorInfo[]> {
  return invoke<MonitorInfo[]>("list_monitors");
}

/** Sample state used by the "Preview subtitles" button. */
export const previewSubtitleSnapshot: SubtitleSnapshot = {
  finals: [
    {
      id: 1,
      english: "Are you ready for the match?",
      russian: "Ты готов к матчу?",
      status: "translated",
    },
    {
      id: 2,
      english: "I think we should push mid first.",
      russian: "Я думаю, сначала нужно пойти в центр.",
      status: "translated",
    },
    {
      id: 3,
      english: "Wait, they are rotating top.",
      russian: null,
      status: "pending",
    },
  ],
  preliminary: "I think they are going for the...",
};

/** Subscribes to subtitle snapshot updates and returns the unlisten function. */
export function listenSubtitles(
  handler: (snapshot: SubtitleSnapshot) => void,
): Promise<UnlistenFn> {
  return listen<SubtitleSnapshot>("subtitles", (event) => handler(event.payload));
}

/** Emits a subtitle snapshot to every window (used by the preview button). */
export function emitSubtitles(snapshot: SubtitleSnapshot): Promise<void> {
  return emit<SubtitleSnapshot>("subtitles", snapshot);
}

/** Shows or hides the overlay window from the backend. */
export function setOverlayVisible(visible: boolean): Promise<void> {
  return invoke<void>("set_overlay_visible", { visible });
}

/**
 * Fits the overlay window to the height of its rendered content in logical
 * pixels, re-anchoring it on its monitor.
 */
export function setOverlayContentHeight(height: number): Promise<void> {
  return invoke<void>("set_overlay_content_height", { height });
}

/** Emits the sample snapshot and shows the overlay. */
export async function previewSubtitles(): Promise<void> {
  await emitSubtitles(previewSubtitleSnapshot);
  await setOverlayVisible(true);
}
