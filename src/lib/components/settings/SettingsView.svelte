<script lang="ts">
  import { onMount } from "svelte";
  import { Button } from "$lib/components/ui/button";
  import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "$lib/components/ui/card";
  import { previewSubtitles } from "$lib/ipc";
  import {
    initSettingsStore,
    saveSettings,
    settingsStore,
  } from "$lib/settings-store.svelte";
  import SourcePicker from "$lib/components/settings/SourcePicker.svelte";

  let saving = $state(false);
  let saved = $state(false);
  let error = $state<string | null>(null);

  onMount(() => {
    initSettingsStore().catch((err: unknown) => {
      console.error("Failed to load settings:", err);
    });
  });

  async function handleSave(): Promise<void> {
    saving = true;
    saved = false;
    error = null;
    try {
      await saveSettings(settingsStore);
      saved = true;
    } catch (err) {
      error = String(err);
    } finally {
      saving = false;
    }
  }

  async function handlePreview(): Promise<void> {
    try {
      await previewSubtitles();
    } catch (err) {
      console.error("Failed to preview subtitles:", err);
    }
  }

  const sections: Array<{ title: string; description: string }> = [
    { title: "Translation", description: "Placeholder — language and model options arrive in a later task." },
    { title: "Subtitles", description: "Placeholder — font size, position and line count controls arrive in a later task." },
    { title: "Performance", description: "Placeholder — threads and low-CPU controls arrive in a later task." },
    { title: "Models", description: "Placeholder — model download and management controls arrive in a later task." },
  ];
</script>

<main class="mx-auto flex min-h-screen w-full max-w-3xl flex-col gap-4 p-6">
  <header class="flex items-center justify-between gap-4">
    <div>
      <h1 class="text-2xl font-semibold">TranslationChip</h1>
      <p class="text-muted-foreground">Live subtitles for Discord audio.</p>
    </div>
    <div class="flex items-center gap-2">
      <Button variant="outline" onclick={handlePreview}>Preview subtitles</Button>
      <Button onclick={handleSave} disabled={saving}>{saving ? "Saving…" : "Save"}</Button>
    </div>
  </header>

  {#if saved}
    <p class="text-sm text-emerald-500">Settings saved.</p>
  {/if}
  {#if error}
    <p class="text-sm text-destructive">{error}</p>
  {/if}

  <Card>
    <CardHeader>
      <CardTitle>Audio source</CardTitle>
      <CardDescription>
        Choose the application and playback device to caption. The list includes every active
        playback device, not just the default one.
      </CardDescription>
    </CardHeader>
    <CardContent>
      <SourcePicker />
    </CardContent>
  </Card>

  {#each sections as section (section.title)}
    <Card>
      <CardHeader>
        <CardTitle>{section.title}</CardTitle>
        <CardDescription>{section.description}</CardDescription>
      </CardHeader>
    </Card>
  {/each}
</main>
