<script lang="ts">
  import { onMount } from "svelte";
  import { Badge } from "$lib/components/ui/badge";
  import { Button } from "$lib/components/ui/button";
  import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "$lib/components/ui/card";
  import { Label } from "$lib/components/ui/label";
  import {
    Select,
    SelectContent,
    SelectItem,
    SelectTrigger,
    SelectValue,
  } from "$lib/components/ui/select";
  import { Slider } from "$lib/components/ui/slider";
  import { Switch } from "$lib/components/ui/switch";
  import {
    listMonitors,
    openOverlayBoxEditor,
    previewSubtitles,
    type MonitorInfo,
  } from "$lib/ipc";
  import {
    initSettingsStore,
    saveSettings,
    settingsStore,
    type OverlayPosition,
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

  /** Select value standing for "follow the system's primary monitor" (`None`). */
  const PRIMARY_MONITOR = "__primary__";

  const positions: Array<{ value: OverlayPosition; label: string }> = [
    { value: "bottom_center", label: "Bottom center" },
    { value: "top_center", label: "Top center" },
    { value: "bottom_left", label: "Bottom left" },
    { value: "bottom_right", label: "Bottom right" },
    { value: "top_left", label: "Top left" },
    { value: "top_right", label: "Top right" },
  ];

  let saving = $state(false);
  let saved = $state(false);
  let error = $state<string | null>(null);
  let starting = $state(false);
  let stopping = $state(false);
  let openingEditor = $state(false);
  let refreshingModels = $state(false);
  let actionError = $state<string | null>(null);
  let monitors = $state<MonitorInfo[]>([]);
  let monitorError = $state<string | null>(null);

  const models = $derived(modelsStatus.current);
  // An unnamed monitor cannot be selected by name; "Primary monitor" stays
  // available as the fallback.
  const namedMonitors = $derived(monitors.filter((monitor) => monitor.name.length > 0));
  const monitorValue = $derived(
    settingsStore.monitor !== null &&
      namedMonitors.some((monitor) => monitor.name === settingsStore.monitor)
      ? settingsStore.monitor
      : PRIMARY_MONITOR,
  );

  onMount(() => {
    initSettingsStore().catch((err: unknown) => {
      console.error("Failed to load settings:", err);
    });
    initStatusStore().catch((err: unknown) => {
      console.error("Failed to load capture status:", err);
    });
    void refreshMonitors();
  });

  function errorMessage(err: unknown): string {
    return err instanceof Error ? err.message : String(err);
  }

  async function refreshMonitors(): Promise<void> {
    monitorError = null;
    try {
      monitors = await listMonitors();
    } catch (err) {
      monitorError = errorMessage(err);
    }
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
      // Persist the controls before starting. `start_capture` emits
      // `settings-updated` with the persisted settings, which would otherwise
      // overwrite edits the user has not saved yet.
      await saveSettings(settingsStore);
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

  async function handleEditBox(): Promise<void> {
    openingEditor = true;
    actionError = null;
    try {
      // Persist the controls first: the editor works with the saved settings
      // (including the mode switch), and unsaved edits must not be lost.
      await saveSettings(settingsStore);
      await openOverlayBoxEditor();
    } catch (err) {
      actionError = errorMessage(err);
    } finally {
      openingEditor = false;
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

  function captureBadgeVariant(): "default" | "secondary" | "destructive" | "outline" {
    switch (captureStatus.state) {
      case "running":
        return "default";
      case "starting":
        return "secondary";
      case "error":
        return "destructive";
      default:
        return "outline";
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
          <span role="status" aria-live="polite">
            <Badge variant={captureBadgeVariant()}>{captureLabel()}</Badge>
          </span>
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
      <CardTitle>Translation</CardTitle>
      <CardDescription>
        Final lines are translated from English into Russian. Preliminary lines always stay in
        English.
      </CardDescription>
    </CardHeader>
    <CardContent>
      <div class="flex items-center justify-between gap-4">
        <div class="flex flex-col gap-1">
          <Label for="translate-toggle">Translate to Russian</Label>
          <p class="text-muted-foreground text-xs">
            When off, final lines stay in English. Changing this takes effect when you click Save
            or Start.
          </p>
        </div>
        <Switch
          id="translate-toggle"
          bind:checked={settingsStore.translate}
          aria-label="Translate to Russian"
        />
      </div>
    </CardContent>
  </Card>

  <Card>
    <CardHeader>
      <CardTitle>Subtitles</CardTitle>
      <CardDescription>
        Font size, transparency, how many final lines stay visible, how long they live, the caption
        style, and where the overlay sits.
      </CardDescription>
    </CardHeader>
    <CardContent>
      <div class="flex flex-col gap-4">
        <div class="flex flex-col gap-2">
          <div class="flex items-center justify-between gap-2">
            <Label>Font size</Label>
            <span class="text-muted-foreground text-xs tabular-nums">
              {settingsStore.font_size} px
            </span>
          </div>
          <Slider
            type="single"
            min={16}
            max={48}
            step={1}
            aria-label="Font size"
            bind:value={settingsStore.font_size}
          />
        </div>

        <div class="flex flex-col gap-2">
          <div class="flex items-center justify-between gap-2">
            <Label>Preliminary opacity</Label>
            <span class="text-muted-foreground text-xs tabular-nums">
              {Math.round(settingsStore.preliminary_opacity * 100)}%
            </span>
          </div>
          <Slider
            type="single"
            min={0.2}
            max={1}
            step={0.05}
            aria-label="Preliminary opacity"
            bind:value={settingsStore.preliminary_opacity}
          />
        </div>

        <div class="flex flex-col gap-2">
          <div class="flex items-center justify-between gap-2">
            <Label>Visible final lines</Label>
            <span class="text-muted-foreground text-xs tabular-nums">
              {settingsStore.max_lines}
            </span>
          </div>
          <Slider
            type="single"
            min={1}
            max={5}
            step={1}
            aria-label="Visible final lines"
            bind:value={settingsStore.max_lines}
          />
        </div>

        <div class="flex flex-col gap-2">
          <div class="flex items-center justify-between gap-2">
            <Label>Line lifetime</Label>
            <span class="text-muted-foreground text-xs tabular-nums">
              {settingsStore.line_ttl_secs} s
            </span>
          </div>
          <Slider
            type="single"
            min={5}
            max={30}
            step={1}
            aria-label="Line lifetime"
            bind:value={settingsStore.line_ttl_secs}
          />
        </div>

        <div class="flex items-center justify-between gap-4">
          <div class="flex flex-col gap-1">
            <Label for="fixed-caption-box">Fixed caption box</Label>
            <p class="text-muted-foreground text-xs">
              Keep a fixed translucent box and fit the text inside it. Position and size are set
              with Edit box.
            </p>
          </div>
          <Switch
            id="fixed-caption-box"
            checked={settingsStore.caption_style === "fixed_box"}
            onCheckedChange={(checked) => {
              settingsStore.caption_style = checked ? "fixed_box" : "fit_text";
            }}
            aria-label="Fixed caption box"
          />
        </div>

        <div class="grid grid-cols-1 gap-4 sm:grid-cols-2">
          {#if settingsStore.caption_style === "fit_text"}
            <div class="flex flex-col gap-2">
              <Label for="overlay-position">Position</Label>
              <Select
                type="single"
                value={settingsStore.position}
                onValueChange={(value) => {
                  settingsStore.position = value as OverlayPosition;
                }}
              >
                <SelectTrigger id="overlay-position" class="w-full">
                  <SelectValue placeholder="Choose a position" />
                </SelectTrigger>
                <SelectContent>
                  {#each positions as option (option.value)}
                    <SelectItem value={option.value} label={option.label}>
                      {option.label}
                    </SelectItem>
                  {/each}
                </SelectContent>
              </Select>
            </div>
          {:else}
            <div class="flex flex-col gap-2">
              <Label for="overlay-box-edit">Box</Label>
              <div class="flex min-h-8 flex-wrap items-center gap-2">
                <span class="text-muted-foreground text-xs tabular-nums">
                  {Math.round(settingsStore.box_width)} × {Math.round(settingsStore.box_height)} px
                </span>
                <Button
                  id="overlay-box-edit"
                  variant="outline"
                  size="sm"
                  onclick={handleEditBox}
                  disabled={saving || openingEditor}
                >
                  Edit box…
                </Button>
              </div>
            </div>
          {/if}

          <div class="flex flex-col gap-2">
            <Label for="overlay-monitor">Monitor</Label>
            <Select
              type="single"
              value={monitorValue}
              onValueChange={(value) => {
                settingsStore.monitor = value === PRIMARY_MONITOR ? null : value;
              }}
            >
              <SelectTrigger id="overlay-monitor" class="w-full">
                <SelectValue placeholder="Primary monitor" />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={PRIMARY_MONITOR} label="Primary monitor">
                  Primary monitor
                </SelectItem>
                {#each namedMonitors as monitor (monitor.name)}
                  <SelectItem value={monitor.name} label={monitor.name}>
                    {monitor.name}
                  </SelectItem>
                {/each}
              </SelectContent>
            </Select>
            {#if monitorError}
              <p class="text-sm text-destructive" role="alert">{monitorError}</p>
            {/if}
          </div>
        </div>
      </div>
    </CardContent>
  </Card>

  <Card>
    <CardHeader>
      <CardTitle>Performance</CardTitle>
      <CardDescription>
        Speech recognition threads and the low-CPU option. Lower settings leave more CPU for the
        game.
      </CardDescription>
    </CardHeader>
    <CardContent>
      <div class="flex flex-col gap-4">
        <div class="flex flex-col gap-2">
          <div class="flex items-center justify-between gap-2">
            <Label>Transcription threads</Label>
            <span class="text-muted-foreground text-xs tabular-nums">
              {settingsStore.threads}
            </span>
          </div>
          <Slider
            type="single"
            min={1}
            max={8}
            step={1}
            aria-label="Transcription threads"
            bind:value={settingsStore.threads}
          />
        </div>

        <div class="flex items-center justify-between gap-4">
          <div class="flex flex-col gap-1">
            <Label for="low-cpu-toggle">Low CPU mode</Label>
            <p class="text-muted-foreground text-xs">
              Prefer lower CPU usage over recognition quality. Useful while a game is running.
            </p>
          </div>
          <Switch
            id="low-cpu-toggle"
            bind:checked={settingsStore.low_cpu}
            aria-label="Low CPU mode"
          />
        </div>
      </div>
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
              <Badge variant={models.asr ? "secondary" : "destructive"}>
                {models.asr ? "Found" : "Missing"}
              </Badge>
            </li>
            <li class="flex items-center justify-between gap-2">
              <span>Voice activity (silero_vad.onnx)</span>
              <Badge variant={models.vad ? "secondary" : "destructive"}>
                {models.vad ? "Found" : "Missing"}
              </Badge>
            </li>
            <li class="flex items-center justify-between gap-2">
              <span>Translation (opus-mt-en-ru-ct2)</span>
              <Badge
                variant={models.ct2
                  ? "secondary"
                  : settingsStore.translate
                    ? "destructive"
                    : "outline"}
              >
                {models.ct2 ? "Found" : settingsStore.translate ? "Missing" : "Missing (optional)"}
              </Badge>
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
</main>
