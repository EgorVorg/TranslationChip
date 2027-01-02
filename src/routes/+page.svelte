<script lang="ts">
  import "../app.css";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import Overlay from "$lib/components/overlay/Overlay.svelte";
  import OverlayEditor from "$lib/components/overlay/OverlayEditor.svelte";
  import SettingsView from "$lib/components/settings/SettingsView.svelte";

  const label = getCurrentWindow().label;
</script>

{#if label === "overlay-edit"}
  <OverlayEditor />
{:else if label === "overlay"}
  <Overlay />
{:else}
  <SettingsView />
{/if}
