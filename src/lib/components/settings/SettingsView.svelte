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
  import {
    captureStatus,
    initStatusStore,
    modelsStatus,
    openModelsFolder,
    refreshStatus,
    startCapture,
    stopCapture,
  } from "$lib/status-store.svelte";
  import SourcePicker from "$lib/components/settings/SourcePicker.svelte";

  let saving = $state(false);
  let saved = $state(false);
  let error = $state<string | null>(null);
  let starting = $state(false);
  let stopping = $state(false);
  let refreshingModels = $state(false);
  let actionError = $state<string | null>(null);

  const models = $derived(modelsStatus.current);

  onMount(() => {
    initSettingsStore().catch((err: unknown) => {
      console.error("Failed to load settings:", err);
    });
    initStatusStore().catch((err: unknown) => {
      console.error("Failed to load capture status:", err);
    });
  });

  function errorMessage(err: unknown): string {
    return err instanceof Error ? err.message : String(err);
  }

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

  async function handleStart(): Promise<void> {
    starting = true;
    actionError = null;
    try {
      await startCapture();
    } catch (err) {
      actionError = errorMessage(err);
    } finally {
      starting = false;
    }
  }

  async function handleStop(): Promise<void> {
    stopping = true;
    actionError = null;
    try {
      await stopCapture();
    } catch (err) {
      actionError = errorMessage(err);
    } finally {
      stopping = false;
    }
  }

  async function handleOpenModelsFolder(): Promise<void> {
    actionError = null;
    try {
      await openModelsFolder();
    } catch (err) {
      actionError = errorMessage(err);
    }
  }

  async function handleRefreshStatus(): Promise<void> {
    refreshingModels = true;
    actionError = null;
    try {
      await refreshStatus();
    } catch (err) {
      actionError = errorMessage(err);
    } finally {
      refreshingModels = false;
    }
  }

  function captureLabel(): string {
    switch (captureStatus.state) {
      case "starting":
        return "Starting…";
      case "running":
        return captureStatus.source
          ? `Running: ${captureStatus.source.process_name}`
          : "Running";
      case "error":
        return `Error: ${captureStatus.message ?? "Unknown error"}`;
      default:
        return "Stopped";
    }
  }

  function startDisabled(): boolean {
    return (
      starting ||
      !settingsStore.source ||
      captureStatus.state === "starting" ||
      captureStatus.state === "running"
    );
  }

  function stopDisabled(): boolean {
    return stopping || starting || captureStatus.state === "stopped";
  }

  function modelsIncomplete(): boolean {
    if (!models) {
      return false;
    }
    return !models.asr || !models.vad || (settingsStore.translate && !models.ct2);
  }

  const sections: Array<{ title: string; description: string }> = [
    { title: "Translation", description: "Placeholder — language and model options arrive in a later task." },
    { title: "Subtitles", description: "Placeholder — font size, position and line count controls arrive in a later task." },
    { title: "Performance", description: "Placeholder — threads and low-CPU controls arrive in a later task." },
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
      <CardTitle>Capture</CardTitle>
      <CardDescription>
        Start captioning the selected application. The overlay appears when capture starts and
        can be toggled from the tray or with Ctrl+Shift+O.
      </CardDescription>
    </CardHeader>
    <CardContent>
      <div class="flex flex-col gap-3">
        <div class="flex flex-wrap items-center gap-3">
          <Button onclick={handleStart} disabled={startDisabled()}>
            {starting ? "Starting…" : "Start"}
          </Button>
          <Button variant="outline" onclick={handleStop} disabled={stopDisabled()}>
            {stopping ? "Stopping…" : "Stop"}
          </Button>
          <p class="text-sm" role="status" aria-live="polite">{captureLabel()}</p>
        </div>
        {#if !settingsStore.source}
          <p class="text-muted-foreground text-sm">
            Select an audio source below to enable Start.
          </p>
        {/if}
        {#if actionError}
          <p class="text-sm text-destructive" role="alert">{actionError}</p>
        {/if}
      </div>
    </CardContent>
  </Card>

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

  <Card>
    <CardHeader>
      <CardTitle>Models</CardTitle>
      <CardDescription>
        Speech recognition needs the TinyASR and VAD models; translation into Russian needs the
        OPUS-MT model.
      </CardDescription>
    </CardHeader>
    <CardContent>
      <div class="flex flex-col gap-3">
        {#if models}
          <p class="text-muted-foreground text-xs break-all">
            Folder: <span class="font-mono">{models.dir}</span>
          </p>
          <ul class="flex flex-col gap-1 text-sm">
            <li class="flex items-center justify-between gap-2">
              <span>Speech recognition (en-ru-uk.tzf)</span>
              <span class={models.asr ? "text-emerald-500" : "text-destructive"}>
                {models.asr ? "Found" : "Missing"}
              </span>
            </li>
            <li class="flex items-center justify-between gap-2">
              <span>Voice activity (silero_vad.onnx)</span>
              <span class={models.vad ? "text-emerald-500" : "text-destructive"}>
                {models.vad ? "Found" : "Missing"}
              </span>
            </li>
            <li class="flex items-center justify-between gap-2">
              <span>Translation (opus-mt-en-ru-ct2)</span>
              <span class={models.ct2 ? "text-emerald-500" : "text-destructive"}>
                {models.ct2 ? "Found" : settingsStore.translate ? "Missing" : "Missing (optional)"}
              </span>
            </li>
          </ul>
          {#if modelsIncomplete()}
            <p class="text-sm">
              Missing required models. Run
              <code class="bg-muted rounded px-1 py-0.5 font-mono text-xs">scripts/prepare-models.ps1</code>
              to download them.
            </p>
          {/if}
        {:else}
          <p class="text-muted-foreground text-sm">Checking models…</p>
        {/if}
        <div class="flex flex-wrap items-center gap-2">
          <Button variant="outline" size="sm" onclick={handleOpenModelsFolder}>
            Open models folder
          </Button>
          <Button
            variant="outline"
            size="sm"
            onclick={handleRefreshStatus}
            disabled={refreshingModels}
          >
            {refreshingModels ? "Refreshing…" : "Refresh"}
          </Button>
        </div>
      </div>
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
