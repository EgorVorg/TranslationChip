<script lang="ts">
  import { onMount } from "svelte";
  import { setOverlayContentHeight } from "$lib/ipc";
  import { horizontalAlignment } from "$lib/overlay-layout";
  import { initSettingsStore, settingsStore } from "$lib/settings-store.svelte";
  import { initSubtitleStore, subtitleStore } from "$lib/subtitle-store.svelte";
  import CaptionSurface from "./CaptionSurface.svelte";

  onMount(() => {
    // Only the overlay window gets a transparent document; the settings
    // window loads this component's CSS too, so the rule is scoped by class.
    document.documentElement.classList.add("overlay-window");
    document.body.classList.add("overlay-window");

    initSubtitleStore().catch((error: unknown) => {
      console.error("Failed to listen for subtitle updates:", error);
    });
    // Each webview has its own module instance, so the overlay needs its own
    // settings subscription; it follows the settings window's saves through
    // `settings-updated`.
    initSettingsStore().catch((error: unknown) => {
      console.error("Failed to load settings:", error);
    });

    return () => {
      document.documentElement.classList.remove("overlay-window");
      document.body.classList.remove("overlay-window");
    };
  });

  const finals = $derived(subtitleStore.finals);
  const maxFinals = $derived(Math.max(0, settingsStore.max_lines));
  // The backend already trims to `max_lines`; slicing here keeps the preview
  // snapshot (which is generated in the frontend) within the same limit.
  const visibleFinals = $derived(maxFinals === 0 ? [] : finals.slice(-maxFinals));
  const preliminary = $derived(subtitleStore.preliminary);
  const topAnchored = $derived(
    settingsStore.position === "top_center" ||
      settingsStore.position === "top_left" ||
      settingsStore.position === "top_right",
  );
  const hasContent = $derived(visibleFinals.length > 0 || Boolean(preliminary));
  const horizontal = $derived(horizontalAlignment(settingsStore.position));
  const boxMode = $derived(settingsStore.caption_style === "fixed_box");

  /**
   * Reports the rendered stack height, including wrapped lines, so the backend
   * can resize the overlay window to fit it. A `ResizeObserver` catches new
   * lines, font changes and re-wraps when the window width changes.
   */
  function fitOverlay(node: HTMLElement) {
    const backdrop = node.querySelector<HTMLElement>(".overlay-backdrop");
    if (!backdrop) return;

    let reported = -1;
    const report = (): void => {
      const style = getComputedStyle(node);
      const padding =
        Number.parseFloat(style.paddingTop) +
        Number.parseFloat(style.paddingBottom);
      const height = Math.ceil(backdrop.getBoundingClientRect().height + padding);
      if (Math.abs(height - reported) < 0.5) return;
      reported = height;
      setOverlayContentHeight(height).catch((error: unknown) => {
        console.error("Failed to resize the overlay:", error);
      });
    };

    const observer = new ResizeObserver(report);
    observer.observe(backdrop);
    report();

    return () => {
      observer.disconnect();
    };
  }
</script>

{#if hasContent}
  {#if boxMode}
    <div class="overlay-root overlay-root-box" aria-live="polite">
      <CaptionSurface
        finals={visibleFinals}
        preliminary={preliminary}
        fontSize={settingsStore.font_size}
        preliminaryOpacity={settingsStore.preliminary_opacity}
        mode="box"
      />
    </div>
  {:else}
    <div
      class={[
        "overlay-root",
        topAnchored && "overlay-root-top",
        horizontal === "left" && "overlay-root-left",
        horizontal === "right" && "overlay-root-right",
      ]}
      {@attach fitOverlay}
      aria-live="polite"
    >
      <CaptionSurface
        finals={visibleFinals}
        preliminary={preliminary}
        fontSize={settingsStore.font_size}
        preliminaryOpacity={settingsStore.preliminary_opacity}
        mode="fit"
      />
    </div>
  {/if}
{/if}

<style>
  :global(html.overlay-window),
  :global(body.overlay-window) {
    margin: 0;
    background: transparent !important;
    overflow: hidden;
  }

  .overlay-root {
    position: fixed;
    inset: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: flex-end;
    padding: 20px 28px 28px;
    pointer-events: none;
    user-select: none;
  }

  /* Top-anchored presets keep the subtitles at the top edge of their window. */
  .overlay-root-top {
    justify-content: flex-start;
  }

  /* Left/right presets keep the backdrop at the matching edge of the window. */
  .overlay-root-left {
    align-items: flex-start;
  }

  .overlay-root-right {
    align-items: flex-end;
  }

  /* The fixed box fills the window, so the root adds no padding around it. */
  .overlay-root-box {
    padding: 0;
  }
</style>
