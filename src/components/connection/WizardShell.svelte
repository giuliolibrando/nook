<script lang="ts" module>
  export interface WizardSection {
    id: string;
    label: string;
  }

  export interface TestResult {
    ok: boolean;
    /** Only a part was tried, such as the port without the login. */
    partial?: boolean;
    status: string;
    detail: string;
  }

  /** Parts what to do from what the program said, which the engine adds as `… (output)`. */
  function parts(detail: string): { text: string; output: string } {
    const found = /^([^(]+) \(([\s\S]+)\)$/.exec(detail.trim());
    return found ? { text: found[1], output: found[2] } : { text: detail, output: "" };
  }
</script>

<script lang="ts">
  import { tr } from "../../lib/i18n.svelte";
  import { modalFocus } from "../../lib/modalFocus";
  import type { Snippet } from "svelte";

  interface Props {
    title: string;
    subtitle: string;
    sections: WizardSection[];
    active: string;
    testLabel?: string;
    testing: boolean;
    testDisabled: boolean;
    testResult: TestResult | null;
    /** The field that has to be filled in before saving. */
    missing?: string | null;
    ontest: () => void;
    onsubmit: (e: Event) => void;
    onclose: () => void;
    children: Snippet;
    /** The buttons after Cancel. */
    actions: Snippet;
  }

  let {
    title,
    subtitle,
    sections,
    active = $bindable(),
    testLabel = tr("Test Connection"),
    testing,
    testDisabled,
    testResult,
    missing = null,
    ontest,
    onsubmit,
    onclose,
    children,
    actions,
  }: Props = $props();

  let content = $state<HTMLElement>();

  const tone = $derived(!testResult?.ok ? "err" : testResult.partial ? "partial" : "ok");
  const told = $derived(testResult && (testResult.ok ? { text: testResult.detail, output: "" } : parts(testResult.detail)));

  // A section opens from its top, wherever the last one was scrolled to.
  $effect(() => {
    void active;
    if (content) content.scrollTop = 0;
  });
</script>

<!-- The window every wizard has: sections on the left, cards on the right, Test at the bottom. -->
<div class="cm-backdrop" {@attach modalFocus} role="dialog" aria-modal="true" aria-label={title}>
  <form class="cm-modal" {onsubmit}>
    <header class="cm-header">
      <div>
        <h2>{title}</h2>
        <p>{subtitle}</p>
      </div>
      <button type="button" class="cm-x" aria-label={tr("Close")} onclick={onclose}>×</button>
    </header>

    <div class="cm-split">
      <aside class="cm-sidebar">
        {#each sections as section (section.id)}
          <button
            type="button"
            class={["cm-nav", active === section.id && "active"]}
            onclick={() => (active = section.id)}
          >
            {#if section.id === "basic"}
              <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
                <path d="M10.4 3.1a3.2 3.2 0 0 0-3.9 4.4l-3.6 3.6a1.2 1.2 0 0 0 1.7 1.7l3.6-3.6a3.2 3.2 0 0 0 4.4-3.9l-1.6 1.6-1.5-.3-.3-1.5 1.2-2Z" />
              </svg>
            {:else if section.id === "protocol"}
              <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
                <path d="M3 5.5h10M10.5 3 13 5.5 10.5 8M13 10.5H3M5.5 8 3 10.5 5.5 13" stroke-linecap="round" stroke-linejoin="round" />
              </svg>
            {:else if section.id === "variables"}
              <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
                <path d="M5.5 4.2 2.2 8l3.3 3.8M10.5 4.2 13.8 8l-3.3 3.8M8.8 3.2 7.2 12.8" stroke-linecap="round" stroke-linejoin="round" />
              </svg>
            {:else if section.id === "logging"}
              <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
                <path d="M3.5 2.5h6l3 3v8h-9v-11Z" stroke-linejoin="round" />
                <path d="M5.7 7.5h4.6M5.7 10h3.2" stroke-linecap="round" />
              </svg>
            {:else if section.id === "automation"}
              <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
                <path d="M8.8 2 3.5 9h4.2L7.2 14l5.3-7H8.3L8.8 2Z" stroke-linejoin="round" />
              </svg>
            {:else if section.id === "advanced"}
              <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round">
                <path d="M2.5 4.2h11M2.5 8h11M2.5 11.8h11" />
                <circle cx="5.5" cy="4.2" r="1.4" fill="var(--bg-sidebar)" />
                <circle cx="10.5" cy="8" r="1.4" fill="var(--bg-sidebar)" />
                <circle cx="6.5" cy="11.8" r="1.4" fill="var(--bg-sidebar)" />
              </svg>
            {/if}
            <span>{section.label}</span>
          </button>
        {/each}
      </aside>

      <div class="cm-content" bind:this={content}>
        {@render children()}
      </div>
    </div>

    {#if testResult && told}
      <div class={["test-box", tone]} role="status">
        <span class={["test-dot", tone]}></span>
        <div class="test-words">
          <span class={["test-status", tone]}>{testResult.status}</span>
          {#if told.text}<p>{told.text}</p>{/if}
          {#if told.output}<pre>{told.output}</pre>{/if}
        </div>
      </div>
    {/if}

    <footer class="cm-footer">
      <div class="foot-left">
        <button type="button" class="cm-test-btn" disabled={testing || testDisabled} onclick={ontest}>
          <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.35">
            <circle cx="8" cy="8" r="1.4" fill="currentColor" stroke="none" />
            <path d="M5.4 5.4a3.7 3.7 0 0 0 0 5.2M10.6 5.4a3.7 3.7 0 0 1 0 5.2M3.4 3.4a6.5 6.5 0 0 0 0 9.2M12.6 3.4a6.5 6.5 0 0 1 0 9.2" stroke-linecap="round" />
          </svg>
          {testing ? tr("Testing…") : testLabel}
        </button>
      </div>

      <div class="foot-right">
        {#if missing}
          <span class="missing">{tr("Still needed: {field}", { field: missing })}</span>
        {/if}
        <button type="button" class="cm-btn-sec" onclick={onclose}>{tr("Cancel")}</button>
        {@render actions()}
      </div>
    </footer>
  </form>
</div>

<style>
  .cm-backdrop {
    position: fixed;
    inset: 0;
    z-index: 115;
    background: rgba(0, 0, 0, 0.62);
    backdrop-filter: blur(4px);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 20px;
  }

  .cm-modal {
    width: 100%;
    max-width: 880px;
    height: min(86vh, 690px);
    border-radius: 13px;
    background: var(--bg-app);
    border: 1px solid var(--border-strong);
    box-shadow:
      0 26px 70px rgba(0, 0, 0, 0.72),
      0 2px 10px rgba(0, 0, 0, 0.4);
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .cm-header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    padding: 16px 20px 13px;
    background: var(--bg-chrome);
    border-bottom: 1px solid var(--border-subtle);
    flex-shrink: 0;
  }

  .cm-header h2 {
    margin: 0;
    font-size: 16.5px;
    font-weight: 600;
    letter-spacing: -0.015em;
    color: var(--text-primary);
  }

  .cm-header p {
    margin: 3px 0 0;
    font-size: 12px;
    color: var(--text-muted);
  }

  .cm-x {
    width: 26px;
    height: 26px;
    border-radius: 6px;
    color: var(--text-muted);
    font-size: 18px;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .cm-x:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .cm-split {
    flex: 1;
    display: flex;
    min-height: 0;
  }

  .cm-sidebar {
    width: 196px;
    flex-shrink: 0;
    background: var(--bg-sidebar);
    border-right: 1px solid var(--border-subtle);
    padding: 12px 10px;
    display: flex;
    flex-direction: column;
    gap: 3px;
    overflow-y: auto;
  }

  .cm-nav {
    position: relative;
    min-height: 34px;
    padding: 6px 11px;
    border-radius: 7px;
    flex-shrink: 0;
    display: flex;
    align-items: center;
    gap: 9px;
    color: var(--text-secondary);
    font-size: 12.8px;
    font-weight: 500;
    text-align: left;
    transition: background-color 110ms ease, color 110ms ease;
  }

  .cm-nav svg {
    width: 15px;
    height: 15px;
    flex-shrink: 0;
  }

  .cm-nav span {
    min-width: 0;
    line-height: 1.25;
    overflow-wrap: anywhere;
  }

  .cm-nav:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .cm-nav.active {
    background: var(--bg-active-row);
    color: var(--text-primary);
  }

  .cm-nav.active::before {
    content: "";
    position: absolute;
    left: 0;
    top: 6px;
    bottom: 6px;
    width: 3px;
    border-radius: 0 2px 2px 0;
    background: var(--accent-blue);
  }

  .cm-nav.active svg {
    color: var(--accent-blue);
  }

  .cm-content {
    flex: 1;
    overflow-y: auto;
    padding: 18px 22px 24px;
    min-width: 0;
  }

  /* Shared section/card tokens scoped to .cm-modal */
  .cm-modal :global(.cm-sec-head) {
    margin-bottom: 14px;
  }

  .cm-modal :global(.cm-sec-head h4) {
    margin: 0;
    font-size: 16px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .cm-modal :global(.cm-sec-head p) {
    margin: 3px 0 0;
    font-size: 12px;
    color: var(--text-muted);
  }

  .cm-modal :global(.cm-card) {
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
    border-radius: 10px;
    margin-bottom: 14px;
    overflow: hidden;
  }

  .cm-modal :global(.cm-card-title) {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-primary);
    padding: 12px 16px 4px;
  }

  .cm-modal :global(.cm-card-sub) {
    margin: 0;
    padding: 0 16px 8px;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .cm-modal :global(.cm-row),
  .cm-modal :global(.cm-row-link) {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding: 11px 16px;
    border-top: 1px solid color-mix(in srgb, var(--text-primary) 5%, transparent);
    text-align: left;
  }

  .cm-modal :global(.cm-row:first-of-type) {
    border-top: none;
  }

  .cm-modal :global(.cm-row-link:hover:not(:disabled)) {
    background: var(--bg-hover);
  }

  .cm-modal :global(.cm-row-link:disabled) {
    opacity: 0.5;
    cursor: default;
  }

  .cm-modal :global(.cm-meta) {
    flex: 1;
    min-width: 0;
  }

  .cm-modal :global(.cm-meta strong) {
    display: block;
    font-size: 12.8px;
    font-weight: 500;
    color: var(--text-primary);
  }

  .cm-modal :global(.cm-meta span) {
    display: block;
    font-size: 11.5px;
    color: var(--text-muted);
    margin-top: 2px;
    line-height: 1.35;
  }

  .cm-modal :global(.cm-input),
  .cm-modal :global(.cm-select) {
    height: 30px;
    padding: 0 10px;
    border-radius: 6px;
    background: var(--bg-app);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 12.5px;
    outline: none;
    flex-shrink: 0;
  }

  .cm-modal :global(.cm-input) {
    width: 210px;
  }

  .cm-modal :global(.cm-input.lg),
  .cm-modal :global(.cm-select.lg) {
    width: 320px;
  }

  .cm-modal :global(.cm-select) {
    min-width: 150px;
    max-width: 320px;
    cursor: pointer;
  }

  .cm-modal :global(.cm-input:focus),
  .cm-modal :global(.cm-select:focus) {
    border-color: var(--accent-blue);
  }

  .cm-modal :global(.cm-empty-well) {
    margin: 6px 16px 12px;
    padding: 11px 14px;
    border-radius: 7px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    color: var(--text-muted);
    font-size: 12px;
    text-align: center;
  }

  .cm-modal :global(.cm-btn-blue) {
    height: 30px;
    padding: 0 13px;
    border-radius: 6px;
    background: var(--accent-blue);
    color: #ffffff;
    font-size: 12.5px;
    font-weight: 500;
    white-space: nowrap;
  }

  .cm-modal :global(.cm-btn-blue:hover:not(:disabled)) {
    background: var(--accent-blue-hover);
  }

  .cm-modal :global(.cm-btn-blue:disabled) {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .cm-modal :global(.cm-btn-sec) {
    height: 30px;
    padding: 0 12px;
    border-radius: 6px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 500;
    white-space: nowrap;
  }

  .cm-modal :global(.cm-btn-sec:hover) {
    background: var(--bg-active-row);
  }

  .cm-modal :global(.cm-icon-x) {
    width: 24px;
    height: 24px;
    border-radius: 5px;
    color: var(--text-muted);
    font-size: 15px;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .cm-modal :global(.cm-icon-x:hover) {
    background: var(--bg-hover);
    color: var(--status-red);
  }

  .cm-modal :global(.identity-card) {
    overflow: visible;
  }

  .cm-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 12px 20px;
    background: var(--bg-chrome);
    border-top: 1px solid var(--border-subtle);
    flex-shrink: 0;
  }

  .foot-left,
  .foot-right {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }

  .foot-right {
    flex-shrink: 0;
  }

  .cm-test-btn {
    height: 31px;
    padding: 0 12px;
    border-radius: 7px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 7px;
    flex-shrink: 0;
  }

  .cm-test-btn:hover:not(:disabled) {
    background: var(--bg-elevated);
  }

  .cm-test-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .missing {
    color: var(--text-muted);
    font-size: 12px;
  }

  .test-box {
    display: flex;
    gap: 9px;
    max-height: 170px;
    padding: 10px 20px;
    overflow-y: auto;
    flex-shrink: 0;
    border-top: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    font-size: 12.5px;
    line-height: 1.45;
    user-select: text;
  }

  .test-words {
    min-width: 0;
  }

  .test-words p {
    margin: 1px 0 0;
    color: var(--text-primary);
    overflow-wrap: anywhere;
  }

  .test-words pre {
    margin: 5px 0 0;
    color: var(--text-secondary);
    font-family: var(--font-mono);
    font-size: 11px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .test-dot {
    margin-top: 6px;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    flex-shrink: 0;
  }

  .test-dot.ok {
    background: var(--status-green);
    box-shadow: 0 0 6px rgba(56, 211, 153, 0.45);
  }

  .test-dot.partial {
    background: var(--status-amber);
  }

  .test-dot.err {
    background: var(--status-red);
  }

  .test-status {
    color: var(--text-primary);
    font-weight: 500;
  }

  .test-status.ok {
    color: var(--status-green);
  }

  .test-status.err {
    color: var(--status-red);
  }
</style>
