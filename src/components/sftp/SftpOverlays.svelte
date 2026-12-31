<script module lang="ts">
  import type { FileEntryDto } from "../../lib/types";

  export type SftpPromptState =
    | { kind: "mkdir"; side: "local" | "remote"; value: string }
    | { kind: "rename"; side: "local" | "remote"; entry: FileEntryDto; value: string }
    | { kind: "transfer_to"; side: "local" | "remote"; entries: FileEntryDto[]; value: string }
    | { kind: "delete"; side: "local" | "remote"; entries: FileEntryDto[] };

  export interface SftpEditorState {
    side: "local" | "remote";
    entry: FileEntryDto;
    content: string;
    original: string;
    saving: boolean;
  }

  export interface SftpChmodState {
    side: "local" | "remote";
    entry: FileEntryDto;
    octal: string;
    saving: boolean;
  }

  export interface SftpPropertiesState {
    side: "local" | "remote";
    entry: FileEntryDto;
  }

  /** `"name"` for one entry, a count for more. */
  export function describeEntries(entries: FileEntryDto[]): string {
    return entries.length === 1 ? `"${entries[0].name}"` : trn(entries.length, "{n} item", "{n} items");
  }

  export function symbolicToOctal(perms: string): string {
    const clean = perms.trim();
    const body = clean.length >= 10 ? clean.slice(1, 10) : clean.slice(0, 9);
    if (body.length < 9) return "0644";
    const calc = (off: number) =>
      (body[off] === "r" ? 4 : 0) +
      (body[off + 1] === "w" ? 2 : 0) +
      (["x", "s", "t"].includes(body[off + 2]) ? 1 : 0);
    return `0${calc(0)}${calc(3)}${calc(6)}`;
  }
</script>

