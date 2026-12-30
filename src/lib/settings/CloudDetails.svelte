<script lang="ts">
  import type { EngineInfo, Settings } from "$lib/api";

  let {
    engine,
    settings,
  }: {
    engine: EngineInfo;
    settings: Settings;
  } = $props();
</script>

<span class="note">{engine.summary}</span>
{#if engine.usesSpokenLanguages}
  <span class="note">
    {settings.spokenLanguages.length > 0
      ? "Chooses only between the languages you speak."
      : "Can be limited to the languages you speak, below."}
  </span>
{:else}
  <span class="note">Auto-detects your language (or uses a single language if only one is selected below).</span>
{/if}
