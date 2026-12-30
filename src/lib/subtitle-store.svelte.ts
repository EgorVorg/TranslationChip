import { listenSubtitles, type SubtitleSnapshot } from "./ipc";

/** Latest snapshot received from the backend. */
export const subtitleStore = $state<SubtitleSnapshot>({
  finals: [],
  preliminary: null,
});

let initialization: Promise<void> | null = null;

/**
 * Subscribes to the backend's `subtitles` event and mirrors each snapshot into
 * {@link subtitleStore}. Safe to call more than once.
 */
export function initSubtitleStore(): Promise<void> {
  initialization ??= listenSubtitles((snapshot) => {
    subtitleStore.finals = snapshot.finals;
    subtitleStore.preliminary = snapshot.preliminary;
  })
    .then(() => undefined)
    .catch((error: unknown) => {
      initialization = null;
      throw error;
    });

  return initialization;
}
