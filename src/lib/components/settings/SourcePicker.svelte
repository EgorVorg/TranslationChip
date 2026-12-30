<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";
  import { Button } from "$lib/components/ui/button";
  import { settingsStore, type AudioSource } from "$lib/settings-store.svelte";
  import { cn } from "$lib/utils";

  let sources = $state<AudioSource[]>([]);
  let loading = $state(false);
  let error = $state<string | null>(null);

  async function refresh(): Promise<void> {
    loading = true;
    error = null;
    try {
      sources = await invoke<AudioSource[]>("list_sources");
    } catch (err) {
      error = String(err);
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    void refresh();
  });

  function isSelected(source: AudioSource): boolean {
    const current = settingsStore.source;
    return current?.endpoint_id === source.endpoint_id && current?.pid === source.pid;
  }

  function select(source: AudioSource): void {
    settingsStore.source = { ...source };
  }
</script>

<div class="flex flex-col gap-3">
  <div class="flex flex-wrap items-center justify-between gap-2">
    <p class="text-muted-foreground">
      Applications with an audio session on any playback device. Your choice is saved with Save.
    </p>
    <Button variant="outline" size="sm" onclick={() => refresh()} disabled={loading}>
      {loading ? "Refreshing…" : "Refresh"}
    </Button>
  </div>

  {#if error}
    <p class="text-sm text-destructive" role="alert">{error}</p>
  {/if}

  {#if loading && sources.length === 0}
    <p class="text-sm text-muted-foreground" role="status">Searching for audio applications…</p>
  {:else if sources.length === 0}
    {#if !error}
      <p class="text-sm text-muted-foreground">
        No applications are playing audio. Start a call or play a video, then refresh.
      </p>
    {/if}
  {:else}
    <div
      class="flex max-h-72 flex-col gap-1 overflow-y-auto"
      role="radiogroup"
      aria-label="Audio source"
    >
      {#each sources as source (source.endpoint_id + ":" + source.pid)}
        <label
          class={cn(
            "has-[:focus-visible]:ring-ring flex cursor-pointer flex-col gap-0.5 border px-3 py-2 transition-colors has-[:focus-visible]:ring-1",
            isSelected(source) ? "border-primary bg-primary/10" : "border-border hover:bg-muted",
          )}
        >
          <input
            type="radio"
            name="audio-source"
            class="sr-only"
            checked={isSelected(source)}
            onchange={() => select(source)}
          />
          <span class="text-xs font-medium">{source.process_name}</span>
          <span class="text-muted-foreground text-xs">{source.endpoint_name}</span>
        </label>
      {/each}
    </div>
  {/if}
</div>
