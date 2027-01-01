<script lang="ts">
  import "$lib/settings/theme.css";
  import { onMount } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import {
    api,
    errorText,
    thisDevice,
    type DownloadProgress,
    type EngineId,
    type EngineInfo,
    type EngineStatus,
    type GeneralStatus,
    type Language,
    type Microphones,
    type ProfileSettings,
    type RewriteCatalog,
    type RewriteTargetInfo,
    type Settings,
    type LocalModel,
  } from "$lib/api";
  import Icon from "$lib/Icon.svelte";
  import AppProfilesSection from "$lib/settings/AppProfilesSection.svelte";
  import CloudDetails from "$lib/settings/CloudDetails.svelte";
  import CredentialRow from "$lib/settings/CredentialRow.svelte";
  import EngineRow from "$lib/settings/EngineRow.svelte";
  import GeneralSection from "$lib/settings/GeneralSection.svelte";
  import LocalDetails from "$lib/settings/LocalDetails.svelte";
  import RewriteSection from "$lib/settings/RewriteSection.svelte";
  import SpokenLanguages from "$lib/settings/SpokenLanguages.svelte";

  const PROFILE_SAVE_DELAY = 350;

  let settings = $state<Settings | null>(null);
  let engines = $state<EngineInfo[]>([]);
  let statuses = $state<EngineStatus[]>([]);
  let models = $state<LocalModel[]>([]);
  let localLanguages = $state<Language[]>([]);
  let cloudLanguages = $state<Language[]>([]);
  let saved = $state<string[]>([]);
  let general = $state<GeneralStatus | null>(null);
  let microphones = $state<Microphones>({ devices: [], systemDefault: null });
  let catalog = $state<RewriteCatalog | null>(null);
  let profiles = $state<ProfileSettings | null>(null);
  let targets = $state<RewriteTargetInfo[]>([]);
  let progress = $state<Record<string, number>>({});
  let failures = $state<Record<string, string>>({});
  let expanded = $state<Record<string, boolean>>({});
  let loadError = $state<string | null>(null);

  let savedProfilesJson = "";
  let profileSaveTimer: ReturnType<typeof setTimeout> | undefined;

  let current = $derived(engines.find((engine) => engine.id === settings?.engine));
  let usesCloud = $derived(current ? !current.isLocal : false);
  let cloudEngines = $derived(engines.filter((engine) => !engine.isLocal));
  let cloudKeyField = $derived(cloudEngines[0]?.credentialFields[0] ?? null);
  let cloudKeyHelpUrl = $derived(cloudEngines[0]?.keyHelpUrl ?? null);
  let cloudPrivacyPolicyUrl = $derived(cloudEngines[0]?.privacyPolicyUrl ?? null);
  let hasCloudKey = $derived(cloudKeyField ? saved.includes(cloudKeyField.id) : false);
  let localEngine = $derived(engines.find((engine) => engine.isLocal));
  let currentNeedsSetup = $derived(
    statuses.find((status) => status.id === settings?.engine)?.setupHint !== null && statuses.length > 0,
  );
  let showsAppProfiles = $derived(general !== null && general.platform !== "linux");

  function isReady(id: EngineId) {
    return statuses.find((status) => status.id === id)?.setupHint === null;
  }

  function localStatus(): string {
    const downloading = Object.values(progress);
    if (downloading.length > 0) return `Downloading ${Math.round(Math.max(...downloading) * 100)}%`;
    const selected = models.find((model) => model.isSelected);
    return selected?.isInstalled ? selected.name : "No model yet";
  }

  async function reload() {
    [settings, statuses, models, saved, general, microphones, targets] = await Promise.all([
      api.settings(),
      api.engineStatus(),
      api.localModels(),
      api.savedCredentials(),
      api.generalStatus(),
      api.inputDevices(),
      api.rewriteTargets(),
    ]);
  }

  async function reloadProfiles() {
    replaceProfiles(await api.profileSettings());
  }

  function replaceProfiles(next: ProfileSettings) {
    savedProfilesJson = JSON.stringify(next);
    profiles = next;
    api.rewriteTargets().then((next) => (targets = next));
  }

  async function flushProfiles() {
    clearTimeout(profileSaveTimer);
    if (!profiles) return;
    const json = JSON.stringify($state.snapshot(profiles));
    if (json === savedProfilesJson) return;
    savedProfilesJson = json;
    await api.saveProfileSettings(JSON.parse(json));
    targets = await api.rewriteTargets();
  }

  $effect(() => {
    if (!profiles) return;
    const json = JSON.stringify($state.snapshot(profiles));
    if (json === savedProfilesJson) return;
    clearTimeout(profileSaveTimer);
    profileSaveTimer = setTimeout(flushProfiles, PROFILE_SAVE_DELAY);
  });

  async function chooseCloud(cloud: boolean) {
    settings = await api.useCloud(cloud);
    await reload();
    if (settings && settings.engine === "local" && !isReady(settings.engine)) {
      expanded[settings.engine] = true;
    }
  }

  async function select(id: EngineId) {
    settings = await api.setEngine(id);
    await reload();
    if (id === "local" && !isReady(id)) expanded[id] = true;
  }

  function showLoadError(error: unknown) {
    loadError = errorText(error);
  }

  onMount(() => {
    Promise.all([api.engines(), api.localLanguages(), api.spokenLanguageCatalog(), api.rewriteCatalog()])
      .then(([loadedEngines, loadedLocalLanguages, loadedCloudLanguages, loadedCatalog]) => {
        engines = loadedEngines;
        localLanguages = loadedLocalLanguages;
        cloudLanguages = loadedCloudLanguages;
        catalog = loadedCatalog;
      })
      .catch(showLoadError);
    reload()
      .then(() => {
        if (settings && settings.engine === "local" && !isReady(settings.engine)) {
          expanded[settings.engine] = true;
        }
      })
      .catch(showLoadError);
    reloadProfiles().catch(showLoadError);

    const unlistenDownload = listen<DownloadProgress>("model-download", ({ payload }) => {
      if (payload.done) {
        delete progress[payload.id];
        if (payload.error && payload.error !== "Download cancelled") failures[payload.id] = payload.error;
        reload();
      } else {
        progress[payload.id] = payload.fraction;
      }
    });
    const unlistenFocus = getCurrentWindow().onFocusChanged(({ payload: focused }) => {
      if (focused) {
        reload();
      } else {
        flushProfiles();
      }
    });
    return () => {
      flushProfiles();
      unlistenDownload.then((stop) => stop());
      unlistenFocus.then((stop) => stop());
    };
  });