<script lang="ts">
  import { formatLocale, rich, tr, trn } from "../../lib/i18n.svelte";
  import { dialogs } from "../../lib/dialogs.svelte";
  import { modalFocus } from "../../lib/modalFocus";

  let {
    prompt = $bindable<SftpPromptState | null>(null),
    editor = $bindable<SftpEditorState | null>(null),
    chmod = $bindable<SftpChmodState | null>(null),
    properties = $bindable<SftpPropertiesState | null>(null),
    busy = false,
    visible,
    onSubmitPrompt,
    onSaveEditor,
    onApplyChmod,
    onCopyPath,
  }: {
    prompt: SftpPromptState | null;
    editor: SftpEditorState | null;
    chmod: SftpChmodState | null;
    properties: SftpPropertiesState | null;
    busy: boolean;
    /** Whether the browser is on screen: a hidden one leaves the keyboard alone. */
    visible: boolean;
    onSubmitPrompt: (p: SftpPromptState) => Promise<void>;
    onSaveEditor: (ed: SftpEditorState) => Promise<void>;
    onApplyChmod: (ch: SftpChmodState) => Promise<void>;
    onCopyPath: (path: string) => void;
  } = $props();

  const MAX_LISTED = 8;

  let promptInputEl = $state<HTMLInputElement | null>(null);

  $effect(() => {
    if (prompt && prompt.kind !== "delete") {
      requestAnimationFrame(() => {
        promptInputEl?.focus();
        promptInputEl?.select();
      });
    }
  });

  function formatBytes(bytes: number, isDir: boolean): string {
    if (isDir) return "—";
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB (${tr("{count} bytes", { count: bytes.toLocaleString(formatLocale()) })})`;
    if (bytes < 1024 * 1024 * 1024) {
      return `${(bytes / (1024 * 1024)).toFixed(2)} MB (${tr("{count} bytes", { count: bytes.toLocaleString(formatLocale()) })})`;
    }
    return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB (${tr("{count} bytes", { count: bytes.toLocaleString(formatLocale()) })})`;
  }

  function octalToBits(octal: string): number {
    const clean = octal.trim();
    if (!/^[0-7]{3,4}$/.test(clean)) return 0o644;
    return Number.parseInt(clean, 8) & 0o777;
  }

  function bitsToSymbolic(bits: number, isDir: boolean): string {
    const prefix = isDir ? "d" : "-";
    const masks: Array<[number, string]> = [
      [0o400, "r"],
      [0o200, "w"],
      [0o100, "x"],
      [0o040, "r"],
      [0o020, "w"],
      [0o010, "x"],
      [0o004, "r"],
      [0o002, "w"],
      [0o001, "x"],
    ];
    return prefix + masks.map(([m, ch]) => (bits & m ? ch : "-")).join("");
  }

  function toggleBit(mask: number): void {
    if (!chmod) return;
    const next = octalToBits(chmod.octal) ^ mask;
    chmod = { ...chmod, octal: `0${next.toString(8).padStart(3, "0")}` };
  }

  const chmodBits = $derived(chmod ? octalToBits(chmod.octal) : 0o644);
  const chmodValid = $derived(chmod ? /^[0-7]{3,4}$/.test(chmod.octal.trim()) : false);
  const editorDirty = $derived(editor ? editor.content !== editor.original : false);

  async function requestCloseEditor(): Promise<void> {
    if (!editor || editor.saving) return;
    if (
      editorDirty &&
      !(await dialogs.confirm({
        title: tr("Discard unsaved changes?"),
        message: tr("The changes to \"{name}\" have not been saved.", { name: editor.entry.name }),
        confirmLabel: tr("Discard"),
        cancelLabel: tr("Keep Editing"),
        danger: true,
      }))
    ) {
      return;
    }
    editor = null;
  }

  function handleWindowKeydown(e: KeyboardEvent): void {
    if (!visible || dialogs.current) return;
    if (e.key === "Escape") {
      if (prompt) {
        prompt = null;
      } else if (chmod) {
        chmod = null;
      } else if (properties) {
        properties = null;
      } else {
        void requestCloseEditor();
      }
    }
    if (editor && (e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "s") {
      e.preventDefault();
      if (!editor.saving) void onSaveEditor(editor);
    }
  }

  function deleteQuestion({ side, entries }: Extract<SftpPromptState, { kind: "delete" }>): ReturnType<typeof rich> {
    const what = entries.length > 1 ? tr("these {count} items", { count: entries.length }) : entries[0].name;
    return side === "local"
      ? rich("Permanently delete <1>{what}</1> from the local filesystem?", { what })
      : rich("Permanently delete <1>{what}</1> from the remote server?", { what });
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

{#if prompt}
  <div class="modal-backdrop" {@attach modalFocus} role="presentation">
    <div class="modal-card" role="dialog" aria-modal="true">
      {#if prompt.kind === "delete"}
        <header class="modal-head">
          <h3>
            {prompt.entries.length > 1
              ? tr("Delete {ctxCount} Items", { ctxCount: prompt.entries.length })
              : prompt.entries[0].is_dir
                ? tr("Delete Folder")
                : tr("Delete File")}
          </h3>
          <button type="button" class="x-btn" aria-label={tr("Close")} onclick={() => (prompt = null)}>
            ×
          </button>
        </header>
        <div class="modal-body">
          <p class="confirm-text">
            {#each deleteQuestion(prompt) as part}{#if part.tag === 1}<strong>{part.text}</strong>{:else}{part.text}{/if}{/each}
            {#if prompt.entries.some((e) => e.is_dir)}
              {tr("Folders are deleted with everything inside them.")}
            {/if}
          </p>
          <div class="path-box">
            {#each prompt.entries.slice(0, MAX_LISTED) as entry (entry.path)}
              <div>{entry.path}{entry.is_dir ? "/" : ""}</div>
            {/each}
            {#if prompt.entries.length > MAX_LISTED}
              <div>{tr("and {count} more", { count: prompt.entries.length - MAX_LISTED })}</div>
            {/if}
          </div>
        </div>
        <footer class="modal-foot">
          <button type="button" class="m-btn" disabled={busy} onclick={() => (prompt = null)}>
            {tr("Cancel")}
          </button>
          <button
            type="button"
            class="m-btn danger"
            disabled={busy}
            onclick={() => prompt && void onSubmitPrompt(prompt)}
          >
            {busy ? tr("Deleting…") : tr("Delete")}
          </button>
        </footer>
      {:else}
        <form
          onsubmit={(e) => {
            e.preventDefault();
            if (prompt && prompt.kind !== "delete" && prompt.value.trim() && !busy) {
              void onSubmitPrompt(prompt);
            }
          }}
        >
          <header class="modal-head">
            <h3>
              {#if prompt.kind === "mkdir"}
                {prompt.side === "local" ? tr("New Local Folder") : tr("New Remote Folder")}
              {:else if prompt.kind === "rename"}
                {prompt.entry.is_dir ? tr("Rename Folder") : tr("Rename File")}
              {:else if prompt.side === "remote"}
                {tr("Download to…")}
              {:else}
                {tr("Upload to…")}
              {/if}
            </h3>
            <button type="button" class="x-btn" aria-label={tr("Close")} onclick={() => (prompt = null)}>
              ×
            </button>
          </header>
          <div class="modal-body">
            <label class="field-lbl" for="sftp-prompt-input">
              {#if prompt.kind === "mkdir"}
                {tr("Folder name")}
              {:else if prompt.kind === "rename"}
                {#each rich("New name for <1>{name}</1>", { name: prompt.entry.name }) as part}{#if part.tag === 1}<strong>{part.text}</strong>{:else}{part.text}{/if}{/each}
              {:else if prompt.side === "remote"}
                {#each rich("Local destination directory for <1>{what}</1>", { what: describeEntries(prompt.entries) }) as part}{#if part.tag === 1}<strong>{part.text}</strong>{:else}{part.text}{/if}{/each}
              {:else}
                {#each rich("Remote destination directory for <1>{what}</1>", { what: describeEntries(prompt.entries) }) as part}{#if part.tag === 1}<strong>{part.text}</strong>{:else}{part.text}{/if}{/each}
              {/if}
            </label>
            <input
              bind:this={promptInputEl}
              id="sftp-prompt-input"
              class="m-input"
              type="text"
              bind:value={prompt.value}
              placeholder={prompt.kind === "mkdir" ? "new-folder" : "/path/to/destination"}
            />
          </div>
          <footer class="modal-foot">
            <button type="button" class="m-btn" disabled={busy} onclick={() => (prompt = null)}>
              {tr("Cancel")}
            </button>
            <button type="submit" class="m-btn primary" disabled={busy || !prompt.value.trim()}>
              {#if prompt.kind === "mkdir"}
                {tr("Create Folder")}
              {:else if prompt.kind === "rename"}
                {tr("Rename")}
              {:else if prompt.side === "remote"}
                {tr("Download")}
              {:else}
                {tr("Upload")}
              {/if}
            </button>
          </footer>
        </form>
      {/if}
    </div>
  </div>
{/if}

{#if chmod}
  <div
    class="modal-backdrop" {@attach modalFocus}
    role="presentation"
    onclick={(e) => {
      if (e.target === e.currentTarget && !chmod?.saving) chmod = null;
    }}
  >
    <div class="modal-card" role="dialog" aria-modal="true">
      <form
        onsubmit={(e) => {
          e.preventDefault();
          if (chmod && chmodValid && !chmod.saving) void onApplyChmod(chmod);
        }}
      >
        <header class="modal-head">
          <h3>{tr("Permissions (chmod)")}</h3>
          <button
            type="button"
            class="x-btn"
            aria-label={tr("Close")}
            disabled={chmod.saving}
            onclick={() => (chmod = null)}
          >
            ×
          </button>
        </header>
        <div class="modal-body">
          <div class="path-box">{chmod.entry.path}</div>
          <div class="chmod-grid">
            <div class="cg-head"></div>
            <div class="cg-head">{tr("Read")}</div>
            <div class="cg-head">{tr("Write")}</div>
            <div class="cg-head">{tr("Execute")}</div>

            <div class="cg-role">{tr("Owner")}</div>
            <label class="cg-cell">
              <input
                type="checkbox"
                checked={(chmodBits & 0o400) !== 0}
                onchange={() => toggleBit(0o400)}
              />
            </label>
            <label class="cg-cell">
              <input
                type="checkbox"
                checked={(chmodBits & 0o200) !== 0}
                onchange={() => toggleBit(0o200)}
              />
            </label>
            <label class="cg-cell">
              <input
                type="checkbox"
                checked={(chmodBits & 0o100) !== 0}
                onchange={() => toggleBit(0o100)}
              />
            </label>

            <div class="cg-role">{tr("Group")}</div>
            <label class="cg-cell">
              <input
                type="checkbox"
                checked={(chmodBits & 0o040) !== 0}
                onchange={() => toggleBit(0o040)}
              />
            </label>
            <label class="cg-cell">
              <input
                type="checkbox"
                checked={(chmodBits & 0o020) !== 0}
                onchange={() => toggleBit(0o020)}
              />
            </label>
            <label class="cg-cell">
              <input
                type="checkbox"
                checked={(chmodBits & 0o010) !== 0}
                onchange={() => toggleBit(0o010)}
              />
            </label>

            <div class="cg-role">{tr("Other")}</div>
            <label class="cg-cell">
              <input
                type="checkbox"
                checked={(chmodBits & 0o004) !== 0}
                onchange={() => toggleBit(0o004)}
              />
            </label>
            <label class="cg-cell">
              <input
                type="checkbox"
                checked={(chmodBits & 0o002) !== 0}
                onchange={() => toggleBit(0o002)}
              />
            </label>
            <label class="cg-cell">
              <input
                type="checkbox"
                checked={(chmodBits & 0o001) !== 0}
                onchange={() => toggleBit(0o001)}
              />
            </label>
          </div>

          <div class="octal-row">
            <label class="field-lbl" for="chmod-octal">{tr("Octal mode")}</label>
            <div class="octal-inputs">
              <input
                id="chmod-octal"
                class="m-input octal"
                type="text"
                maxlength="4"
                bind:value={chmod.octal}
                placeholder="0644"
              />
              <span class="sym-preview">{bitsToSymbolic(chmodBits, chmod.entry.is_dir)}</span>
            </div>
          </div>
        </div>
        <footer class="modal-foot">
          <button
            type="button"
            class="m-btn"
            disabled={chmod.saving}
            onclick={() => (chmod = null)}
          >
            {tr("Cancel")}
          </button>
          <button type="submit" class="m-btn primary" disabled={!chmodValid || chmod.saving}>
            {chmod.saving ? tr("Applying…") : tr("Apply Permissions")}
          </button>
        </footer>
      </form>
    </div>
  </div>
{/if}

{#if properties}
  <div
    class="modal-backdrop" {@attach modalFocus}
    role="presentation"
    onclick={(e) => {
      if (e.target === e.currentTarget) properties = null;
    }}
  >
    <div class="modal-card" role="dialog" aria-modal="true">
      <header class="modal-head">
        <h3>{tr("Properties")}</h3>
        <button type="button" class="x-btn" aria-label={tr("Close")} onclick={() => (properties = null)}>
          ×
        </button>
      </header>
      <div class="modal-body">
        <dl class="props-list">
          <dt>{tr("Name")}</dt>
          <dd>{properties.entry.name}</dd>

          <dt>{tr("Location")}</dt>
          <dd>{properties.side === "local" ? tr("Local") : tr("Remote (SFTP)")}</dd>

          <dt>{tr("Full Path")}</dt>
          <dd class="mono break">{properties.entry.path}</dd>

          <dt>{tr("Type")}</dt>
          <dd>
            {properties.entry.is_symlink
              ? tr("Symbolic Link")
              : properties.entry.is_dir
                ? tr("Directory")
                : tr("File")}
          </dd>

          <dt>{tr("Size")}</dt>
          <dd class="mono">{formatBytes(properties.entry.size, properties.entry.is_dir)}</dd>

          <dt>{tr("Modified")}</dt>
          <dd class="mono">{properties.entry.modified || "—"}</dd>

          <dt>{tr("Permissions")}</dt>
          <dd class="mono">
            {properties.entry.permissions} ({symbolicToOctal(properties.entry.permissions)})
          </dd>

          {#if properties.entry.owner || properties.entry.group}
            <dt>{tr("Owner / Group")}</dt>
            <dd class="mono">
              {properties.entry.owner || "—"} : {properties.entry.group || "—"}
            </dd>
          {/if}
        </dl>
      </div>
      <footer class="modal-foot">
        <button
          type="button"
          class="m-btn"
          onclick={() => properties && onCopyPath(properties.entry.path)}
        >
          {tr("Copy Path")}
        </button>
        <button type="button" class="m-btn primary" onclick={() => (properties = null)}>
          {tr("Close")}
        </button>
      </footer>
    </div>
  </div>
{/if}

{#if editor}
  <div class="modal-backdrop" {@attach modalFocus} role="presentation">
    <div class="modal-card editor-card" role="dialog" aria-modal="true">
      <header class="modal-head">
        <div class="ed-title">
          <span class="ed-pill">{editor.side === "local" ? tr("LOCAL") : tr("REMOTE")}</span>
          <h3>{editor.entry.name}</h3>
          {#if editorDirty}
            <span class="dirty-dot" title={tr("Unsaved changes")}></span>
          {/if}
          <span class="ed-path">{editor.entry.path}</span>
        </div>
        <button
          type="button"
          class="x-btn"
          aria-label={tr("Close")}
          disabled={editor.saving}
          onclick={() => void requestCloseEditor()}
        >
          ×
        </button>
      </header>
      <div class="editor-body">
        <textarea
          class="code-editor"
          aria-label={editor.entry.name}
          spellcheck="false"
          bind:value={editor.content}
          disabled={editor.saving}
        ></textarea>
      </div>
      <footer class="modal-foot">
        <span class="ed-hint">{editorDirty ? tr("Modified · Ctrl/⌘+S to save") : tr("Up to date")}</span>
        <div class="foot-btns">
          <button
            type="button"
            class="m-btn"
            disabled={editor.saving}
            onclick={() => void requestCloseEditor()}
          >
            {tr("Close")}
          </button>
          <button
            type="button"
            class="m-btn primary"
            disabled={editor.saving || !editorDirty}
            onclick={() => editor && void onSaveEditor(editor)}
          >
            {editor.saving ? tr("Saving…") : tr("Save")}
          </button>
        </div>
      </footer>
    </div>
  </div>
{/if}

<style>
  .modal-backdrop {
    position: fixed;
    inset: 0;
    z-index: 900;
    background: rgba(6, 7, 10, 0.68);
    backdrop-filter: blur(2px);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 20px;
  }

  .modal-card {
    width: 440px;
    max-width: 94vw;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    border-radius: 11px;
    box-shadow: 0 22px 60px rgba(0, 0, 0, 0.45);
    overflow: hidden;
    display: flex;
    flex-direction: column;
    user-select: none;
  }

  .editor-card {
    width: 820px;
    height: min(76vh, 620px);
  }

  .modal-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 13px 16px;
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg-chrome);
  }

  .modal-head h3 {
    margin: 0;
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .x-btn {
    width: 24px;
    height: 24px;
    border-radius: 6px;
    border: none;
    background: transparent;
    color: var(--text-muted);
    font-size: 17px;
    line-height: 1;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .x-btn:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .modal-body {
    padding: 15px 16px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .confirm-text {
    margin: 0;
    font-size: 12.5px;
    color: var(--text-secondary);
    line-height: 1.5;
  }

  .confirm-text strong {
    color: var(--text-primary);
  }

  .path-box {
    padding: 8px 10px;
    border-radius: 6px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    font-family: var(--font-mono);
    font-size: 11.5px;
    color: var(--text-secondary);
    word-break: break-all;
    user-select: text;
  }

  .field-lbl {
    font-size: 12px;
    color: var(--text-secondary);
  }

  .field-lbl strong {
    color: var(--text-primary);
  }

  .m-input {
    width: 100%;
    height: 32px;
    padding: 0 10px;
    border-radius: 6px;
    background: var(--bg-app);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-family: var(--font-mono);
    font-size: 12.5px;
    outline: none;
    user-select: text;
  }

  .m-input:focus {
    border-color: var(--accent-blue);
  }

  .chmod-grid {
    display: grid;
    grid-template-columns: 74px repeat(3, 1fr);
    gap: 8px 6px;
    align-items: center;
    padding: 10px 12px;
    border-radius: 7px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
  }

  .cg-head {
    font-size: 11px;
    font-weight: 600;
    color: var(--text-muted);
    text-align: center;
  }

  .cg-role {
    font-size: 12px;
    color: var(--text-secondary);
    font-weight: 500;
  }

  .cg-cell {
    display: flex;
    justify-content: center;
    cursor: pointer;
  }

  .cg-cell input {
    accent-color: var(--accent-blue);
    width: 15px;
    height: 15px;
    cursor: pointer;
  }

  .octal-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }

  .octal-inputs {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .m-input.octal {
    width: 82px;
    text-align: center;
    letter-spacing: 0.08em;
  }

  .sym-preview {
    font-family: var(--font-mono);
    font-size: 12px;
    color: var(--text-secondary);
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    padding: 5px 10px;
    border-radius: 6px;
  }

  .props-list {
    margin: 0;
    display: grid;
    grid-template-columns: 106px minmax(0, 1fr);
    gap: 8px 12px;
    font-size: 12px;
  }

  .props-list dt {
    color: var(--text-muted);
    font-weight: 500;
  }

  .props-list dd {
    margin: 0;
    color: var(--text-primary);
    user-select: text;
  }

  .props-list dd.mono {
    font-family: var(--font-mono);
    font-size: 11.5px;
  }

  .props-list dd.break {
    word-break: break-all;
  }

  .ed-title {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .ed-pill {
    font-size: 10px;
    font-weight: 600;
    padding: 2px 6px;
    border-radius: 4px;
    background: var(--bg-elevated);
    color: var(--text-secondary);
    letter-spacing: 0.04em;
    flex-shrink: 0;
  }

  .dirty-dot {
    width: 7px;
    height: 7px;
    border-radius: 99px;
    background: var(--accent-blue);
    flex-shrink: 0;
  }

  .ed-path {
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .editor-body {
    flex: 1;
    min-height: 0;
    display: flex;
    background: var(--bg-app);
  }

  .code-editor {
    flex: 1;
    width: 100%;
    height: 100%;
    border: none;
    resize: none;
    padding: 14px 16px;
    background: var(--bg-app);
    color: var(--text-primary);
    font-family: var(--font-mono);
    font-size: 12.5px;
    line-height: 1.55;
    outline: none;
    tab-size: 2;
    user-select: text;
  }

  .modal-foot {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
    padding: 11px 16px;
    border-top: 1px solid var(--border-subtle);
    background: var(--bg-chrome);
  }

  .editor-card .modal-foot {
    justify-content: space-between;
  }

  .ed-hint {
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .foot-btns {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .m-btn {
    height: 29px;
    padding: 0 12px;
    border-radius: 6px;
    border: 1px solid var(--border-strong);
    background: var(--bg-elevated);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
  }

  .m-btn:hover:not(:disabled) {
    background: var(--bg-hover);
  }

  .m-btn.primary {
    background: var(--accent-blue);
    border-color: var(--accent-blue);
    color: #fff;
  }

  .m-btn.primary:hover:not(:disabled) {
    filter: brightness(1.08);
  }

  .m-btn.danger {
    background: color-mix(in srgb, var(--status-red) 14%, transparent);
    border-color: color-mix(in srgb, var(--status-red) 45%, transparent);
    color: var(--status-red);
  }

  .m-btn.danger:hover:not(:disabled) {
    background: color-mix(in srgb, var(--status-red) 24%, transparent);
    color: var(--status-red);
  }

  .m-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }
</style>
