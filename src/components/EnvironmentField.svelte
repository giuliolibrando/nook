<script lang="ts">
  import { ENVIRONMENTS, MAX_ENVIRONMENT_LENGTH, environmentFrom, environmentName } from "../lib/environment";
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

  const known = $derived(environmentFrom(value));
  const inherited = $derived(store.environmentOfGroup(groupId));
  const isCustom = $derived(custom || (known !== null && !(ENVIRONMENTS as readonly string[]).includes(known)));

  function choose(choice: string): void {
    custom = choice === "custom";
    value = custom || !choice ? null : choice;
  }
</script>

<div class="env-field">
  <select
    class="cm-select lg"
    aria-label={tr("Environment")}
    value={isCustom ? "custom" : (known ?? "")}
    onchange={(e) => choose(e.currentTarget.value)}
  >
    <option value="">
      {inherited ? tr("{value} (from the group above)", { value: environmentName(inherited) }) : tr("None")}
    </option>
    {#each ENVIRONMENTS as environment (environment)}
      <option value={environment}>{environmentName(environment)}</option>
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
