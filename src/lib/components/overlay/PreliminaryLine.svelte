<script lang="ts">
  let { text }: { text: string } = $props();
</script>

{#if text.trim().length > 0}
  <p class="preliminary-line">{text}</p>
{/if}

<style>
  .preliminary-line {
    margin: 0;
    max-width: 1100px;
    color: #ffffff;
    font-size: 24px;
    font-weight: 500;
    line-height: 1.25;
    overflow-wrap: anywhere;
    opacity: 0.55;
  }
</style>
