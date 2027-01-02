<script lang="ts">
  import type { FinalLine } from "$lib/ipc";

  let {
    finals,
    fontSize = 28,
    boxed = false,
  }: { finals: FinalLine[]; fontSize?: number; boxed?: boolean } = $props();

  function displayText(line: FinalLine): string {
    switch (line.status) {
      case "translated":
        return line.russian ?? line.english;
      case "pending":
        return `${line.english}…`;
      case "english_only":
      case "failed":
        return line.english;
    }
  }

  // Older lines are dimmer; the newest line is fully opaque.
  function lineOpacity(index: number, count: number): number {
    if (count <= 1) return 1;
    return 0.6 + 0.4 * ((index + 1) / count);
  }
</script>

{#if finals.length > 0}
  <div class={["subtitle-stack", boxed && "subtitle-stack-boxed"]}>
    {#each finals as line, index (line.id)}
      <p
        class={["subtitle-line", boxed && "subtitle-line-boxed"]}
        style:opacity={lineOpacity(index, finals.length)}
        style:font-size={`${fontSize}px`}
      >
        {displayText(line)}
      </p>
    {/each}
  </div>
{/if}

<style>
  .subtitle-stack {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 2px;
  }

  .subtitle-stack-boxed {
    align-items: flex-start;
    max-width: 100%;
  }

  .subtitle-line {
    margin: 0;
    /* Root (56 px) + backdrop (40 px) horizontal padding. */
    max-width: min(1100px, calc(100vw - 96px));
    color: #ffffff;
    font-weight: 600;
    line-height: 1.25;
    overflow-wrap: anywhere;
  }

  .subtitle-line-boxed {
    max-width: 100%;
    text-align: left;
  }
</style>