</script>

{#if settings && general && catalog && profiles && localEngine}
  <main>
    <section class="section">
      <h2>Where your speech is transcribed</h2>
      <div class="group">
        <div class="block">
          <div class="segmented" role="radiogroup" aria-label="Transcribe">
            <button role="radio" aria-checked={!usesCloud} class:on={!usesCloud} onclick={() => chooseCloud(false)}>
              <Icon name="lock" /> On {thisDevice}
            </button>
            <button role="radio" aria-checked={usesCloud} class:on={usesCloud} onclick={() => chooseCloud(true)}>
              <Icon name="cloud" /> Cloud
            </button>
          </div>
          <p class="note privacy" class:local-text={!usesCloud} class:cloud-text={usesCloud}>
            <Icon name={usesCloud ? "cloud" : "lock"} />
            {usesCloud
              ? "Each recording is uploaded via OpenRouter to the provider you pick. One OpenRouter API key works for all cloud models."
              : `Private and offline. Your voice never leaves ${thisDevice}.`}
          </p>
          {#if currentNeedsSetup}
            <p class="setup">
              <span class="warning-text"><Icon name="warning" size={12} /></span>
              {usesCloud
                ? "Add your OpenRouter API key below to start dictating."
                : "Download a Cohere Transcribe 2 model to start dictating."}
            </p>
          {/if}
        </div>
        {#if usesCloud && cloudKeyField}
          <div class="block cloud-key">
            <CredentialRow field={cloudKeyField} isSaved={hasCloudKey} onchange={reload} />
            <div class="field-row note">
              {#if cloudKeyHelpUrl}
                <button class="link" onclick={() => api.openUrl(cloudKeyHelpUrl)}>Get an OpenRouter key</button>
              {/if}
              {#if cloudPrivacyPolicyUrl}
                <button class="link" onclick={() => api.openUrl(cloudPrivacyPolicyUrl)}>
                  OpenRouter privacy policy
                </button>
              {/if}
            </div>
          </div>
        {/if}
      </div>
    </section>

    <section class="section">
      <div class="group">
        {#if usesCloud}
          {#each cloudEngines as engine (engine.id)}
            <EngineRow
              {engine}
              selected={settings.engine === engine.id}
              ready={isReady(engine.id)}
              tag={engine.usesSpokenLanguages && settings.spokenLanguages.length > 0 ? "Your languages" : null}
              bind:open={expanded[engine.id]}
              onselect={() => select(engine.id)}
            >
              <CloudDetails {engine} {settings} />
            </EngineRow>
          {/each}
        {:else}
          <EngineRow
            engine={localEngine}
            selected
            showsSelector={false}
            ready={isReady(localEngine.id) && Object.keys(progress).length === 0}
            statusText={localStatus()}
            bind:open={expanded[localEngine.id]}
          >
            <LocalDetails
              {models}
              bind:progress
              bind:failures
              isEngineSelected={settings.engine === localEngine.id}
              language={settings.localLanguage}
              languages={localLanguages}
              onchange={reload}
            />
          </EngineRow>
        {/if}
      </div>
    </section>

    {#if usesCloud}
      <SpokenLanguages {settings} languages={cloudLanguages} engines={cloudEngines} onchange={reload} />
    {/if}

    <RewriteSection
      bind:profiles
      {targets}
      {catalog}
      flush={flushProfiles}
      onreplace={replaceProfiles}
      onkeychange={reload}
    />

    {#if showsAppProfiles}
      <AppProfilesSection
        bind:profiles
        {targets}
        {catalog}
        {engines}
        defaultEngine={settings.engine}
        flush={flushProfiles}
        onreplace={replaceProfiles}
      />
    {/if}

    <GeneralSection {settings} status={general} {microphones} onchange={reload} />
  </main>
{:else if loadError}
  <main>
    <p class="load-error">Settings could not load: {loadError}</p>
  </main>
{/if}

<style>
  .segmented {
    display: flex;
    padding: 2px;
    border-radius: 7px;
    background: var(--segment-bg);
  }
  .segmented button {
    flex: 1;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    border: none;
    border-radius: 5px;
    background: transparent;
    padding: 4px 10px;
  }
  .segmented button.on {
    background: var(--segment-on);
    box-shadow: 0 1px 2px rgba(0, 0, 0, 0.15);
    font-weight: 500;
  }
  .privacy,
  .setup {
    margin: 10px 0 0;
    display: flex;
    gap: 6px;
    align-items: baseline;
  }
  .setup {
    font-weight: 500;
  }
  .cloud-key {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .cloud-key :global(.field-label) {
    width: auto;
    white-space: nowrap;
  }
  .load-error {
    color: var(--danger);
    user-select: text;
  }
</style>
