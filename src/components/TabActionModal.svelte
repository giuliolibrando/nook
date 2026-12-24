<script lang="ts">
  import { rich, tr } from "../lib/i18n.svelte";
  import { listTerminalThemes } from "../lib/api";
  import { store } from "../lib/stores.svelte";

  const GROUP_COLORS = [
    { get name() { return tr("Blue"); }, value: "#2f6df6" },
    { get name() { return tr("Orange"); }, value: "#ff5200" },
    { get name() { return tr("Green"); }, value: "#38d399" },
    { get name() { return tr("Amber"); }, value: "#f5b942" },
    { get name() { return tr("Purple"); }, value: "#a855f7" },
    { get name() { return tr("Red"); }, value: "#f15c5c" },
  ];

  const modal = $derived(store.tabActionModal);
  // The live tab, as `modal.tab` stays as it was when the dialog opened.
  const tab = $derived(modal ? (store.findTab(modal.tab.id) ?? modal.tab) : null);

  const shareMode = $derived(tab ? store.shareModeOf(tab) : "none");

  let renameTitle = $state("");
  let groupName = $state("");
  let groupColor = $state("#2f6df6");
  let themes = $state<string[]>(["Follow System", "Dark", "Light"]);
  let selectedTheme = $state("Follow System");

  const sharedTabs = $derived(
    store.sessionTabs().filter((t) => t.shareMode && t.shareMode !== "none"),
  );

  $effect(() => {
    if (!modal) return;
    if (modal.kind === "rename_tab") {
      renameTitle = modal.tab.title;
    } else if (modal.kind === "set_group") {
      groupName = modal.tab.tabGroup?.name ?? "";
      groupColor = modal.tab.tabGroup?.color ?? "#2f6df6";
    } else if (modal.kind === "terminal_theme") {
      selectedTheme = store.settings.terminal_color_theme || "Follow System";
      void listTerminalThemes().then((list) => {
        if (list.length > 0) themes = list;
      });
    }
  });

  function close(): void {
    store.tabActionModal = null;
  }

  function handleKeydown(e: KeyboardEvent): void {
    if (e.key === "Escape" && modal) {
      e.preventDefault();
      close();
    }
  }

  function submitRename(e: Event): void {
    e.preventDefault();
    if (!tab || !renameTitle.trim()) return;
    store.renameTab(tab.id, renameTitle);
    close();
  }

  function submitGroup(e: Event): void {
    e.preventDefault();
    if (!tab) return;
    const name = groupName.trim();
    if (!name) {
      store.setTabGroup(tab.id, null);
    } else {
      store.setTabGroup(tab.id, { name, color: groupColor });
    }
    close();
  }

  async function applyTheme(e: Event): Promise<void> {
    e.preventDefault();
    await store.persistSettings({
      ...store.settings,
      terminal_color_theme: selectedTheme,
    });
    close();
  }
</script>

<svelte:window onkeydown={handleKeydown} />

