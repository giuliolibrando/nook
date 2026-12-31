<script lang="ts">
  import { tr } from "../../lib/i18n.svelte";
  import type { ConnectionDetailDto } from "../../lib/types";
  import { type PendingRows, withProperty, withVariable } from "./pendingRows";

  interface Props {
    draft: ConnectionDetailDto;
    /** What is typed and not added yet. */
    pending: PendingRows;
  }

  let { draft = $bindable(), pending = $bindable() }: Props = $props();

  function addVariable(): void {
    if (pending.variable.name.trim()) [draft, pending] = withVariable(draft, pending);
  }

  function addProperty(): void {
    if (pending.property.name.trim()) [draft, pending] = withProperty(draft, pending);
  }

  function onEnterIn(add: () => void): (e: KeyboardEvent) => void {
    return (e) => {
      if (e.key !== "Enter" || !(e.target instanceof HTMLInputElement)) return;
      e.preventDefault();
      add();
    };
  }
</script>

<div class="cm-sec-head">
  <h4>{tr("Variables & Data")}</h4>
  <p>{tr("Local variables and custom metadata for this connection")}</p>
</div>

<div class="cm-card">
  <div class="cm-card-title">{tr("Local Variables")}</div>
  <p class="cm-card-sub">{tr("Use ${value} syntax in connection fields", { value: "{variable_name}" })}</p>

  {#if draft.local_variables.length === 0}
    <div class="cm-empty-well">{tr("No variables defined")}</div>
  {:else}
    {#each draft.local_variables as v, idx (v.name + idx)}
      <div class="cm-row">
        <div class="cm-meta">
          <strong class="mono">${"{" + v.name + "}"}</strong>
          <span>{v.is_secret ? `•••••••• (${tr("secret")})` : v.value}</span>
        </div>
        <button
          type="button"
          class="cm-icon-x"
          onclick={() =>
            (draft = {
              ...draft,
              local_variables: draft.local_variables.filter((_, i) => i !== idx),
            })}
        >
          ×
        </button>
      </div>
    {/each}
  {/if}

  {#if pending.addingVariable}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="inline-editor" onkeydown={onEnterIn(addVariable)}>
      <input type="text" class="cm-input" placeholder="variable_name" bind:value={pending.variable.name} />
      <input
        type={pending.variable.is_secret ? "password" : "text"}
        class="cm-input flex-1"
        placeholder={tr("Value")}
        bind:value={pending.variable.value}
      />
      <label class="secret-lbl">
        <input type="checkbox" bind:checked={pending.variable.is_secret} />
        {tr("Secret")}
      </label>
      <button type="button" class="cm-btn-blue" onclick={addVariable}>{tr("Add")}</button>
    </div>
  {/if}

  <div class="card-foot-bar">
    <button type="button" class="cm-btn-sec" onclick={() => (pending.addingVariable = !pending.addingVariable)}>
      {tr("+ Add Variable")}
    </button>
  </div>
</div>

<div class="cm-card">
  <div class="cm-card-title">{tr("Custom Properties")}</div>
  <p class="cm-card-sub">{tr("Text, URL (clickable), or Protected (masked) metadata")}</p>

  {#if draft.custom_properties.length === 0}
    <div class="cm-empty-well">{tr("No custom properties defined")}</div>
  {:else}
    {#each draft.custom_properties as p, idx (p.name + idx)}
      <div class="cm-row">
        <div class="cm-meta">
          <strong>{p.name} <span class="prop-badge">{p.property_type}</span></strong>
          <span>{p.property_type === "protected" ? "••••••••" : p.value}</span>
        </div>
        <button
          type="button"
          class="cm-icon-x"
          onclick={() =>
            (draft = {
              ...draft,
              custom_properties: draft.custom_properties.filter((_, i) => i !== idx),
            })}
        >
          ×
        </button>
      </div>
    {/each}
  {/if}

  {#if pending.addingProperty}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="inline-editor" onkeydown={onEnterIn(addProperty)}>
      <input type="text" class="cm-input" placeholder={tr("Property name")} bind:value={pending.property.name} />
      <select class="cm-select sm-sel" aria-label={tr("Type")} bind:value={pending.property.property_type}>
        <option value="text">{tr("Text")}</option>
        <option value="url">URL</option>
        <option value="protected">{tr("Protected")}</option>
      </select>
      <input
        type={pending.property.property_type === "protected" ? "password" : "text"}
        class="cm-input flex-1"
        placeholder={tr("Value")}
        bind:value={pending.property.value}
      />
      <button type="button" class="cm-btn-blue" onclick={addProperty}>{tr("Add")}</button>
    </div>
  {/if}

  <div class="card-foot-bar">
    <button type="button" class="cm-btn-sec" onclick={() => (pending.addingProperty = !pending.addingProperty)}>
      {tr("+ Add Property")}
    </button>
  </div>
</div>

<style>
  .card-foot-bar {
    display: flex;
    justify-content: flex-end;
    padding: 4px 16px 12px;
  }

  .inline-editor {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px 16px;
    border-top: 1px solid var(--border-subtle);
    background: var(--bg-app);
  }

  .flex-1 {
    flex: 1;
    width: auto !important;
  }

  .sm-sel {
    min-width: 105px !important;
  }

  .secret-lbl {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 12px;
    color: var(--text-secondary);
    white-space: nowrap;
  }

  .mono {
    font-family: var(--font-mono);
  }

  .prop-badge {
    display: inline-block !important;
    margin-left: 6px;
    padding: 1px 6px;
    border-radius: 4px;
    background: var(--bg-elevated);
    font-size: 10px !important;
    text-transform: uppercase;
  }
</style>
