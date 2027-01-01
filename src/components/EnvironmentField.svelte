<script lang="ts">
  import { MAX_ENVIRONMENT_LENGTH, environmentFrom, environmentName } from "../lib/environment";
  import { tr } from "../lib/i18n.svelte";
  import { store } from "../lib/stores.svelte";

  let {
    value = $bindable(),
    groupId = null,
  }: {
    value: string | null | undefined;
    /** The group it is in, whose environment it has when it has none of its own. */
    groupId?: string | null;
  } = $props();

  let custom = $state(false);

  const named = $derived(environmentFrom(value));
  const listed = $derived(store.environments.find((e) => e.name.toLowerCase() === named?.toLowerCase())?.name);
  const inherited = $derived(store.environmentOfGroup(groupId));
  const isCustom = $derived(custom || (named !== null && !listed));

  function choose(choice: string): void {
    custom = choice === "custom";
    value = custom || !choice ? null : choice;
  }
</script>

<div class="env-field">
  <select
    class="cm-select lg"
    aria-label={tr("Environment")}
    value={isCustom ? "custom" : (listed ?? "")}
    onchange={(e) => choose(e.currentTarget.value)}
  >
    <option value="">
      {inherited ? tr("{value} (from the group above)", { value: environmentName(inherited) }) : tr("None")}
    </option>
    {#each store.environments as { name } (name)}
      <option value={name}>{environmentName(name)}</option>
    {/each}
    <option value="custom">{tr("Other…")}</option>
  </select>
  {#if isCustom}
    <input
      type="text"
      class="cm-input lg"
      aria-label={tr("Name of the environment")}
      placeholder={tr("Name of the environment")}
      maxlength={MAX_ENVIRONMENT_LENGTH}
      value={value ?? ""}
      oninput={(e) => {
        custom = true;
        value = e.currentTarget.value || null;
      }}
    />
  {/if}
</div>

<style>
  .env-field {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
</style>
