<script lang="ts">
  import { seenOn } from "../lib/contrast";
  import { environmentColor, environmentLetter, environmentName, environmentTag, isProtected } from "../lib/environment";
  import { tr } from "../lib/i18n.svelte";
  import { store } from "../lib/stores.svelte";

  let { environment }: { environment: string } = $props();

  const form = $derived(store.settings.ui_environment_labels);
  const name = $derived(environmentName(environment));
  const title = $derived(tr("Environment: {name}", { name }));
  const color = $derived(environmentColor(environment, store.settings.ui_environments));
  const solid = $derived(isProtected(environment, store.settings.ui_environments));
</script>

{#if form === "bar"}
  <span class="env-bar" style:background={color} role="img" aria-label={title} {title}></span>
{:else if form !== "hidden"}
  <span
    class={["env-badge", solid && "solid", form === "letter" && "letter"]}
    style:--env={color}
    style:color={solid ? seenOn(color, "#ffffff", "#111113") : null}
    aria-label={form === "letter" ? title : null}
    role={form === "letter" ? "img" : null}
    {title}
  >
    {form === "full" ? name : form === "letter" ? environmentLetter(name) : environmentTag(environment, store.settings.ui_environments)}
  </span>
{/if}

<style>
  .env-badge {
    flex-shrink: 0;
    max-width: 90px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    padding: 1px 5px;
    border-radius: 5px;
    font-size: 9.5px;
    font-weight: 700;
    line-height: 1.3;
    letter-spacing: 0.03em;
    background: color-mix(in srgb, var(--env) 18%, transparent);
    color: color-mix(in srgb, var(--env) 60%, var(--text-primary));
  }

  .env-badge.solid {
    background: var(--env);
  }

  .env-badge.letter {
    min-width: 15px;
    padding: 1px 3px;
    text-align: center;
    letter-spacing: 0;
  }

  /* Upright, so that it is not taken for the dot that says whether a session is open or failed. */
  .env-bar {
    flex-shrink: 0;
    width: 4px;
    height: 13px;
    border-radius: 1.5px;
  }
</style>
