<script lang="ts">
  import { untrack } from "svelte";
  import { seenOn } from "../lib/contrast";
  import {
    ENVIRONMENT_SWATCHES,
    MAX_ENVIRONMENT_LENGTH,
    environmentColor,
    environmentFrom,
    environmentName,
    environmentTag,
    freeEnvironmentColor,
    suggestedShortName,
  } from "../lib/environment";
  import { tr } from "../lib/i18n.svelte";
  import { focusFirstField, modalFocus } from "../lib/modalFocus";
  import { store } from "../lib/stores.svelte";
  import AccentColorPicker from "./settings/AccentColorPicker.svelte";

  const prompt = $derived(store.environmentPrompt);

  let name = $state("");
  let short = $state("");
  /** `null` for the one that comes from the name. */
  let color = $state<string | null>(null);
  let isProtected = $state(false);
  let nameField = $state<HTMLInputElement | null>(null);

  $effect(() => {
    if (!prompt) return;
    name = prompt.old ? environmentName(prompt.old.name) : "";
    short = prompt.old?.short ?? "";
    // The list may change while the dialog is open, and the choice stays.
    color = prompt.old ? (prompt.old.color ?? null) : untrack(() => freeEnvironmentColor(store.environments));
    isProtected = false;
    focusFirstField(() => nameField);
  });

  const stored = $derived(environmentFrom(name));
  const shownColor = $derived(color ?? environmentColor(prompt?.old?.name ?? stored ?? ""));
  const isSwatch = $derived(ENVIRONMENT_SWATCHES.some(({ hex }) => hex === shownColor));
  /** What it gets when the field stays empty. */
  const defaultShort = $derived(!stored ? "" : prompt?.old ? environmentTag(stored) : suggestedShortName(stored));
  const problem = $derived.by(() => {
    if (!stored) return "";
    if (stored.toLowerCase() === "inherit") return tr("This name cannot be used");
    const same = store.environments.find((e) => e.name.toLowerCase() === stored.toLowerCase());
    return same && same.name !== prompt?.old?.name ? tr("There is already an environment with this name") : null;
  });

  function submit(e: Event): void {
    e.preventDefault();
    if (!stored || problem !== null) return;
    const given = short.trim() || (prompt?.old ? null : defaultShort);
    store.answerEnvironment({
      name: stored,
      short: given === environmentTag(stored) ? null : given,
      color,
      protected: prompt?.old ? prompt.old.protected : isProtected,
    });
  }
</script>

<svelte:window
  onkeydown={(e) => {
    if (!prompt || e.key !== "Escape" || e.defaultPrevented || e.isComposing) return;
    e.preventDefault();
    store.answerEnvironment(null);
  }}
/>

