<script lang="ts">
  import { environmentFrom, environmentName } from "../lib/environment";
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

  const named = $derived(environmentFrom(value));
  const listed = $derived(store.environments.find((e) => e.name.toLowerCase() === named?.toLowerCase())?.name);
  const inherited = $derived(store.environmentOfGroup(groupId));
  const current = $derived(listed ?? named ?? "");

  async function choose(select: HTMLSelectElement): Promise<void> {
    if (select.selectedOptions[0]?.dataset.add === undefined) {
      value = select.value || null;
      return;
    }
    // What it was, until there is a new one.
    select.value = current;
    const added = await store.addEnvironment();
    if (added) value = added;
  }
</script>

<select
  class="cm-select lg"
  aria-label={tr("Environment")}
  value={current}
  onchange={(e) => void choose(e.currentTarget)}
>
  <option value="">
    {inherited ? tr("{value} (from the group above)", { value: environmentName(inherited) }) : tr("None")}
  </option>
  {#each store.environments as { name } (name)}
    <option value={name}>{environmentName(name)}</option>
  {/each}
  {#if named && !listed}
    <option value={named}>{named}</option>
  {/if}
  <option value="+" data-add>{tr("Add Environment…")}</option>
</select>
