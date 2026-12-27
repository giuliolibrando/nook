<script lang="ts">
  import { untrack } from "svelte";
  import { diagnoseConnection } from "../lib/api";
  import { explainFinding } from "../lib/diagnosis";
  import { tr, trBackend } from "../lib/i18n.svelte";
  import { modalFocus } from "../lib/modalFocus";
  import { store } from "../lib/stores.svelte";
  import type { DiagnosisFinding } from "../lib/types";
  import { visibleText } from "../lib/visibleText";

  const connection = $derived(store.diagnosing);
  let findings = $state<DiagnosisFinding[]>([]);
  let running = $state(false);
  let problem = $state<string | null>(null);
  let run = 0;

  const failed = $derived(findings.some((f) => f.status === "failed"));

  const loggedIn = $derived(findings.some((f) => f.code === "login_worked"));

  $effect(() => {
    const id = connection?.id;
    untrack(() => (id ? void start(id) : (run += 1)));
  });

  async function start(id: string): Promise<void> {
    run += 1;
    const mine = run;
    findings = [];
    problem = null;
    running = true;
    try {
      await diagnoseConnection(id, (finding) => {
        if (mine === run) findings.push(finding);
      });
    } catch (err) {
      if (mine === run) problem = err instanceof Error ? err.message : String(err);
    } finally {
      if (mine === run) running = false;
    }
  }

  function close(): void {
    store.diagnosing = null;
  }

  function report(): string {
    const marks = { ok: "[OK]", note: "[!]", failed: "[X]" };
    return [
      connection?.name ?? "",
      ...findings.flatMap((f) => {
        const { text, advice } = explainFinding(f);
        return [`${marks[f.status]} ${text}`, ...[advice, trBackend(f.output)].filter(Boolean).map((line) => `    ${line}`)];
      }),
    ]
      .map((line) => visibleText(line))
      .join("\n");
  }
</script>

<svelte:window
  onkeydown={(e) => {
    if (connection && e.key === "Escape") {
      e.preventDefault();
      close();
    }
  }}
/>

{#if connection}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="backdrop"
    {@attach modalFocus}
    onclick={(e) => {
      if (e.target === e.currentTarget) close();
    }}
  >
    <div class="modal" role="dialog" aria-modal="true" aria-labelledby="diagnosis-title" tabindex="-1">
      <header>
        <h2 id="diagnosis-title" title={connection.name}>{tr("Diagnosis of {name}", { name: connection.name })}</h2>
        <button type="button" class="x" aria-label={tr("Close")} onclick={close}>×</button>
      </header>

      <ul aria-live="polite">
        {#each findings as finding, index (index)}
          {@render row(finding)}
        {/each}
        {#if running}
          <li class="busy"><i class="fa-solid fa-spinner fa-spin mark" aria-hidden="true"></i><span>{tr("Checking…")}</span></li>
        {:else if problem}
          <li class="failed"><i class="fa-solid fa-circle-xmark mark" aria-hidden="true"></i><span>{problem}</span></li>
        {:else if !failed}
          <li class="end"><span>{loggedIn ? tr("Nothing wrong was found") : tr("The check is not complete: the login was not tried")}</span></li>
        {/if}
      </ul>

      <footer>
        <button type="button" class="btn" disabled={running} onclick={() => void store.copyText(tr("report"), report())}>
          {tr("Copy Report")}
        </button>
        <span class="gap"></span>
        <button
          type="button"
          class="btn"
          onclick={() => {
            const target = connection;
            close();
            store.openEditConnectionModal(target);
          }}
        >
          {tr("Edit")}
        </button>
        <button type="button" class="btn primary" disabled={running} onclick={() => void start(connection.id)}>
          {tr("Check Again")}
        </button>
      </footer>
    </div>
  </div>
{/if}

{#snippet row(finding: DiagnosisFinding)}
  <li class={finding.status}>
    <i
      class={["fa-solid mark", finding.status === "ok" ? "fa-circle-check" : finding.status === "note" ? "fa-circle-exclamation" : "fa-circle-xmark"]}
      role="img"
      aria-label={finding.status === "ok" ? tr("Good") : finding.status === "note" ? tr("To know") : tr("Problem")}
    ></i>
    <div>
      <span>{explainFinding(finding).text}</span>
      {#if explainFinding(finding).advice}<p>{explainFinding(finding).advice}</p>{/if}
      {#if finding.output}<pre>{visibleText(trBackend(finding.output))}</pre>{/if}
    </div>
  </li>
{/snippet}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 320;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 20px;
    background: rgba(0, 0, 0, 0.55);
  }

  .modal {
    width: 560px;
    max-width: 100%;
    max-height: 100%;
    display: flex;
    flex-direction: column;
    border: 1px solid var(--border-strong);
    border-radius: 14px;
    background: var(--bg-sidebar);
    color: var(--text-primary);
    outline: none;
  }

  header,
  footer {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 14px 20px;
  }

  h2 {
    flex: 1;
    min-width: 0;
    margin: 0;
    font-size: 15px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .x {
    width: 28px;
    height: 28px;
    flex-shrink: 0;
    font-size: 18px;
    color: var(--text-muted);
  }

  ul {
    flex: 1;
    min-height: 160px;
    margin: 0;
    padding: 0 20px;
    overflow-y: auto;
    list-style: none;
    user-select: text;
  }

  li {
    display: flex;
    gap: 10px;
    padding: 8px 0;
    border-bottom: 1px solid var(--border-subtle);
    font-size: 13px;
    line-height: 1.45;
    overflow-wrap: anywhere;
  }

  li:last-child {
    border-bottom: 0;
  }

  li > div {
    min-width: 0;
    flex: 1;
  }

  li p {
    margin: 2px 0 0;
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  li pre {
    margin: 6px 0 0;
    padding: 6px 8px;
    border-radius: 6px;
    background: var(--bg-app);
    font-family: var(--font-mono);
    font-size: 11.5px;
    white-space: pre-wrap;
    color: var(--text-secondary);
  }

  .mark {
    margin-top: 3px;
    color: var(--text-muted);
  }

  .ok .mark {
    color: var(--status-green);
  }

  .note .mark {
    color: var(--status-amber);
  }

  .failed .mark {
    color: var(--status-red);
  }

  .busy,
  .end {
    color: var(--text-secondary);
  }

  .gap {
    flex: 1;
  }

  .btn {
    padding: 7px 14px;
    border: 1px solid var(--border-strong);
    border-radius: 8px;
    font-size: 12.5px;
    color: var(--text-primary);
  }

  .btn:disabled {
    opacity: 0.5;
  }

  .btn.primary {
    border-color: transparent;
    background: var(--accent-blue);
    color: #fff;
  }
</style>
