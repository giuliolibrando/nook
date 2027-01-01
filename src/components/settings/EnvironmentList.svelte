<script lang="ts">
  import { dialogs } from "../../lib/dialogs.svelte";
  import { MAX_ENVIRONMENT_LENGTH, environmentColor, environmentFrom, environmentName, environmentTag } from "../../lib/environment";
  import { tr } from "../../lib/i18n.svelte";
  import { modalFocus } from "../../lib/modalFocus";
  import { store } from "../../lib/stores.svelte";
  import type { EnvironmentEntry } from "../../lib/types";
  import AccentColorPicker from "./AccentColorPicker.svelte";

  interface Props {
    /** Saves the new list, and says whether it could. */
    onchange: (list: EnvironmentEntry[]) => Promise<boolean>;
  }

  let { onchange }: Props = $props();

  /** The order on screen while a row is dragged. */
  let dragged = $state<{ name: string; list: EnvironmentEntry[] } | null>(null);
  /** What the dialog edits; `old` is null for a new one. */
  let editing = $state<{ old: EnvironmentEntry | null; name: string; short: string } | null>(null);
  let listElement = $state<HTMLUListElement | null>(null);

  const list = $derived(dragged?.list ?? store.environments);

  const protectedCount = $derived(store.environments.filter((e) => e.protected).length);

  const problem = $derived.by(() => {
    if (!editing) return null;
    const name = environmentFrom(editing.name);
    if (!name) return "";
    if (name.toLowerCase() === "inherit") return tr("This name cannot be used");
    const same = store.environments.find((e) => e.name.toLowerCase() === name.toLowerCase());
    return same && same !== editing.old ? tr("There is already an environment with this name") : null;
  });

  function change(name: string, next: Partial<EnvironmentEntry>): Promise<boolean> {
    return onchange(store.environments.map((e) => (e.name === name ? { ...e, ...next } : e)));
  }

  function moved(from: EnvironmentEntry[], name: string, to: number): EnvironmentEntry[] {
    const entry = from.find((e) => e.name === name);
    if (!entry) return from;
    const others = from.filter((e) => e !== entry);
    return [...others.slice(0, to), entry, ...others.slice(to)];
  }

  function startDrag(e: PointerEvent, name: string): void {
    if (e.button !== 0 || !listElement) return;
    const grip = e.currentTarget as HTMLElement;
    const rows = listElement;
    grip.setPointerCapture(e.pointerId);
    dragged = { name, list: store.environments };
    const follow = (event: PointerEvent): void => {
      const { top, height } = rows.getBoundingClientRect();
      const count = store.environments.length;
      const to = Math.floor(((event.clientY - top) / height) * count);
      dragged = { name, list: moved(store.environments, name, Math.max(0, Math.min(count - 1, to))) };
    };
    const end = (event: PointerEvent): void => {
      grip.removeEventListener("pointermove", follow);
      grip.removeEventListener("pointerup", end);
      grip.removeEventListener("pointercancel", end);
      const next = dragged?.list;
      const isNew = next?.some((entry, n) => entry.name !== store.environments[n]?.name);
      if (event.type === "pointerup" && next && isNew) void onchange(next).finally(() => (dragged = null));
      else dragged = null;
    };
    grip.addEventListener("pointermove", follow);
    grip.addEventListener("pointerup", end);
    grip.addEventListener("pointercancel", end);
  }

  function moveWithKeys(e: KeyboardEvent, name: string): void {
    const step = e.key === "ArrowUp" ? -1 : e.key === "ArrowDown" ? 1 : 0;
    if (!step) return;
    e.preventDefault();
    const to = store.environments.findIndex((entry) => entry.name === name) + step;
    if (to >= 0 && to < store.environments.length) void onchange(moved(store.environments, name, to));
  }

  async function submit(e: Event): Promise<void> {
    e.preventDefault();
    const name = environmentFrom(editing?.name);
    if (!editing || !name || problem !== null) return;
    const { old } = editing;
    const short = editing.short.trim() || null;
    editing = null;
    if (!old) {
      await onchange([...store.environments, { name, short }]);
      return;
    }
    // Taken before the connections change, since they can add to the list.
    const before = store.environments;
    const renamed = { ...old, name, short, color: name === old.name ? old.color : environmentColor(old.name, before) };
    const after = before.map((entry) => (entry.name === old.name ? renamed : entry));
    const isOther = name.toLowerCase() !== old.name.toLowerCase();
    if (name !== old.name && store.usesEnvironment(old.name)) {
      // Both names are there meanwhile, so that what is protected is never without it.
      if (isOther && !(await onchange(before.flatMap((e) => (e.name === old.name ? [e, renamed] : [e]))))) return;
      if (!(await store.replaceEnvironment(old.name, name))) {
        if (isOther) await onchange(before);
        return;
      }
    }
    await onchange(after);
  }

  async function toggleProtection(entry: EnvironmentEntry): Promise<void> {
    if (entry.protected) {
      const ok = await dialogs.confirm({
        title: tr("Stop protecting \"{name}\"?", { name: environmentName(entry.name) }),
        message: tr("Nook will no longer ask there before it pastes several lines, runs scripts or broadcasts, and AI assistants will have fewer limits."),
        confirmLabel: tr("Stop Protecting"),
        danger: true,
      });
      if (!ok) return;
    }
    await change(entry.name, { protected: !entry.protected });
  }

  async function remove(entry: EnvironmentEntry): Promise<void> {
    if (store.usesEnvironment(entry.name)) {
      const ok = await dialogs.confirm({
        title: tr("Delete the environment \"{name}\"?", { name: environmentName(entry.name) }),
        message: tr("The connections and groups that have it stay, without it. They take the environment of the group above, if it has one."),
        confirmLabel: tr("Delete"),
        danger: true,
      });
      if (!ok || !(await store.replaceEnvironment(entry.name, null))) return;
    }
    await onchange(store.environments.filter((e) => e.name !== entry.name));
  }