{#if prompt}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="backdrop"
    {@attach modalFocus}
    onclick={(e) => {
      if (e.target === e.currentTarget) store.answerEnvironment(null);
    }}
  >
    <div role="dialog" aria-modal="true" aria-labelledby="env-dialog-title" tabindex="-1">
      <form class="dialog" onsubmit={submit}>
        <h3 id="env-dialog-title">{prompt.old ? tr("Edit Environment") : tr("Add Environment")}</h3>
        <label>
          <span>{tr("Name")}</span>
          <input type="text" maxlength={MAX_ENVIRONMENT_LENGTH} bind:this={nameField} bind:value={name} />
        </label>
        {#if problem}
          <p class="problem" role="alert">{problem}</p>
        {:else if prompt.old}
          <p>{tr("The connections and groups that have it get the new name.")}</p>
        {/if}
        <label>
          <span>{tr("Short name (optional)")}</span>
          <input type="text" maxlength="8" placeholder={defaultShort} bind:value={short} />
        </label>
        <div class="color">
          <span id="env-dialog-color">{tr("Color")}</span>
          <div class="swatches" role="radiogroup" aria-labelledby="env-dialog-color">
            {#each ENVIRONMENT_SWATCHES as swatch (swatch.hex)}
              <input
                type="radio"
                name="environment-color"
                aria-label={swatch.name}
                title={swatch.name}
                style:background-color={swatch.hex}
                style:--dot={seenOn(swatch.hex, "#ffffff", "#111113")}
                checked={shownColor === swatch.hex}
                onchange={() => (color = swatch.hex)}
              />
            {/each}
          </div>
          <AccentColorPicker
            value={shownColor}
            label={tr("Custom color picker")}
            wheel={{ picked: !isSwatch }}
            onchange={(chosen) => (color = chosen)}
            onreset={prompt.old && color ? () => (color = null) : undefined}
          />
        </div>
        {#if !prompt.old}
          <label class="check">
            <input type="checkbox" bind:checked={isProtected} />
            <span>{tr("Mark as protected")}</span>
          </label>
        {/if}
        <footer>
          <button type="button" onclick={() => store.answerEnvironment(null)}>{tr("Cancel")}</button>
          <button type="submit" class="primary" disabled={problem !== null}>{prompt.old ? tr("Save") : tr("Add")}</button>
        </footer>
      </form>
    </div>
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 205;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 20px;
    background: rgba(0, 0, 0, 0.58);
  }

  .dialog {
    width: 380px;
    max-width: 100%;
    padding: 18px;
    border-radius: 12px;
    display: flex;
    flex-direction: column;
    gap: 15px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    box-shadow: 0 24px 60px rgba(0, 0, 0, 0.65);
  }

  .dialog h3 {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .dialog label {
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 12px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .color {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .color > span {
    margin-right: 24px;
  }

  .swatches {
    display: flex;
    gap: 8px;
  }

  .swatches input {
    appearance: none;
    display: grid;
    place-items: center;
    width: 20px;
    height: 20px;
    margin: 0;
    border-radius: 5px;
  }

  .swatches input:checked {
    box-shadow: 0 0 0 2px var(--bg-surface), 0 0 0 4px var(--text-secondary);
  }

  .swatches input:checked::after {
    content: "";
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--dot);
  }

  .dialog label.check {
    flex-direction: row;
    align-items: center;
    gap: 8px;
    color: var(--text-primary);
  }

  .check input {
    appearance: none;
    display: grid;
    place-items: center;
    width: 18px;
    height: 18px;
    margin: 0;
    border-radius: 5px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
  }

  .check input:checked::after {
    content: "";
    width: 4px;
    height: 8px;
    margin-top: -2px;
    border: solid var(--text-primary);
    border-width: 0 1.7px 1.7px 0;
    transform: rotate(45deg);
  }

  .swatches input:focus-visible,
  .check input:focus-visible {
    outline: 2px solid var(--accent-blue);
    outline-offset: 2px;
  }

  .dialog label input[type="text"] {
    height: 33px;
    padding: 0 10px;
    border-radius: 7px;
    background: var(--bg-app);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 12.5px;
    outline: none;
  }

  .dialog label input[type="text"]:focus {
    border-color: var(--accent-blue);
    box-shadow: 0 0 0 3px color-mix(in srgb, var(--accent-blue) 30%, transparent);
  }

  .dialog p {
    margin: -4px 0 0;
    font-size: 11.5px;
    line-height: 1.45;
    color: var(--text-muted);
  }

  .dialog p.problem {
    color: var(--status-red);
  }

  .dialog footer {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    padding-top: 4px;
  }

  footer button {
    height: 30px;
    padding: 0 12px;
    border-radius: 6px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 500;
  }

  footer button:hover:not(:disabled) {
    background: var(--bg-active-row);
  }

  footer button.primary {
    background: var(--accent-blue);
    border-color: var(--accent-blue);
    color: #ffffff;
  }

  footer button.primary:hover:not(:disabled) {
    background: var(--accent-blue-hover);
  }

  footer button:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }
</style>
