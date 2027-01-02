<script lang="ts">
  let {
    text,
    fontSize = 28,
    opacity = 0.55,
    boxed = false,
  }: { text: string; fontSize?: number; opacity?: number; boxed?: boolean } = $props();
</script>

{#if text.trim().length > 0}
  <p
    class={["preliminary-line", boxed && "preliminary-line-boxed"]}
    style:font-size={`${fontSize}px`}
    style:opacity={opacity}
  >
    {text}
  </p>
{/if}

<style>
  .preliminary-line {
    margin: 0;
    /* Root (56 px) + backdrop (40 px) horizontal padding. */
    max-width: min(1100px, calc(100vw - 96px));
    color: #ffffff;
    font-weight: 500;
    line-height: 1.25;
    overflow-wrap: anywhere;
  }

  .preliminary-line-boxed {
    max-width: 100%;
    text-align: left;
  }
</style>
