<script lang="ts">
  import { api, type EngineInfo, type Settings } from "$lib/api";
  import CredentialRow from "./CredentialRow.svelte";

  let {
    engine,
    settings,
    saved,
    onchange,
  }: {
    engine: EngineInfo;
    settings: Settings;
    saved: string[];
    onchange: () => void;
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
{#each engine.credentialFields as field (field.id)}
  <CredentialRow
    {field}
    isSaved={saved.includes(field.id)}
    publicValue={null}
    {onchange}
  />
{/each}
<div class="field-row note">
  {#if engine.keyHelpUrl}
    <button class="link" onclick={() => api.openUrl(engine.keyHelpUrl ?? "")}>Get an OpenRouter key</button>
  {/if}
  {#if engine.privacyPolicyUrl}
    <button class="link" onclick={() => api.openUrl(engine.privacyPolicyUrl ?? "")}>
      OpenRouter privacy policy
    </button>
  {/if}
</div>
