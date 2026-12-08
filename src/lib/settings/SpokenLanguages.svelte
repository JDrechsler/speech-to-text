<script lang="ts">
  import { api, type EngineInfo, type Language, type Settings } from "$lib/api";

  let {
    settings,
    languages,
    engines,
    onchange,
  }: {
    settings: Settings;
    languages: Language[];
    engines: EngineInfo[];
    onchange: () => void;
  } = $props();

  let choices = $derived(languages.filter((language) => language.code !== "auto"));
  let users = $derived(engines.filter((engine) => engine.usesSpokenLanguages).map((engine) => engine.displayName));
  let others = $derived(engines.filter((engine) => !engine.usesSpokenLanguages).map((engine) => engine.displayName));

  function names(list: string[]): string {
    return list.length < 2 ? list.join("") : `${list.slice(0, -1).join(", ")} and ${list[list.length - 1]}`;
  }

  async function toggle(code: string) {
    const picked = settings.spokenLanguages.includes(code)
      ? settings.spokenLanguages.filter((language) => language !== code)
      : [...settings.spokenLanguages, code];
    await api.setSpokenLanguages(picked);
    onchange();
  }
</script>

<section class="section">
  <h2>Languages you speak</h2>
  <div class="group">
    <div class="block">
      <div class="chips">
        {#each choices as language (language.code)}
          {@const on = settings.spokenLanguages.includes(language.code)}
          <button class="chip" class:on aria-pressed={on} onclick={() => toggle(language.code)}>
            {language.name}
          </button>
        {/each}
      </div>
      <p class="note explain">
        {#if settings.spokenLanguages.length === 0}
          Pick the languages you dictate in, so {names(users)} only choose between them.
          Nothing picked means every engine guesses from all languages.
        {:else}
          {names(users)} only choose between these.
          {#if others.length > 0}
            {names(others)} {others.length === 1 ? "picks" : "pick"} the language {others.length === 1 ? "its" : "their"} own way.
          {/if}
        {/if}
      </p>
    </div>
  </div>
</section>

<style>
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .chip {
    padding: 3px 10px;
    border-radius: 999px;
    border: 1px solid var(--control-border);
    background: var(--control);
    color: var(--text);
  }
  .chip:hover {
    background: var(--control-hover);
  }
  .chip.on {
    border-color: var(--accent);
    background: var(--accent-soft);
    color: var(--accent);
    font-weight: 500;
  }
  .explain {
    margin: 10px 0 0;
  }
</style>
