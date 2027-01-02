<script lang="ts">
  import type { FinalLine } from "$lib/ipc";
  import PreliminaryLine from "./PreliminaryLine.svelte";
  import SubtitleStack from "./SubtitleStack.svelte";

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
</script>

{#if mode === "box"}
  <div class="caption-box">
    <SubtitleStack {finals} {fontSize} boxed />
    {#if preliminary}
      <PreliminaryLine
        text={preliminary}
        {fontSize}
        opacity={preliminaryOpacity}
        boxed
      />
    {/if}
  </div>
{:else}
  <div class="overlay-backdrop">
    <SubtitleStack {finals} {fontSize} />
    {#if preliminary}
      <PreliminaryLine text={preliminary} {fontSize} opacity={preliminaryOpacity} />
    {/if}
  </div>
{/if}

<style>
  .overlay-backdrop,
  .caption-box {
    border-radius: 14px;
    background: rgb(6 8 12 / 0.66);
    color: #ffffff;
    font-family: "Space Grotesk Variable", sans-serif;
    text-shadow:
      0 2px 4px rgb(0 0 0 / 0.9),
      0 0 12px rgb(0 0 0 / 0.7);
  }

  /* Fit mode: the backdrop hugs the text and is pinned by the overlay root. */
  .overlay-backdrop {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    /* Root horizontal padding is 28 px on each side. */
    max-width: calc(100vw - 56px);
    padding: 10px 20px;
    text-align: center;
  }

  /* Box mode: the backdrop fills the whole overlay window and clips old lines. */
  .caption-box {
    width: 100%;
    height: 100%;
    box-sizing: border-box;
    padding: 10px 20px;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    justify-content: flex-end;
    gap: 4px;
    overflow: hidden;
  }
</style>
