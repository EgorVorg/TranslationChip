<script lang="ts">
  import { onMount } from "svelte";
  import {
    applyOverlayBoxEdit,
    closeOverlayBoxEditor,
    getOverlayBoxLayout,
    previewSubtitleSnapshot,
    type OverlayBoxLayout,
  } from "$lib/ipc";
  import {
    moveBox,
    resizeBox,
    type BoxBounds,
    type BoxRect,
  } from "$lib/caption-box";
  import { initSettingsStore, settingsStore } from "$lib/settings-store.svelte";
  import CaptionSurface from "./CaptionSurface.svelte";

  interface DragState {
    kind: "move" | "resize";
    pointerId: number;
    startX: number;
    startY: number;
    origin: BoxRect;
  }

  let layout = $state<OverlayBoxLayout | null>(null);
  let box = $state<BoxRect>({ x: 0, y: 0, width: 0, height: 0 });
  let error = $state<string | null>(null);
  let applying = $state(false);
  let drag: DragState | null = null;

  const maxFinals = $derived(Math.max(0, settingsStore.max_lines));
  // The sample is generated in the frontend, so slice it here to the same
  // limit the backend enforces for live finals.
  const visibleFinals = $derived(
    maxFinals === 0 ? [] : previewSubtitleSnapshot.finals.slice(-maxFinals),
  );

  onMount(() => {
    document.documentElement.classList.add("overlay-edit-window");
    document.body.classList.add("overlay-edit-window");

    initSettingsStore().catch((err: unknown) => {
      console.error("Failed to load settings:", err);
      error = errorMessage(err);
    });
    getOverlayBoxLayout()
      .then((loaded) => {
        layout = loaded;
        box = {
          x: loaded.x,
          y: loaded.y,
          width: loaded.width,
          height: loaded.height,
        };
      })
      .catch((err: unknown) => {
        console.error("Failed to load the caption box layout:", err);
        error = errorMessage(err);
      });

    return () => {
      document.documentElement.classList.remove("overlay-edit-window");
      document.body.classList.remove("overlay-edit-window");
    };
  });

  function errorMessage(err: unknown): string {
    return err instanceof Error ? err.message : String(err);
  }

  function boundsOf(loaded: OverlayBoxLayout): BoxBounds {
    return {
      monitor_width: loaded.monitor_width,
      monitor_height: loaded.monitor_height,
      margin: loaded.margin,
      min_width: loaded.min_width,
      min_height: loaded.min_height,
    };
  }

  function startDrag(event: PointerEvent): void {
    if (!layout || drag || applying || event.button !== 0 || !event.isPrimary) return;
    const current = event.currentTarget;
    if (!(current instanceof Element)) return;
    const target = event.target;
    const kind =
      target instanceof Element && target.closest(".editor-handle") !== null
        ? "resize"
        : "move";
    event.preventDefault();
    current.setPointerCapture(event.pointerId);
    drag = {
      kind,
      pointerId: event.pointerId,
      startX: event.clientX,
      startY: event.clientY,
      origin: { ...box },
    };
  }

  function dragMove(event: PointerEvent): void {
    if (!layout || !drag || event.pointerId !== drag.pointerId) return;
    const bounds = boundsOf(layout);
    const dx = event.clientX - drag.startX;
    const dy = event.clientY - drag.startY;
    box =
      drag.kind === "move"
        ? moveBox(drag.origin, dx, dy, bounds)
        : resizeBox(drag.origin, dx, dy, bounds);
  }

  function endDrag(event: PointerEvent): void {
    if (!drag || event.pointerId !== drag.pointerId) return;
    drag = null;
    const current = event.currentTarget;
    if (current instanceof Element && current.hasPointerCapture(event.pointerId)) {
      current.releasePointerCapture(event.pointerId);
    }
  }

  async function apply(): Promise<void> {
    if (applying || !layout) return;
    applying = true;
    error = null;
    try {
      await applyOverlayBoxEdit(box);
      // The backend only closes the editor through this command, and the
      // window teardown may reject its promise.
      void closeOverlayBoxEditor().catch(() => {});
    } catch (err) {
      error = errorMessage(err);
    } finally {
      applying = false;
    }
  }

  function cancel(): void {
    if (applying) return;
    void closeOverlayBoxEditor().catch(() => {});
  }

  function handleKeydown(event: KeyboardEvent): void {
    if (event.key === "Escape") {
      event.preventDefault();
      cancel();
      return;
    }
    if (event.key !== "Enter" || applying) return;
    // A focused button handles Enter itself (Apply applies, Cancel cancels).
    const target = event.target;
    if (target instanceof Element && target.closest("button") !== null) return;
    event.preventDefault();
    void apply();
  }
</script>

<svelte:window onkeydown={handleKeydown} />

