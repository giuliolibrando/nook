<script lang="ts">
  import { searchable } from "../lib/searchText";
  import { deleteRecording, listRecordings, readRecordingText } from "../lib/api";
  import { dialogs } from "../lib/dialogs.svelte";
  import { tr, trBackend, trn } from "../lib/i18n.svelte";
  import {
    readRecording,
    startOf,
    toCommandList,
    toJsonLines,
    toMarkdown,
    type ReadRecording,
  } from "../lib/recording";
  import { store } from "../lib/stores.svelte";
  import { formatSize } from "../lib/transfer";
  import type { RecordingDto } from "../lib/types";
  import { modalFocus } from "../lib/modalFocus";

  const view = $derived(store.recordingsView);

  let recordings = $state<RecordingDto[]>([]);
  let query = $state("");
  let selected = $state<RecordingDto | null>(null);
  let text = $state("");
  let read = $state<ReadRecording | null>(null);
  let error = $state<string | null>(null);
  let loading = $state(false);
  /** The commands whose output is shown. */
  let open = $state<Record<number, boolean>>({});

  const shown = $derived(
    recordings.filter((r) => searchable(r.title).includes(searchable(query.trim()))),
  );
  const message = (err: unknown): string => trBackend(err instanceof Error ? err.message : String(err));

  $effect(() => {
    if (!view) return;
    query = view.name ?? "";
    selected = null;
    read = null;
    error = null;
    void load(view.id);
  });

  async function load(id: string | undefined): Promise<void> {
    const asked = view;
    try {
      const found = await listRecordings();
      if (asked !== view) return;
      recordings = found;
      const first = found.find((r) => r.id === id);
      if (first) await select(first);
    } catch (err) {
      error = message(err);
    }
  }

  async function select(recording: RecordingDto): Promise<void> {
    selected = recording;
    read = null;
    text = "";
    error = null;
    open = {};
    loading = true;
    const isCurrent = (): boolean => selected?.id === recording.id;
    try {
      const content = await readRecordingText(recording.id);
      const result = await readRecording(content);
      if (!isCurrent()) return;
      text = content;
      read = result;
    } catch (err) {
      if (isCurrent()) error = message(err);
    } finally {
      if (isCurrent()) loading = false;
    }
  }

  function save(extension: string, content: string): void {
    if (!selected) return;
    void store.saveText(
      tr("Save Recording"),
      selected.id.replace(/\.cast$/, extension),
      content,
      tr("recording for \"{title}\"", { title: selected.title }),
    );
  }

  async function remove(): Promise<void> {
    const target = selected;
    if (!target) return;
    const sure = await dialogs.confirm({
      title: tr("Delete the recording?"),
      message: tr("The recording for \"{title}\" cannot be recovered.", { title: target.title }),
      confirmLabel: tr("Delete"),
      danger: true,
    });
    if (!sure) return;
    try {
      await deleteRecording(target.id);
      recordings = recordings.filter((r) => r.id !== target.id);
      selected = null;
      read = null;
    } catch (err) {
      error = message(err);
    }
  }

  const close = (): void => {
    store.recordingsView = null;
  };
</script>

<svelte:window
  onkeydown={(e) => {
    if (view && e.key === "Escape" && !dialogs.current) close();
  }}
/>

