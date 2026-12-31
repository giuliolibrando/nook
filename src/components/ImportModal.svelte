<script lang="ts">
  import { searchable } from "../lib/searchText";
  import { tick } from "svelte";
  import { dialogs } from "../lib/dialogs.svelte";
  import { tr, trBackend, trn } from "../lib/i18n.svelte";
  import { listImportSources, pickImportFile } from "../lib/api";
  import { store } from "../lib/stores.svelte";
  import { whenText } from "../lib/automaticCommands";
  import { visibleText } from "../lib/visibleText";
  import { protocolLabel } from "../lib/protocol";
  import type { ImportAppliedDto, ImportedCommands, ImportKey, SourcePreviewDto, ImportSourceDto, PlannedChange, PlannedConnection } from "../lib/types";
  import { modalFocus } from "../lib/modalFocus";

  let sources = $state<ImportSourceDto[]>([]);
  let loading = $state(false);
  let busy = $state(false);
  let query = $state("");
  let selectedId = $state<string>("rustconn_native");
  let manualPathOpen = $state(false);
  let manualPath = $state("");
  let searchEl = $state<HTMLInputElement | null>(null);
  /** The encrypted file that waits for its passphrase. */
  let locked = $state<string | null>(null);
  let passphrase = $state("");
  /** The file whose commands wait for the user to allow them. */
  let asked = $state<{ path: string | null; commands: ImportedCommands[] } | null>(null);
  /** Shown instead of the sources when an import left something out. */
  let report = $state<ImportAppliedDto | null>(null);
  /** What the source has, for the user to choose from. */
  let plan = $state<{ path: string | null; preview: SourcePreviewDto } | null>(null);
  let leftOut = $state<string[]>([]);
  /** Those already here that get the settings of the source. */
  let toUpdate = $state<string[]>([]);
  let planQuery = $state("");

  const idOf = (key: ImportKey): string => JSON.stringify([key.name, key.host, key.port, key.protocol, key.folder, key.nth]);
  const importable = $derived((plan?.preview.connections ?? []).filter((c) => !c.existing && !c.refused));
  const chosen = $derived(importable.filter((c) => !leftOut.includes(idOf(c.key))).map((c) => c.key));
  const canUpdate = (item: PlannedConnection): boolean => Boolean(item.changes?.length);
  const updatable = $derived((plan?.preview.connections ?? []).filter(canUpdate));
  const updates = $derived(updatable.filter((c) => toUpdate.includes(idOf(c.key))).map((c) => c.key));
  /** Folders come without connections only when there are none to choose. */
  const onlyFolders = $derived(importable.length === 0 && (plan?.preview.new_folders ?? 0) > 0);
  const shownPlan = $derived.by(() => {
    const q = searchable(planQuery.trim());
    return (plan?.preview.connections ?? []).filter((c) =>
      [c.key.name, c.key.host, c.key.folder, c.key.protocol].some((text) => searchable(text).includes(q)),
    );
  });
  const shownUpdatable = $derived(shownPlan.filter(canUpdate).map((c) => idOf(c.key)));
  const shownImportable = $derived(shownPlan.filter((c) => !c.existing && !c.refused).map((c) => idOf(c.key)));
  const allShownChosen = $derived(shownImportable.every((id) => !leftOut.includes(id)));

  function plannedAddress({ key, username }: PlannedConnection): string {
    const host = key.host.includes(":") ? `[${key.host}]` : key.host;
    return `${username ? `${username}@` : ""}${host}${key.port ? `:${key.port}` : ""}`;
  }

  function choose(ids: string[], on: boolean): void {
    const others = leftOut.filter((id) => !ids.includes(id));
    leftOut = on ? others : [...others, ...ids];
  }

  function chooseUpdate(ids: string[], on: boolean): void {
    const others = toUpdate.filter((id) => !ids.includes(id));
    toUpdate = on ? [...others, ...ids] : others;
  }

  /** A value of a setting, which comes as JSON. */
  function valueText(json: string | null): string {
    if (json === null) return tr("(None)");
    const value: unknown = JSON.parse(json);
    if (typeof value === "boolean") return value ? tr("On") : tr("Off");
    if (Array.isArray(value) && value.every((v) => typeof v === "string")) return visibleText(value.join(", ") || tr("(None)"));
    return visibleText(typeof value === "string" ? value : json);
  }

  function changeText({ field, before, after }: PlannedChange): string {
    if (before === after) return tr("(changed, not shown)");
    if (field === "auth_method") return `${authText(before)} → ${authText(after)}`;
    return `${valueText(before)} → ${valueText(after)}`;
  }

  function authText(json: string | null): string {
    const known: Record<string, string> = { '"password"': tr("Password"), '"public_key"': tr("Public Key") };
    return known[json ?? ""] ?? valueText(json);
  }

  const fieldName = (field: string): string =>
    ({
      description: tr("Description"),
      tags: tr("Tags"),
      key_path: tr("SSH key file"),
      jump_host_id: tr("Jump Host"),
      auth_method: tr("Authentication"),
      agent_forwarding: tr("Agent Forwarding"),
      x11_forwarding: tr("X11 Forwarding"),
      compression: tr("Compression"),
      use_control_master: tr("Connection Multiplexing"),
      startup_command: tr("Startup Command"),
      proxy_jump: tr("ProxyJump"),
      proxy_command: tr("ProxyCommand"),
      port_forwards: tr("Port Forwarding"),
      keep_alive_interval: tr("Keep-Alive Interval"),
      keep_alive_count_max: tr("Keep-Alive Count"),
      custom_options: tr("Options"),
    })[field] ?? field.replaceAll("_", " ");

  const reportCounts = $derived<[string, number][]>(
    report
      ? [
          [tr("Connections imported"), report.imported_count],
          [tr("Connections updated"), report.updated_count ?? 0],
          [tr("Already here"), report.skipped_duplicates],
          [tr("Entries skipped"), report.skipped_entries],
          [tr("Passwords not imported"), report.passwords_not_imported],
          [tr("Warnings"), report.warning_count],
          [tr("Errors"), report.error_count],
        ]
      : [],
  );

  const filteredSources = $derived.by(() => {
    const q = searchable(query.trim());
    if (!q) return sources;
    return sources.filter(
      (s) =>
        searchable(s.name).includes(q) ||
        searchable(s.description).includes(q) ||
        s.extensions.some((ext) => ext.includes(q)),
    );
  });

  const selectedSource = $derived(
    filteredSources.find((s) => s.id === selectedId) ?? filteredSources[0] ?? null,
  );

  $effect(() => {
    if (!store.importModalOpen) return;
    query = "";
    manualPathOpen = false;
    manualPath = "";
    report = null;
    locked = null;
    asked = null;
    plan = null;
    passphrase = "";
    loading = true;
    void listImportSources()
      .then((list) => {
        sources = list;
        if (list.length > 0 && !list.some((s) => s.id === selectedId)) {
          selectedId = list[0].id;
        }
      })
      .catch((err) => {
        store.showToast(err instanceof Error ? err.message : String(err), "error");
      })
      .finally(() => {
        loading = false;
        requestAnimationFrame(() => searchEl?.focus());
      });
  });

  function close(): void {
    store.importModalOpen = false;
  }

  /** Closes, but asks first when a choice would be lost. */
  async function leave(): Promise<void> {
    if (busy || dialogs.current) return;
    if (plan && leftOut.length + toUpdate.length > 0) {
      const sure = await dialogs.confirm({
        title: tr("Close without importing?"),
        message: tr("What you chose will be lost."),
        confirmLabel: tr("Close"),
        danger: true,
      });
      if (!sure) return;
    }
    close();
  }

  function goBack(): void {
    plan = null;
    locked = null;
    passphrase = "";
    void tick().then(() => searchEl?.focus());
  }

  async function executeSelected(): Promise<void> {
    const src = selectedSource;
    if (!src || busy || (locked && !passphrase)) return;
    if (!src.available) {
      store.showToast(tr("{name} was not detected automatically on this system", { name: trBackend(src.name) }), "error");
      return;
    }

    busy = true;
    try {
      let chosenPath: string | null = null;
      if (src.requires_file) {
        if (asked ?? plan) {
          chosenPath = (asked ?? plan)!.path;
        } else if (locked) {
          chosenPath = locked;
        } else if (manualPathOpen && manualPath.trim()) {
          chosenPath = manualPath.trim();
        } else {
          chosenPath = await pickImportFile(tr("Import from {name}", { name: trBackend(src.name) }), src.extensions);
          if (!chosenPath) {
            busy = false;
            return;
          }
        }
      }

      const done = await store.runConnectionImport(src.id, src.name, chosenPath, locked ? passphrase : null, plan ? [...chosen, ...updates] : null, asked?.commands);
      if (done === "needs_passphrase") {
        locked = chosenPath;
      } else if (done?.preview) {
        plan = { path: chosenPath, preview: done.preview };
        leftOut = [];
        toUpdate = [];
        planQuery = "";
      } else if (done && done.waiting.length > 0) {
        asked = { path: chosenPath, commands: done.waiting };
      } else if (done && (done.passwords_not_imported > 0 || done.issues.length > 0)) {
        report = done;
        asked = null;
      } else if (done) {
        close();
      }
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    } finally {
      busy = false;
    }
  }

  function handleKeydown(e: KeyboardEvent): void {
    if (!store.importModalOpen) return;
    if (dialogs.current) return;
    if (e.key === "Escape") {
      e.preventDefault();
      void leave();
      return;
    }
    if (report || locked || asked || plan || filteredSources.length === 0) return;
    // Enter on a button presses that button, unless it is a source to import from.
    if (e.key === "Enter" && e.target instanceof HTMLButtonElement && !e.target.dataset.source) return;

    const currentIdx = Math.max(
      0,
      filteredSources.findIndex((s) => s.id === selectedSource?.id),
    );
    if (e.key === "ArrowDown") {
      e.preventDefault();
      selectedId = filteredSources[(currentIdx + 1) % filteredSources.length].id;
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      selectedId =
        filteredSources[(currentIdx - 1 + filteredSources.length) % filteredSources.length].id;
    } else if (e.key === "Enter" && !manualPathOpen) {
      e.preventDefault();
      void executeSelected();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

{#if store.importModalOpen}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    {@attach modalFocus}
    class="imp-backdrop"
    onclick={(e) => {
      if (e.target === e.currentTarget) void leave();
    }}
  >
    <div class="imp-modal" role="dialog" aria-modal="true" aria-labelledby="import-title" tabindex="-1" onclick={(e) => e.stopPropagation()}>
      <header class="imp-header">
        <div>
          <h2 id="import-title">{report ? tr("Import Result") : asked ? tr("Allow These Commands?") : plan ? tr("Choose What to Import") : tr("Import Connections")}</h2>
          <p>
            {report
              ? tr("Some of the data in the source was not imported or needs attention")
              : asked || plan
                ? tr("Nothing has been imported yet")
                : tr("Choose the source from which to import connections")}
          </p>
        </div>
        <button type="button" class="imp-x" aria-label={tr("Close")} onclick={() => void leave()}>×</button>
      </header>

      {#if report}
        <div class="imp-body" role="status">
          <dl class="report-counts">
            {#each reportCounts as [label, count] (label)}
              <div>
                <dt>{label}</dt>
                <dd>{count}</dd>
              </div>
            {/each}
          </dl>
          {#if report.passwords_not_imported > 0}
            <p class="report-note">
              {tr("Passwords in the source are not stored. These connections ask for the password; to save one, edit the connection and enter it.")}
            </p>
          {/if}
          {#if report.issues.length > 0}
            <div class="section-caption">{tr("Details")}</div>
            <ul class="report-issues">
              {#each report.issues as issue, index (index)}
                <li>{trBackend(issue)}</li>
              {/each}
            </ul>
          {/if}
        </div>
        <footer class="imp-footer">
          <div class="foot-left"></div>
          <div class="foot-right">
            <button type="button" class="btn-import" onclick={close}>{tr("Done")}</button>
          </div>
        </footer>
      {:else if asked}
        <div class="imp-body">
          <p class="report-note" role="alert">
            {tr("This file has connections or folders that run commands by themselves. Import it only if you know who made it and what these do.")}
          </p>
          <ul class="report-issues">
            {#each asked.commands as item, index (index)}
              <li>
                <strong>{item.name}</strong>
                {#each item.commands as command}
                  <span>{whenText(command.when)}</span>
                  <pre>{visibleText(command.command)}</pre>
                {/each}
              </li>
            {/each}
          </ul>
        </div>
        <footer class="imp-footer">
          <div class="foot-left"></div>
          <div class="foot-right">
            <button type="button" class="btn-cancel" onclick={close}>{tr("Cancel")}</button>
            <button type="button" class="btn-import" disabled={busy} onclick={() => void executeSelected()}>
              {busy ? tr("Importing…") : tr("Allow and Import")}
            </button>
          </div>
        </footer>
      {:else if plan}
        <div class="search-wrap plain">
          <input type="text" placeholder={tr("Filter…")} aria-label={tr("Filter…")} bind:value={planQuery} {@attach (el) => el.focus()} />
        </div>
        <div class="imp-body">
          {#if plan.preview.connections.length === 0}
            <div class="empty-msg">{tr("There are no connections in this source")}</div>
          {:else}
            <label class="plan-row plan-all">
              <input
                type="checkbox"
                disabled={shownImportable.length === 0}
                checked={shownImportable.length > 0 && allShownChosen}
                onchange={(e) => choose(shownImportable, e.currentTarget.checked)}
              />
              <span class="plan-text">{planQuery.trim() ? tr("Choose all those shown") : tr("Choose all")}</span>
              <span>{trn(chosen.length, "{n} connection chosen", "{n} connections chosen")}</span>
            </label>
            {#if updatable.length > 0}
              <label class="plan-row plan-all">
                <input
                  type="checkbox"
                  disabled={shownUpdatable.length === 0}
                  checked={shownUpdatable.length > 0 && shownUpdatable.every((id) => toUpdate.includes(id))}
                  onchange={(e) => chooseUpdate(shownUpdatable, e.currentTarget.checked)}
                />
                <span class="plan-text">
                  {tr("Update those already here")}
                  <small class="plan-note">{tr("They get the settings below. Logins, passwords and addresses stay as they are, and a copy of the connections is saved first.")}</small>
                </span>
                <span>{trn(updates.length, "{n} to update", "{n} to update")}</span>
              </label>
            {/if}
            {#if shownPlan.length === 0}<div class="empty-msg">{tr("No results")}</div>{/if}
            {#each shownPlan as item, index (index)}
              <label class={["plan-row", ((item.existing && !canUpdate(item)) || item.refused) && "off"]}>
                <input
                  type="checkbox"
                  disabled={Boolean((item.existing && !canUpdate(item)) || item.refused)}
                  checked={canUpdate(item) ? toUpdate.includes(idOf(item.key)) : !item.existing && !item.refused && !leftOut.includes(idOf(item.key))}
                  onchange={(e) => (canUpdate(item) ? chooseUpdate : choose)([idOf(item.key)], e.currentTarget.checked)}
                />
                <span class="plan-text">
                  <strong title={visibleText(item.key.name)}>{visibleText(item.key.name)}</strong>
                  <small>
                    {protocolLabel(item.key.protocol)} · {visibleText(plannedAddress(item))}{item.key.folder && !item.existing ? ` · ${visibleText(item.key.folder)}` : ""}{item.via ? ` · ${tr("through {host}", { host: visibleText(item.via) })}` : ""}
                  </small>
                  {#each item.changes ?? [] as change (change.field)}
                    <small class="plan-note">{fieldName(change.field)}: {changeText(change)}</small>
                  {/each}
                  {#if item.existing && item.kept}<small class="plan-note">{trBackend(item.kept)}</small>{/if}
                  {#if item.refused}<small class="problem">{trBackend(item.refused)}</small>{/if}
                </span>
                {#if item.existing}
                  <span class="plan-why" title={item.existing}>{tr("Already here")}</span>
                {:else if item.refused}
                  <span class="plan-why problem">{tr("Not valid")}</span>
                {/if}
              </label>
            {/each}
          {/if}
          {#if plan.preview.issues.length > 0}
            <div class="section-caption plan-issues">{tr("Not in this list")}</div>
            <ul class="report-issues">
              {#each plan.preview.issues as issue, index (index)}
                <li>{trBackend(issue)}</li>
              {/each}
            </ul>
          {/if}
        </div>
        <footer class="imp-footer">
          <div class="foot-left"></div>
          <div class="foot-right">
            <button type="button" class="btn-cancel" onclick={goBack}>{tr("Back")}</button>
            <button
              type="button"
              class="btn-import"
              disabled={busy || (chosen.length === 0 && updates.length === 0 && !onlyFolders)}
              onclick={() => void executeSelected()}
            >
              {busy
                ? tr("Importing…")
                : updates.length > 0
                  ? chosen.length > 0
                    ? tr("Import and Update")
                    : trn(updates.length, "Update {n} Connection", "Update {n} Connections")
                : onlyFolders
                  ? tr("Import the Folders")
                  : trn(chosen.length, "Import {n} Connection", "Import {n} Connections")}
            </button>
          </div>
        </footer>
      {:else if locked}
        <form
          class="imp-body"
          onsubmit={(e) => {
            e.preventDefault();
            void executeSelected();
          }}
        >
          <p class="report-note">
            {tr("This file is encrypted. Enter the passphrase chosen when it was exported; its passwords go to your vault.")}
          </p>
          <div class="manual-row">
            <!-- svelte-ignore a11y_autofocus -->
            <input type="password" autofocus autocomplete="off" aria-label={tr("Passphrase")} bind:value={passphrase} />
          </div>
        </form>
        <footer class="imp-footer">
          <div class="foot-left"></div>
          <div class="foot-right">
            <button type="button" class="btn-cancel" onclick={close}>{tr("Cancel")}</button>
            <button
              type="button"
              class="btn-import"
              disabled={busy || !passphrase}
              onclick={() => void executeSelected()}
            >
              {busy ? tr("Importing…") : tr("Import Now")}
            </button>
          </div>
        </footer>
      {:else}
        <div class="search-wrap">
          <svg class="search-ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.45">
            <circle cx="7.2" cy="7.2" r="4.6" />
            <path d="m10.7 10.7 3 3" stroke-linecap="round" />
          </svg>
          <input
            bind:this={searchEl}
            type="text"
            placeholder={tr("Search import sources...")}
            bind:value={query}
            aria-label={tr("Search import sources")}
          />
          {#if query}
            <button
              type="button"
              class="clear-btn"
              aria-label={tr("Clear search")}
              onclick={() => {
                query = "";
                searchEl?.focus();
              }}
            >
              ×
            </button>
          {/if}
        </div>

        <div class="imp-body">
          <div class="section-caption">{tr("Select Import Source")}</div>

          {#if loading}
            <div class="empty-msg">{tr("Scanning available import sources…")}</div>
          {:else if filteredSources.length === 0}
            <div class="empty-msg">{tr("No import sources match \"{query}\"", { query })}</div>
          {:else}
            <div class="source-list">
              {#each filteredSources as src (src.id)}
                <button
                  type="button"
                  data-source={src.id}
                  class={[
                    "source-card",
                    selectedSource?.id === src.id && "selected",
                    !src.available && "unavailable",
                  ]}
                  onclick={() => (selectedId = src.id)}
                  ondblclick={() => {
                    selectedId = src.id;
                    void executeSelected();
                  }}
                >
                  <span class="src-ico" aria-hidden="true">
                    {#if src.icon === "code-file"}
                      <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.4">
                        <path d="M4.2 2.5h6.2l3.4 3.4v9.6H4.2v-13Z" stroke-linejoin="round" />
                        <path d="m7.3 9.2-1.4 1.4 1.4 1.4M10.7 9.2l1.4 1.4-1.4 1.4" stroke-linecap="round" stroke-linejoin="round" />
                      </svg>
                    {:else if src.icon === "terminal"}
                      <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.4">
                        <rect x="2.2" y="3" width="13.6" height="12" rx="2" />
                        <path d="m5.5 7.4 2.4 1.9-2.4 1.9M9.2 11.2h3.2" stroke-linecap="round" stroke-linejoin="round" />
                      </svg>
                    {:else if src.icon === "table"}
                      <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.4">
                        <rect x="2.4" y="3" width="13.2" height="12" rx="1.8" />
                        <path d="M2.4 7.2h13.2M2.4 11.2h13.2M7.2 7.2V15" />
                      </svg>
                    {:else if src.icon === "desktop"}
                      <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.4">
                        <rect x="2.2" y="3" width="13.6" height="9.4" rx="1.6" />
                        <path d="M6.2 15h5.6M9 12.4V15" stroke-linecap="round" />
                      </svg>
                    {:else}
                      <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.4">
                        <path d="M4.2 2.5h6.2l3.4 3.4v9.6H4.2v-13Z" stroke-linejoin="round" />
                        <path d="M6.5 9h5M6.5 11.8h3.5" stroke-linecap="round" />
                      </svg>
                    {/if}
                  </span>

                  <span class="src-meta">
                    <strong>{trBackend(src.name)}</strong>
                    <span>{trBackend(src.description)}</span>
                  </span>

                  <span class={["src-badge", src.available ? "available" : "missing"]}>
                    {src.available ? tr("Available") : tr("Not Found")}
                  </span>
                </button>
              {/each}
            </div>
          {/if}

          {#if manualPathOpen && selectedSource?.requires_file}
            <div class="manual-row">
              <input
                type="text"
                placeholder={tr("/path/to/export-file…")}
                bind:value={manualPath}
                {@attach (el) => {
                  el.scrollIntoView?.({ block: "nearest" });
                  el.focus();
                }}
                onkeydown={(e) => {
                  if (e.key === "Enter") {
                    e.preventDefault();
                    void executeSelected();
                  }
                }}
              />
            </div>
          {/if}
        </div>

        <footer class="imp-footer">
          <div class="foot-left">
            {#if selectedSource?.requires_file}
              <button
                type="button"
                class="path-toggle"
                onclick={() => (manualPathOpen = !manualPathOpen)}
              >
                {manualPathOpen ? tr("Use OS file dialog") : tr("Enter path manually…")}
              </button>
            {/if}
          </div>

          <div class="foot-right">
            <button type="button" class="btn-cancel" onclick={close}>{tr("Cancel")}</button>
            <button
              type="button"
              class="btn-import"
              disabled={busy || !selectedSource || !selectedSource.available}
              onclick={() => void executeSelected()}
            >
              {#if busy}
                {tr("Importing…")}
              {:else if selectedSource?.requires_file}
                {tr("Import File…")}
              {:else}
                {tr("Import Now")}
              {/if}
            </button>
          </div>
        </footer>
      {/if}
    </div>
  </div>
{/if}

<style>
  .imp-backdrop {
    position: fixed;
    inset: 0;
    z-index: 120;
    background: rgba(0, 0, 0, 0.62);
    backdrop-filter: blur(4px);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 20px;
  }

  .imp-modal {
    width: 100%;
    max-width: 590px;
    max-height: min(86vh, 660px);
    border-radius: 13px;
    background: var(--bg-sidebar);
    border: 1px solid var(--border-strong);
    box-shadow:
      0 26px 70px rgba(0, 0, 0, 0.72),
      0 2px 10px rgba(0, 0, 0, 0.4);
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .imp-header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
    padding: 18px 20px 12px;
    flex-shrink: 0;
  }

  .imp-header h2 {
    margin: 0;
    font-size: 17px;
    font-weight: 600;
    letter-spacing: -0.015em;
    color: var(--text-primary);
  }

  .imp-header p {
    margin: 3px 0 0;
    font-size: 12.5px;
    color: var(--text-muted);
  }

  .imp-x {
    width: 26px;
    height: 26px;
    border-radius: 6px;
    color: var(--text-muted);
    font-size: 18px;
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .imp-x:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .search-wrap {
    position: relative;
    margin: 0 20px 14px;
    display: flex;
    align-items: center;
    flex-shrink: 0;
  }

  .search-ico {
    position: absolute;
    left: 11px;
    width: 14px;
    height: 14px;
    color: var(--text-muted);
    pointer-events: none;
  }

  .search-wrap input {
    width: 100%;
    height: 34px;
    padding: 0 30px 0 33px;
    border-radius: 8px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 13px;
    outline: none;
    transition: border-color 120ms ease;
  }

  .search-wrap input::placeholder {
    color: var(--text-muted);
  }

  .search-wrap input:focus {
    border-color: var(--accent-blue);
  }

  .clear-btn {
    position: absolute;
    right: 8px;
    width: 18px;
    height: 18px;
    border-radius: 4px;
    color: var(--text-muted);
    font-size: 14px;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .clear-btn:hover {
    color: var(--text-primary);
    background: var(--bg-hover);
  }

  .imp-body {
    flex: 1;
    overflow-y: auto;
    padding: 2px 20px 16px;
    min-height: 0;
  }

  .report-counts {
    margin: 0 0 14px;
    font-size: 13px;
  }

  .report-counts div {
    display: flex;
    justify-content: space-between;
    padding: 6px 0;
    border-bottom: 1px solid var(--border-subtle);
  }

  .report-counts dt {
    color: var(--text-secondary);
  }

  .report-counts dd {
    margin: 0;
    color: var(--text-primary);
  }

  .plan-row {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 6px 2px;
    border-bottom: 1px solid var(--border-subtle);
    font-size: 12.5px;
    color: var(--text-primary);
    content-visibility: auto;
    contain-intrinsic-size: auto 44px;
  }

  .plan-all {
    position: sticky;
    top: 0;
    z-index: 1;
    background: var(--bg-sidebar);
    color: var(--text-secondary);
  }

  .plan-row.off .plan-text {
    opacity: 0.55;
  }

  .plan-text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .plan-text strong,
  .plan-text small {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .plan-text strong {
    font-weight: 500;
  }

  .plan-text small,
  .plan-why {
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .plan-why {
    flex-shrink: 0;
  }

  .plan-text small.plan-note,
  .plan-text small.problem {
    white-space: normal;
    overflow-wrap: anywhere;
  }

  .search-wrap.plain input {
    padding-left: 12px;
  }

  .plan-text small.problem,
  .plan-why.problem {
    color: var(--status-red);
  }

  .plan-issues {
    margin-top: 16px;
  }

  .report-note,
  .report-issues {
    margin: 0 0 14px;
    font-size: 12.5px;
    line-height: 1.5;
    color: var(--text-secondary);
  }

  .report-issues {
    padding-left: 18px;
    overflow-wrap: anywhere;
    user-select: text;
  }

  .section-caption {
    font-size: 12px;
    font-weight: 500;
    color: var(--text-secondary);
    margin-bottom: 10px;
  }

  .source-list {
    display: flex;
    flex-direction: column;
    border-radius: 10px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    overflow: hidden;
  }

  .source-card {
    position: relative;
    width: 100%;
    display: flex;
    align-items: center;
    gap: 13px;
    padding: 13px 16px;
    background: transparent;
    border: none;
    border-top: 1px solid var(--border-subtle);
    text-align: left;
    transition: background-color 110ms ease;
  }

  .source-card:first-child {
    border-top: none;
  }

  .source-card:hover {
    background: var(--bg-hover);
  }

  .source-card.selected {
    background: rgba(47, 109, 246, 0.14);
  }

  .source-card.selected::before {
    content: "";
    position: absolute;
    left: 0;
    top: 0;
    bottom: 0;
    width: 3px;
    background: var(--accent-blue);
  }

  .source-card.unavailable {
    opacity: 0.72;
  }

  .src-ico {
    width: 20px;
    height: 20px;
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .src-ico svg {
    width: 18px;
    height: 18px;
  }

  .src-meta {
    flex: 1;
    min-width: 0;
  }

  .src-meta strong {
    display: block;
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-primary);
    line-height: 1.25;
  }

  .src-meta span {
    display: block;
    font-size: 12px;
    color: var(--text-muted);
    margin-top: 2px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .src-badge {
    font-size: 11.5px;
    font-weight: 600;
    padding: 4px 10px;
    border-radius: 999px;
    white-space: nowrap;
    flex-shrink: 0;
  }

  .src-badge.available {
    background: rgba(56, 211, 153, 0.14);
    color: var(--status-green);
  }

  .src-badge.missing {
    background: color-mix(in srgb, var(--text-primary) 8%, transparent);
    color: var(--text-muted);
  }

  .manual-row {
    margin-top: 12px;
  }

  .manual-row input {
    width: 100%;
    height: 34px;
    padding: 0 11px;
    border-radius: 8px;
    background: var(--bg-app);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-family: var(--font-mono);
    font-size: 12px;
    outline: none;
  }

  .manual-row input:focus {
    border-color: var(--accent-blue);
  }

  .empty-msg {
    padding: 32px 16px;
    text-align: center;
    font-size: 12.5px;
    color: var(--text-muted);
  }

  .imp-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 12px 20px;
    border-top: 1px solid var(--border-subtle);
    background: var(--bg-chrome);
    flex-shrink: 0;
  }

  .foot-right {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .path-toggle {
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .path-toggle:hover {
    color: var(--text-primary);
    text-decoration: underline;
  }

  .btn-cancel {
    height: 32px;
    padding: 0 14px;
    border-radius: 7px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 500;
  }

  .btn-cancel:hover {
    background: var(--bg-elevated);
  }

  .btn-import {
    height: 32px;
    padding: 0 15px;
    border-radius: 7px;
    background: var(--accent-blue);
    color: #ffffff;
    font-size: 12.5px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 7px;
  }

  .btn-import:hover:not(:disabled) {
    background: var(--accent-blue-hover);
  }

  .btn-import:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .report-issues li > span {
    display: block;
    margin-top: 4px;
  }

  .report-issues pre {
    margin: 4px 0;
    padding: 6px 8px;
    border-radius: 6px;
    background: var(--bg-app);
    font-family: var(--font-mono);
    font-size: 12px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    user-select: text;
  }
</style>
