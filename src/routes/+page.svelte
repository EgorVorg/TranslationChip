<script lang="ts">
  import "../app.css";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import Overlay from "$lib/components/overlay/Overlay.svelte";
  import { Button } from "$lib/components/ui/button";
  import { previewSubtitles } from "$lib/ipc";

  const label = getCurrentWindow().label;

  async function handlePreview(): Promise<void> {
    try {
      await previewSubtitles();
    } catch (error) {
      console.error("Failed to preview subtitles:", error);
    }
  }
</script>

{#if label === "overlay"}
  <Overlay />
{:else}
  <main class="flex min-h-screen flex-col items-center justify-center gap-3 p-6">
    <h1 class="text-2xl font-semibold">TranslationChip</h1>
    <p class="text-muted-foreground">Live subtitles for Discord audio.</p>
    <Button onclick={handlePreview}>Preview subtitles</Button>
  </main>
{/if}
