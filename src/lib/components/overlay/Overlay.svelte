<script lang="ts">
  import { onMount } from "svelte";
  import { initSettingsStore, settingsStore } from "$lib/settings-store.svelte";
  import { initSubtitleStore, subtitleStore } from "$lib/subtitle-store.svelte";
  import PreliminaryLine from "./PreliminaryLine.svelte";
  import SubtitleStack from "./SubtitleStack.svelte";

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
</script>

{#if hasContent}
  <div
    class={["overlay-root", topAnchored && "overlay-root-top"]}
    aria-live="polite"
  >
    <div class="overlay-backdrop">
      <SubtitleStack finals={visibleFinals} fontSize={settingsStore.font_size} />
      {#if preliminary}
        <PreliminaryLine
          text={preliminary}
          fontSize={settingsStore.font_size}
          opacity={settingsStore.preliminary_opacity}
        />
      {/if}
    </div>
  </div>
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

  .overlay-backdrop {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    max-width: 1140px;
    padding: 10px 20px;
    border-radius: 14px;
    background: rgb(6 8 12 / 0.66);
    color: #ffffff;
    font-family: "Space Grotesk Variable", sans-serif;
    text-align: center;
    text-shadow:
      0 2px 4px rgb(0 0 0 / 0.9),
      0 0 12px rgb(0 0 0 / 0.7);
  }
</style>