{#if view}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="backdrop" {@attach modalFocus} onclick={(e) => e.target === e.currentTarget && close()}>
    <div class="dialog" role="dialog" aria-modal="true" aria-label={tr("Recordings")}>
      <header>
        <h3>{tr("Recordings")}</h3>
        <button type="button" class="x-btn" aria-label={tr("Close")} onclick={close}>×</button>
      </header>
      <div class="columns">
        <aside>
          <input type="text" placeholder={tr("Search...")} aria-label={tr("Search...")} bind:value={query} />
          <div class="list">
            {#each shown as recording (recording.id)}
              <button
                type="button"
                class={["entry", selected?.id === recording.id && "active"]}
                onclick={() => void select(recording)}
              >
                <strong>{recording.title}</strong>
                <span>{new Date(recording.started_at * 1000).toLocaleString()} · {formatSize(recording.size_bytes)}</span>
              </button>
            {:else}
              <p class="muted">{tr("No recordings. Start one from the menu of a terminal tab, under Session & Output.")}</p>
            {/each}
          </div>
        </aside>
        <section>
          {#if error}
            <p class="error" role="alert">{error}</p>
          {:else if loading}
            <p class="muted">{tr("Loading…")}</p>
          {:else if read && selected}
            <div class="actions">
              <span class="muted">{trn(read.commands.length, "{n} command", "{n} commands")}</span>
              <button type="button" onclick={() => save(".cast", text)} title={tr("Whole session, for asciinema and other players")}>
                {tr("Session (.cast)")}
              </button>
              <button type="button" disabled={!read.commands.length} onclick={() => read && save(".md", toMarkdown(read))} title={tr("Commands with their output, to read or attach to a ticket")}>
                Markdown
              </button>
              <button type="button" disabled={!read.commands.length} onclick={() => read && save(".jsonl", toJsonLines(read))} title={tr("Commands with their output, for jq and other programs")}>
                JSON Lines
              </button>
              <button type="button" disabled={!read.commands.length} onclick={() => read && save(".txt", toCommandList(read))}>
                {tr("Commands Only")}
              </button>
              <button type="button" class="danger" onclick={() => void remove()}>{tr("Delete")}</button>
            </div>
            <div class="commands">
              {#each read.commands as command, n (n)}
                <button
                  type="button"
                  class="command"
                  aria-expanded={open[n] ?? false}
                  onclick={() => (open[n] = !open[n])}
                >
                  <time>{startOf(read, command).toLocaleTimeString()}</time>
                  <code>{command.command}</code>
                  {#if command.duration !== null}<span class="muted">{command.duration.toFixed(1)} s</span>{/if}
                  {#if command.exitCode !== null}
                    <span class={["exit", command.exitCode !== 0 && "failed"]} title={tr("Exit code")}>{command.exitCode}</span>
                  {/if}
                </button>
                {#if open[n]}<pre>{command.output || tr("No output")}</pre>{/if}
              {:else}
                <p class="muted">{tr("No commands found. The whole session can still be saved.")}</p>
              {/each}
            </div>
          {:else}
            <p class="muted">{tr("Choose a recording to see its commands.")}</p>
          {/if}
        </section>
      </div>
    </div>
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 110;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 20px;
    background: rgba(0, 0, 0, 0.58);
  }

  .dialog {
    width: min(1000px, 100%);
    height: min(640px, 100%);
    display: flex;
    flex-direction: column;
    font-size: 12.5px;
    color: var(--text-primary);
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    border-radius: 12px;
    box-shadow: 0 24px 60px rgba(0, 0, 0, 0.65);
    overflow: hidden;
  }

  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 14px 16px;
    border-bottom: 1px solid var(--border-subtle);
  }

  h3 {
    margin: 0;
    font-size: 14.5px;
    font-weight: 600;
  }

  .x-btn {
    width: 24px;
    height: 24px;
    font-size: 16px;
    color: var(--text-muted);
    border-radius: 6px;
  }

  .columns {
    flex: 1;
    min-height: 0;
    display: flex;
  }

  aside {
    width: 270px;
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px;
    border-right: 1px solid var(--border-subtle);
  }

  aside input {
    height: 31px;
    padding: 0 10px;
    color: var(--text-primary);
    background: var(--bg-app);
    border: 1px solid var(--border-strong);
    border-radius: 7px;
  }

  .list,
  .commands {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
  }

  .entry {
    width: 100%;
    display: flex;
    flex-direction: column;
    gap: 3px;
    padding: 8px 10px;
    text-align: left;
    border-radius: 7px;
  }

  .entry span,
  .muted,
  time {
    font-size: 11.5px;
    color: var(--text-secondary);
    font-variant-numeric: tabular-nums;
  }

  .entry:hover,
  .command:hover,
  .x-btn:hover {
    background: var(--bg-hover);
  }

  .entry.active {
    background: var(--bg-elevated);
  }

  section {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    padding: 12px 14px;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    padding-bottom: 10px;
  }

  .actions .muted {
    margin-right: auto;
  }

  .actions button {
    height: 28px;
    padding: 0 11px;
    color: var(--text-primary);
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    border-radius: 7px;
  }

  .actions button:disabled {
    opacity: 0.5;
  }

  .actions .danger,
  .error,
  .exit.failed {
    color: var(--status-red);
  }

  .command {
    width: 100%;
    display: flex;
    align-items: baseline;
    gap: 10px;
    padding: 6px 8px;
    text-align: left;
    border-radius: 6px;
  }

  .command code {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: pre;
    font-family: var(--font-mono);
  }

  .exit {
    min-width: 18px;
    text-align: right;
    font-variant-numeric: tabular-nums;
  }

  pre {
    margin: 2px 0 8px;
    padding: 10px 12px;
    max-height: 300px;
    overflow: auto;
    font-family: var(--font-mono);
    font-size: 11.5px;
    background: var(--bg-app);
    border-radius: 7px;
    user-select: text;
  }
</style>
