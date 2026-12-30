<script lang="ts">
  import "../app.css";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import Overlay from "$lib/components/overlay/Overlay.svelte";
  import SettingsView from "$lib/components/settings/SettingsView.svelte";

  const label = getCurrentWindow().label;
</script>

{#if label === "overlay"}
  <Overlay />
{:else}
  <SettingsView />
{/if}