<div class="editor-root">
  <div class="editor-top">
    <header class="editor-toolbar">
      <p class="editor-hint">
        Drag to move, drag the corner to resize. Enter to apply, Esc to cancel.
      </p>
      <div class="editor-actions">
        <button
          type="button"
          class="editor-button editor-button-primary"
          onclick={() => void apply()}
          disabled={applying || !layout}
        >
          Apply
        </button>
        <button type="button" class="editor-button" onclick={cancel} disabled={applying}>
          Cancel
        </button>
      </div>
    </header>

    {#if error}
      <p class="editor-error" role="alert">{error}</p>
    {/if}
  </div>

  {#if layout}
    <div
      class="editor-box"
      style:left={`${box.x}px`}
      style:top={`${box.y}px`}
      style:width={`${box.width}px`}
      style:height={`${box.height}px`}
      role="group"
      aria-label="Caption box"
      onpointerdown={startDrag}
      onpointermove={dragMove}
      onpointerup={endDrag}
      onpointercancel={endDrag}
      onlostpointercapture={endDrag}
    >
      <div class="caption-sample">
        <CaptionSurface
          finals={visibleFinals}
          preliminary={previewSubtitleSnapshot.preliminary}
          fontSize={settingsStore.font_size}
          preliminaryOpacity={settingsStore.preliminary_opacity}
          mode="box"
        />
      </div>
      <div class="editor-handle" aria-hidden="true"></div>
    </div>
  {/if}
</div>

<style>
  :global(html.overlay-edit-window),
  :global(body.overlay-edit-window) {
    margin: 0;
    background: transparent !important;
    overflow: hidden;
  }

  .editor-root {
    position: fixed;
    inset: 0;
    overflow: hidden;
    color: #ffffff;
    background: rgb(0 0 0 / 0.25);
    font-family: "Space Grotesk Variable", sans-serif;
    user-select: none;
    -webkit-user-select: none;
  }

  .editor-top {
    position: absolute;
    top: 0;
    right: 0;
    left: 0;
    z-index: 20;
    display: flex;
    flex-direction: column;
    align-items: center;
    pointer-events: none;
  }

  .editor-toolbar {
    box-sizing: border-box;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    width: 100%;
    padding: 12px 24px;
    background: rgb(6 8 12 / 0.82);
    border-bottom: 1px solid rgb(255 255 255 / 0.12);
    pointer-events: none;
  }

  .editor-hint {
    margin: 0;
    font-size: 14px;
    line-height: 1.35;
  }

  .editor-actions {
    display: flex;
    flex-shrink: 0;
    gap: 8px;
    pointer-events: auto;
  }

  .editor-button {
    padding: 7px 16px;
    color: #ffffff;
    font: inherit;
    font-size: 14px;
    font-weight: 600;
    line-height: 1.2;
    background: rgb(255 255 255 / 0.12);
    border: 1px solid rgb(255 255 255 / 0.35);
    border-radius: 8px;
    cursor: pointer;
  }

  .editor-button:hover:not(:disabled) {
    background: rgb(255 255 255 / 0.22);
  }

  .editor-button:focus-visible {
    outline: 2px solid #ffffff;
    outline-offset: 2px;
  }

  .editor-button:disabled {
    cursor: default;
    opacity: 0.5;
  }

  .editor-button-primary {
    color: #0b0d12;
    background: #ffffff;
    border-color: transparent;
  }

  .editor-button-primary:hover:not(:disabled) {
    background: #e6e8ec;
  }

  .editor-error {
    max-width: min(720px, calc(100vw - 48px));
    margin: 12px 24px 0;
    padding: 10px 16px;
    color: #ffffff;
    font-size: 14px;
    line-height: 1.35;
    background: rgb(127 29 29 / 0.94);
    border: 1px solid rgb(248 113 113 / 0.7);
    border-radius: 8px;
    pointer-events: none;
  }

  .editor-box {
    position: absolute;
    z-index: 1;
    border-radius: 14px;
    cursor: move;
    touch-action: none;
  }

  .editor-box::after {
    position: absolute;
    inset: 0;
    z-index: 1;
    border: 2px dashed rgb(255 255 255 / 0.9);
    border-radius: 14px;
    content: "";
    pointer-events: none;
  }

  .caption-sample {
    width: 100%;
    height: 100%;
    pointer-events: none;
    user-select: none;
    -webkit-user-select: none;
  }

  .editor-handle {
    position: absolute;
    right: 0;
    bottom: 0;
    z-index: 2;
    width: 32px;
    height: 32px;
    cursor: nwse-resize;
  }

  .editor-handle::before {
    position: absolute;
    right: 7px;
    bottom: 7px;
    width: 14px;
    height: 14px;
    border-right: 2px solid rgb(255 255 255 / 0.9);
    border-bottom: 2px solid rgb(255 255 255 / 0.9);
    content: "";
  }
</style>