{#if modal && tab}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="backdrop" onclick={close}>
    <div class="dialog" onclick={(e) => e.stopPropagation()}>
      {#if modal.kind === "rename_tab"}
        <header class="dlg-head">
          <h3>{tr("Rename Tab")}</h3>
          <button type="button" class="x-btn" onclick={close}>×</button>
        </header>
        <form onsubmit={submitRename} class="dlg-body">
          <label class="fld">
            <span>{tr("Tab label (current session only)")}</span>
            <input type="text" bind:value={renameTitle} required />
          </label>
          <footer class="dlg-foot">
            <button type="button" class="btn-sec" onclick={close}>{tr("Cancel")}</button>
            <button type="submit" class="btn-pri" disabled={!renameTitle.trim()}>{tr("Rename")}</button>
          </footer>
        </form>
      {:else if modal.kind === "set_group"}
        <header class="dlg-head">
          <h3>{tr("Set Tab Group — {title}", { title: tab.title })}</h3>
          <button type="button" class="x-btn" onclick={close}>×</button>
        </header>
        <form onsubmit={submitGroup} class="dlg-body">
          <label class="fld">
            <span>{tr("Group label")}</span>
            <input type="text" bind:value={groupName} placeholder={tr("e.g. Production, Staging")} />
          </label>
          <div class="fld">
            <span>{tr("Accent color")}</span>
            <div class="swatch-row">
              {#each GROUP_COLORS as c (c.value)}
                <button
                  type="button"
                  class={["swatch", groupColor === c.value && "selected"]}
                  style="background: {c.value}"
                  title={c.name}
                  aria-label={c.name}
                  onclick={() => (groupColor = c.value)}
                ></button>
              {/each}
            </div>
          </div>
          <footer class="dlg-foot">
            {#if tab.tabGroup}
              <button
                type="button"
                class="btn-sec"
                onclick={() => {
                  store.setTabGroup(tab.id, null);
                  close();
                }}
              >
                {tr("Clear Group")}
              </button>
            {/if}
            <button type="button" class="btn-sec" onclick={close}>{tr("Cancel")}</button>
            <button type="submit" class="btn-pri">{tr("Apply")}</button>
          </footer>
        </form>
      {:else if modal.kind === "share_ai"}
        <header class="dlg-head">
          <h3>{tr("Share with AI Assistant — {title}", { title: tab.title })}</h3>
          <button type="button" class="x-btn" onclick={close}>×</button>
        </header>
        <div class="dlg-body">
          <p class="hint">
            {#each rich("Allow an MCP-enabled AI assistant (via <1>rustconn-cli mcp --allow-terminals</1>) to inspect or interact with this terminal session.") as part}{#if part.tag === 1}<code>{part.text}</code>{:else}{part.text}{/if}{/each}
          </p>
          <div class="share-choices">
            <button
              type="button"
              class={["choice-btn", shareMode === "read_only" && "active"]}
              onclick={() => store.setTabShareMode(tab.id, "read_only")}
            >
              <strong>{tr("Read-Only")}</strong>
              <span>{tr("Assistant can read terminal output, cannot type commands")}</span>
            </button>
            <button
              type="button"
              class={["choice-btn", shareMode === "read_write" && "active"]}
              onclick={() => store.setTabShareMode(tab.id, "read_write")}
            >
              <strong>{tr("Read & Write")}</strong>
              <span>{tr("Assistant can read output and send input to this terminal")}</span>
            </button>
          </div>
          <div class="cmd-box">
            <code>{tr("rustconn-cli mcp --allow-terminals")}</code>
            <button
              type="button"
              class="btn-sec"
              onclick={() => void store.copyText(tr("MCP command"), "rustconn-cli mcp --allow-terminals")}
            >
              {tr("Copy")}
            </button>
          </div>
          <footer class="dlg-foot">
            {#if shareMode !== "none"}
              <button
                type="button"
                class="btn-sec"
                onclick={() => store.setTabShareMode(tab.id, "none")}
              >
                {tr("Stop Sharing")}
              </button>
            {/if}
            <button type="button" class="btn-pri" onclick={close}>{tr("Done")}</button>
          </footer>
        </div>
      {:else if modal.kind === "manage_access"}
        <header class="dlg-head">
          <h3>{tr("Manage Shared Sessions")}</h3>
          <button type="button" class="x-btn" onclick={close}>×</button>
        </header>
        <div class="dlg-body">
          {#if sharedTabs.length === 0}
            <div class="empty-msg">{tr("No sessions are currently shared.")}</div>
          {:else}
            {#each sharedTabs as st (st.id)}
              <div class="access-row">
                <div>
                  <strong>{st.title}</strong>
                  <span>
                    {st.shareMode === "read_write" ? tr("Read-Write") : tr("Read-Only")}{#if store.workspaceOf(st.id)}
                      · {store.workspaceOf(st.id)?.title}{/if}
                  </span>
                </div>
                <button
                  type="button"
                  class="btn-sec"
                  onclick={() => store.setTabShareMode(st.id, "none")}
                >
                  {tr("Revoke")}
                </button>
              </div>
            {/each}
          {/if}
          <footer class="dlg-foot">
            <button type="button" class="btn-pri" onclick={close}>{tr("Close")}</button>
          </footer>
        </div>
      {:else if modal.kind === "terminal_theme"}
        <header class="dlg-head">
          <h3>{tr("Terminal Theme")}</h3>
          <button type="button" class="x-btn" onclick={close}>×</button>
        </header>
        <form onsubmit={(e) => void applyTheme(e)} class="dlg-body">
          <label class="fld">
            <span>{tr("Color theme")}</span>
            <select bind:value={selectedTheme}>
              {#each themes as theme (theme)}
                <option value={theme}>{tr(theme)}</option>
              {/each}
            </select>
          </label>
          <footer class="dlg-foot">
            <button type="button" class="btn-sec" onclick={close}>{tr("Cancel")}</button>
            <button type="submit" class="btn-pri">{tr("Apply Theme")}</button>
          </footer>
        </form>
      {/if}
    </div>
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 115;
    background: rgba(0, 0, 0, 0.58);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 20px;
  }

  .dialog {
    width: 100%;
    max-width: 440px;
    border-radius: 12px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    box-shadow: 0 24px 60px rgba(0, 0, 0, 0.65);
    overflow: hidden;
  }

  .dlg-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 14px 16px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .dlg-head h3 {
    margin: 0;
    font-size: 14.5px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .x-btn {
    width: 24px;
    height: 24px;
    border-radius: 6px;
    color: var(--text-muted);
    font-size: 16px;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .x-btn:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .dlg-body {
    padding: 16px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .hint {
    margin: 0;
    font-size: 12px;
    color: var(--text-secondary);
    line-height: 1.45;
  }

  .hint code,
  .cmd-box code {
    font-family: var(--font-mono);
    font-size: 11.5px;
    background: var(--bg-app);
    padding: 2px 6px;
    border-radius: 4px;
  }

  .fld {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .fld span {
    font-size: 12px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .fld input,
  .fld select {
    height: 33px;
    padding: 0 10px;
    border-radius: 7px;
    background: var(--bg-app);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 12.5px;
    outline: none;
  }

  .fld input:focus,
  .fld select:focus {
    border-color: var(--accent-blue);
  }

  .swatch-row {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .swatch {
    width: 24px;
    height: 24px;
    border-radius: 50%;
    border: 2px solid transparent;
    transition: transform 110ms ease;
  }

  .swatch.selected {
    border-color: #ffffff;
    transform: scale(1.12);
  }

  .share-choices {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .choice-btn {
    padding: 10px 12px;
    border-radius: 8px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    text-align: left;
  }

  .choice-btn.active {
    border-color: var(--accent-blue);
    background: rgba(47, 109, 246, 0.12);
  }

  .choice-btn strong {
    display: block;
    font-size: 12.5px;
    color: var(--text-primary);
  }

  .choice-btn span {
    display: block;
    font-size: 11.5px;
    color: var(--text-muted);
    margin-top: 2px;
  }

  .cmd-box {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 8px 10px;
    border-radius: 8px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
  }

  .access-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 9px 11px;
    border-radius: 8px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
  }

  .access-row strong {
    display: block;
    font-size: 12.5px;
    color: var(--text-primary);
  }

  .access-row span {
    display: block;
    font-size: 11px;
    color: var(--text-muted);
  }

  .empty-msg {
    padding: 16px;
    text-align: center;
    font-size: 12.5px;
    color: var(--text-muted);
    background: var(--bg-app);
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
  }

  .dlg-foot {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 4px;
  }

  .btn-sec {
    height: 30px;
    padding: 0 12px;
    border-radius: 7px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 500;
  }

  .btn-pri {
    height: 30px;
    padding: 0 14px;
    border-radius: 7px;
    background: var(--accent-blue);
    color: #ffffff;
    font-size: 12.5px;
    font-weight: 500;
  }

  .btn-pri:hover:not(:disabled) {
    background: var(--accent-blue-hover);
  }
</style>
