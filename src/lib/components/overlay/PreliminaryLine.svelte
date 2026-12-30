<script lang="ts">
  let {
    text,
    fontSize = 28,
    opacity = 0.55,
  }: { text: string; fontSize?: number; opacity?: number } = $props();
</script>

{#if text.trim().length > 0}
  <p class="preliminary-line" style:font-size={`${fontSize}px`} style:opacity={opacity}>
    {text}
  </p>
{/if}

<style>
  .preliminary-line {
    margin: 0;
    max-width: 1100px;
    color: #ffffff;
    font-weight: 500;
    line-height: 1.25;
    overflow-wrap: anywhere;
  }
</style>