</script>

<svelte:window
  onkeydown={(e) => {
    if (editing && store.escapesForm(e)) {
      e.preventDefault();
      editing = null;
    }
  }}
/>

<div class="s-row env-head">
  <div class="s-meta">
    <strong>{tr("Label colors & environments")}</strong>
    <span>{tr("Manage environments and colors. Nook asks before risky actions, and limits AI assistants, in those with a closed lock.")}</span>
  </div>
  <button type="button" class="add" onclick={() => (editing = { old: null, name: "", short: "" })}>
    <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" aria-hidden="true">
      <path d="M8 3v10M3 8h10" />
    </svg>
    {tr("Add Environment")}
  </button>
</div>

<ul class="env-list" bind:this={listElement}>
  {#each list as entry (entry.name)}
    <li class={[dragged?.name === entry.name && "dragged"]}>
      <button
        type="button"
        class="grip"
        aria-label={tr("Move {name}: drag, or use the up and down arrows", { name: environmentName(entry.name) })}
        title={tr("Drag to reorder")}
        onpointerdown={(e) => startDrag(e, entry.name)}
        onkeydown={(e) => moveWithKeys(e, entry.name)}
      >
        <svg viewBox="0 0 10 16" width="9" height="14" fill="currentColor" aria-hidden="true">
          <circle cx="2.5" cy="3" r="1.3" /><circle cx="7.5" cy="3" r="1.3" />
          <circle cx="2.5" cy="8" r="1.3" /><circle cx="7.5" cy="8" r="1.3" />
          <circle cx="2.5" cy="13" r="1.3" /><circle cx="7.5" cy="13" r="1.3" />
        </svg>
      </button>
      <span class="bar" style:background={environmentColor(entry.name, list)}></span>
      <span class="name">{environmentName(entry.name)}</span>
      <AccentColorPicker
        value={environmentColor(entry.name, list)}
        label={tr("Color of {name}", { name: environmentName(entry.name) })}
        onchange={(color) => void change(entry.name, { color })}
        onreset={entry.color ? () => void change(entry.name, { color: null }) : undefined}
      />
      <button
        type="button"
        class="tool"
        aria-label={tr("Edit {name}", { name: environmentName(entry.name) })}
        onclick={() => (editing = { old: entry, name: environmentName(entry.name), short: entry.short ?? "" })}
      >
        <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linejoin="round" aria-hidden="true">
          <path d="M11.2 2.6a1.6 1.6 0 0 1 2.2 2.2L5.6 12.6l-3 .8.8-3 7.8-7.8Z" />
        </svg>
        {tr("Edit")}
      </button>
      <button
        type="button"
        class={["tool icon", entry.protected && "locked"]}
        aria-pressed={Boolean(entry.protected)}
        disabled={entry.protected && protectedCount < 2}
        aria-label={tr("Protect {name}", { name: environmentName(entry.name) })}
        title={!entry.protected
          ? tr("Not protected: click to protect it")
          : protectedCount < 2
            ? tr("Protected. At least one environment has to be")
            : tr("Protected: click to stop protecting it")}
        onclick={() => void toggleProtection(entry)}
      >
        <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <rect x="3.2" y="7.2" width="9.6" height="6.3" rx="1.3" fill={entry.protected ? "currentColor" : "none"} />
          <path d={entry.protected ? "M5.3 7.2V5a2.7 2.7 0 0 1 5.4 0v2.2" : "M5.3 7.2V4.6a2.7 2.7 0 0 1 5.2-1"} />
        </svg>
      </button>
      <button
        type="button"
        class="tool icon"
        disabled={entry.protected}
        aria-label={tr("Delete {name}", { name: environmentName(entry.name) })}
        title={entry.protected ? tr("Protected environments cannot be deleted") : tr("Delete")}
        onclick={() => void remove(entry)}
      >
        <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="M2.8 4.3h10.4M6 4.3V2.9h4v1.4M4 4.3l.6 9h6.8l.6-9M6.7 6.8v4M9.3 6.8v4" />
        </svg>
      </button>
    </li>
  {/each}
</ul>

{#if editing}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="backdrop"
    {@attach modalFocus}
    onclick={(e) => {
      if (e.target === e.currentTarget) editing = null;
    }}
  >
    <div role="dialog" aria-modal="true" aria-labelledby="env-dialog-title" tabindex="-1">
    <form class="dialog" onsubmit={submit}>
      <h3 id="env-dialog-title">{editing.old ? tr("Edit Environment") : tr("Add Environment")}</h3>
      <label>
        <span>{tr("Name")}</span>
        <input type="text" maxlength={MAX_ENVIRONMENT_LENGTH} bind:value={editing.name} />
      </label>
      {#if problem}
        <p class="problem" role="alert">{problem}</p>
      {:else if editing.old}
        <p>{tr("The connections and groups that have it get the new name.")}</p>
      {/if}
      <label>
        <span>{tr("Short name (optional)")}</span>
        <input
          type="text"
          maxlength="8"
          placeholder={environmentTag(environmentFrom(editing.name) ?? "")}
          bind:value={editing.short}
        />
      </label>
      <footer>
        <button type="button" class="s-btn-subtle" onclick={() => (editing = null)}>{tr("Cancel")}</button>
        <button type="submit" class="s-btn-primary" disabled={problem !== null}>{editing.old ? tr("Save") : tr("Add")}</button>
      </footer>
    </form>
    </div>
  </div>
{/if}

<style>
  .add {
    flex-shrink: 0;
    height: 31px;
    padding: 0 12px;
    border-radius: 7px;
    display: inline-flex;
    align-items: center;
    gap: 7px;
    background: color-mix(in srgb, var(--accent-blue) 22%, transparent);
    border: 1px solid var(--accent-blue);
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 500;
    white-space: nowrap;
  }

  .add:hover {
    background: color-mix(in srgb, var(--accent-blue) 34%, transparent);
  }

  .env-list {
    margin: 0 16px 16px;
    padding: 0;
    list-style: none;
    border: 1px solid var(--border-strong);
    border-radius: 8px;
  }

  li {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 38px;
    padding: 0 7px 0 8px;
  }

  li + li {
    border-top: 1px solid var(--border-subtle);
  }

  li:hover,
  li.dragged {
    background: var(--bg-hover);
  }

  .grip {
    height: 26px;
    padding: 0 4px;
    display: inline-flex;
    align-items: center;
    color: var(--text-muted);
    cursor: grab;
    touch-action: none;
  }

  li.dragged .grip {
    cursor: grabbing;
  }

  .bar {
    flex-shrink: 0;
    width: 4px;
    height: 14px;
    border-radius: 1.5px;
  }

  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 13px;
    color: var(--text-primary);
  }

  .tool {
    flex-shrink: 0;
    height: 26px;
    padding: 0 9px;
    border-radius: 6px;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 500;
  }

  .tool.locked:disabled {
    opacity: 1;
  }

  .tool.locked {
    color: var(--accent-blue);
  }

  .tool.icon {
    padding: 0 6px;
  }

  .tool:hover:not(:disabled) {
    background: var(--bg-active-row);
  }

  .tool:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 115;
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
    gap: 12px;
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

  .dialog input {
    height: 33px;
    padding: 0 10px;
    border-radius: 7px;
    background: var(--bg-app);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 12.5px;
    outline: none;
  }

  .dialog input:focus {
    border-color: var(--accent-blue);
  }

  .dialog input:disabled {
    opacity: 0.55;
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
</style>
