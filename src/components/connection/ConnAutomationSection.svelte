<script lang="ts">
  import type { ConnectionDetailDto } from "../../lib/types";
  import NumberStepper from "../settings/NumberStepper.svelte";
  import ToggleSwitch from "../settings/ToggleSwitch.svelte";

  interface Props {
    draft: ConnectionDetailDto;
  }

  let { draft = $bindable() }: Props = $props();

  const EXPECT_TEMPLATES = [
    { label: "Cisco Enable Prompt", pattern: "(?i)enable password:", response: "${password}\n" },
    { label: "Sudo Password", pattern: "(?i)\\[sudo\\] password", response: "${password}\n" },
    { label: "Continue (yes/no)", pattern: "(?i)continue connecting \\(yes/no", response: "yes\n" },
    { label: "Press Enter to Continue", pattern: "(?i)press (enter|any key)", response: "\n" },
  ];

  let addingRule = $state(false);
  let rulePattern = $state("");
  let ruleResponse = $state("");

  let addingScript = $state(false);
  let scriptName = $state("");

  let addingMacro = $state(false);
  let macroName = $state("");
  let macroCommand = $state("");
  let macroKeybind = $state("");

  let openAccordion = $state<
    "tester" | "pre" | "post" | "filter" | null
  >(null);
  let testSample = $state("");

  const patternMatches = $derived.by(() => {
    if (!testSample) return [];
    return draft.expect_rules.map((r) => {
      try {
        const re = new RegExp(r.pattern);
        return { id: r.id, pattern: r.pattern, matched: re.test(testSample), error: null };
      } catch (err) {
        return {
          id: r.id,
          pattern: r.pattern,
          matched: false,
          error: err instanceof Error ? err.message : "Invalid regex",
        };
      }
    });
  });

  function addExpectRule(): void {
    if (!rulePattern.trim()) return;
    draft = {
      ...draft,
      expect_rules: [
        ...draft.expect_rules,
        {
          id: crypto.randomUUID ? crypto.randomUUID() : String(Date.now()),
          pattern: rulePattern.trim(),
          response: ruleResponse,
          priority: draft.expect_rules.length,
          enabled: true,
        },
      ],
    };
    rulePattern = "";
    ruleResponse = "";
    addingRule = false;
  }

  function applyTemplate(tplIdx: string): void {
    const idx = Number(tplIdx);
    const tpl = EXPECT_TEMPLATES[idx];
    if (!tpl) return;
    draft = {
      ...draft,
      expect_rules: [
        ...draft.expect_rules,
        {
          id: crypto.randomUUID ? crypto.randomUUID() : String(Date.now()),
          pattern: tpl.pattern,
          response: tpl.response,
          priority: draft.expect_rules.length,
          enabled: true,
        },
      ],
    };
  }

  function addAutoScript(): void {
    if (!scriptName.trim()) return;
    draft = { ...draft, auto_scripts: [...draft.auto_scripts, scriptName.trim()] };
    scriptName = "";
    addingScript = false;
  }

  function addMacro(): void {
    if (!macroName.trim() || !macroCommand.trim()) return;
    draft = {
      ...draft,
      command_macros: [
        ...draft.command_macros,
        {
          name: macroName.trim(),
          command: macroCommand,
          keybind: macroKeybind.trim() || null,
          send_newline: true,
        },
      ],
    };
    macroName = "";
    macroCommand = "";
    macroKeybind = "";
    addingMacro = false;
  }
</script>

<div class="cm-sec-head">
  <h4>Automation</h4>
  <p>Automatic login, expect rules, scripts, macros, and hooks</p>
</div>

<div class="cm-card">
  <div class="cm-card-title">Automatic Login</div>
  <p class="cm-card-sub">
    Telnet and serial sessions log in by typing at the device's own prompts. SSH types only the password.
  </p>

  <div class="cm-row">
    <div class="cm-meta">
      <strong>Username Prompt</strong>
      <span>Expected text; empty detects login:, Username: and &gt;&gt;User name:</span>
    </div>
    <input
      type="text"
      class="cm-input sm"
      placeholder="User…"
      value={draft.auto_username_prompt ?? ""}
      oninput={(e) => (draft.auto_username_prompt = e.currentTarget.value)}
    />
  </div>

  <div class="cm-row">
    <div class="cm-meta">
      <strong>Password Prompt</strong>
      <span>Expected text; empty detects Password: in every supported language</span>
    </div>
    <input
      type="text"
      class="cm-input sm"
      placeholder="P…"
      value={draft.auto_password_prompt ?? ""}
      oninput={(e) => (draft.auto_password_prompt = e.currentTarget.value)}
    />
  </div>

  <div class="cm-row">
    <div class="cm-meta">
      <strong>Login Timeout (seconds)</strong>
      <span>How long to watch for the prompt; 0 = default (10 s)</span>
    </div>
    <NumberStepper bind:value={draft.auto_login_timeout_secs} min={0} max={120} />
  </div>
</div>

<div class="cm-card">
  <div class="cm-card-title">Expect Rules</div>
  <p class="cm-card-sub">Auto-respond to terminal patterns (priority order)</p>

  {#if draft.expect_rules.length === 0}
    <div class="cm-empty-well">No expect rules</div>
  {:else}
    {#each draft.expect_rules as rule (rule.id)}
      <div class="cm-row">
        <div class="cm-meta">
          <strong class="mono">{rule.pattern}</strong>
          <span>→ {rule.response || "(empty)"}</span>
        </div>
        <div class="inline-act">
          <ToggleSwitch
            checked={rule.enabled}
            onchange={(v) => {
              draft = {
                ...draft,
                expect_rules: draft.expect_rules.map((r) =>
                  r.id === rule.id ? { ...r, enabled: v } : r,
                ),
              };
            }}
          />
          <button
            type="button"
            class="cm-icon-x"
            onclick={() =>
              (draft = {
                ...draft,
                expect_rules: draft.expect_rules.filter((r) => r.id !== rule.id),
              })}
          >
            ×
          </button>
        </div>
      </div>
    {/each}
  {/if}

  {#if addingRule}
    <div class="inline-form">
      <input type="text" class="cm-input flex-1" placeholder="Regex pattern" bind:value={rulePattern} />
      <input type="text" class="cm-input flex-1" placeholder="Response to send" bind:value={ruleResponse} />
      <button type="button" class="cm-btn-blue" onclick={addExpectRule}>Save</button>
    </div>
  {/if}

  <div class="card-foot">
    <select
      class="cm-select sm-sel"
      value=""
      onchange={(e) => {
        applyTemplate(e.currentTarget.value);
        e.currentTarget.value = "";
      }}
    >
      <option value="">From Template</option>
      {#each EXPECT_TEMPLATES as tpl, i (tpl.label)}
        <option value={String(i)}>{tpl.label}</option>
      {/each}
    </select>
    <button type="button" class="cm-btn-blue" onclick={() => (addingRule = !addingRule)}>
      Add Rule
    </button>
  </div>
</div>

<div class="cm-card">
  <div class="cm-card-title">Auto-run Scripts</div>
  <p class="cm-card-sub">Scripts from the script library to run after this connection's session starts</p>

  {#if draft.auto_scripts.length === 0}
    <div class="cm-empty-well">No auto-run scripts</div>
  {:else}
    {#each draft.auto_scripts as script, idx (script + idx)}
      <div class="cm-row">
        <div class="cm-meta"><strong class="mono">{script}</strong></div>
        <button
          type="button"
          class="cm-icon-x"
          onclick={() =>
            (draft = {
              ...draft,
              auto_scripts: draft.auto_scripts.filter((_, i) => i !== idx),
            })}
        >
          ×
        </button>
      </div>
    {/each}
  {/if}

  {#if addingScript}
    <div class="inline-form">
      <input type="text" class="cm-input flex-1" placeholder="Script name or ID (e.g. bootstrap.rsc)" bind:value={scriptName} />
      <button type="button" class="cm-btn-blue" onclick={addAutoScript}>Save</button>
    </div>
  {/if}

  <div class="card-foot">
    <button type="button" class="cm-btn-blue" onclick={() => (addingScript = !addingScript)}>
      Add Script
    </button>
  </div>
</div>

<div class="cm-card">
  <div class="cm-card-title">Command Macros</div>
  <p class="cm-card-sub">Commands sent with a shortcut while this connection's terminal has keyboard focus</p>

  {#if draft.command_macros.length === 0}
    <div class="cm-empty-well">No command macros</div>
  {:else}
    {#each draft.command_macros as macro, idx (macro.name + idx)}
      <div class="cm-row">
        <div class="cm-meta">
          <strong>{macro.name}</strong>
          <span class="mono">{macro.command}{macro.keybind ? ` · ${macro.keybind}` : ""}</span>
        </div>
        <button
          type="button"
          class="cm-icon-x"
          onclick={() =>
            (draft = {
              ...draft,
              command_macros: draft.command_macros.filter((_, i) => i !== idx),
            })}
        >
          ×
        </button>
      </div>
    {/each}
  {/if}

  {#if addingMacro}
    <div class="inline-form">
      <input type="text" class="cm-input" placeholder="Macro name" bind:value={macroName} />
      <input type="text" class="cm-input flex-1" placeholder="Command" bind:value={macroCommand} />
      <input type="text" class="cm-input sm" placeholder="Shortcut" bind:value={macroKeybind} />
      <button type="button" class="cm-btn-blue" onclick={addMacro}>Save</button>
    </div>
  {/if}

  <div class="card-foot">
    <button type="button" class="cm-btn-blue" onclick={() => (addingMacro = !addingMacro)}>
      Add Macro
    </button>
  </div>
</div>

<!-- 4 Collapsible Accordions matching mockup -->
<div class="cm-card">
  <button
    type="button"
    class="acc-row"
    onclick={() => (openAccordion = openAccordion === "tester" ? null : "tester")}
  >
    <span><strong>Pattern Tester</strong> <small>Test text against expect rule patterns</small></span>
    <span class="acc-chev">{openAccordion === "tester" ? "⌃" : "⌄"}</span>
  </button>
  {#if openAccordion === "tester"}
    <div class="acc-body">
      <input
        type="text"
        class="cm-input full"
        placeholder="Paste sample terminal line to test against Expect Rules…"
        bind:value={testSample}
      />
      {#if testSample && patternMatches.length > 0}
        <div class="test-results">
          {#each patternMatches as res (res.id)}
            <div class={["test-line", res.matched && "ok"]}>
              <code>{res.pattern}</code>
              <span>{res.error ?? (res.matched ? "✓ Matched" : "No match")}</span>
            </div>
          {/each}
        </div>
      {:else if testSample}
        <span class="acc-note">Add at least one Expect Rule above to test matches.</span>
      {/if}
    </div>
  {/if}

  <button
    type="button"
    class="acc-row"
    onclick={() => (openAccordion = openAccordion === "pre" ? null : "pre")}
  >
    <span><strong>Pre-Connect Task</strong> <small>Run command before connecting</small></span>
    <span class="acc-chev">{openAccordion === "pre" ? "⌃" : "⌄"}</span>
  </button>
  {#if openAccordion === "pre"}
    <div class="acc-body">
      <input
        type="text"
        class="cm-input full"
        placeholder="e.g. tailscale up || true"
        value={draft.pre_connect_command ?? ""}
        oninput={(e) => (draft.pre_connect_command = e.currentTarget.value)}
      />
    </div>
  {/if}

  <button
    type="button"
    class="acc-row"
    onclick={() => (openAccordion = openAccordion === "post" ? null : "post")}
  >
    <span><strong>Post-Disconnect Task</strong> <small>Run command after disconnecting</small></span>
    <span class="acc-chev">{openAccordion === "post" ? "⌃" : "⌄"}</span>
  </button>
  {#if openAccordion === "post"}
    <div class="acc-body">
      <input
        type="text"
        class="cm-input full"
        placeholder="e.g. notify-send 'Session closed'"
        value={draft.post_disconnect_command ?? ""}
        oninput={(e) => (draft.post_disconnect_command = e.currentTarget.value)}
      />
    </div>
  {/if}

  <button
    type="button"
    class="acc-row"
    onclick={() => (openAccordion = openAccordion === "filter" ? null : "filter")}
  >
    <span><strong>Output Filter</strong> <small>Pipe terminal output through an external command for highlighting or processing</small></span>
    <span class="acc-chev">{openAccordion === "filter" ? "⌃" : "⌄"}</span>
  </button>
  {#if openAccordion === "filter"}
    <div class="acc-body filter-body">
      <input
        type="text"
        class="cm-input flex-1"
        placeholder="e.g. ct (ChromaTerm)"
        value={draft.output_filter_command ?? ""}
        oninput={(e) => (draft.output_filter_command = e.currentTarget.value)}
      />
      <ToggleSwitch bind:checked={draft.output_filter_enabled} ariaLabel="Enable Output Filter" />
    </div>
  {/if}
</div>

<style>
  .inline-act {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .inline-form {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 16px;
    border-top: 1px solid var(--border-subtle);
    background: var(--bg-app);
  }

  .flex-1 {
    flex: 1;
    width: auto !important;
  }

  .full {
    width: 100% !important;
  }

  .sm {
    width: 118px !important;
  }

  .sm-sel {
    min-width: 130px !important;
  }

  .card-foot {
    display: flex;
    justify-content: flex-end;
    align-items: center;
    gap: 8px;
    padding: 8px 16px 12px;
  }

  .mono {
    font-family: var(--font-mono);
    font-size: 12px;
  }

  .acc-row {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 12px 16px;
    border-top: 1px solid rgba(255, 255, 255, 0.055);
    text-align: left;
  }

  .acc-row:first-child {
    border-top: none;
  }

  .acc-row:hover {
    background: var(--bg-hover);
  }

  .acc-row strong {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-primary);
    margin-right: 6px;
  }

  .acc-row small {
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .acc-chev {
    color: var(--text-muted);
    font-size: 14px;
  }

  .acc-body {
    padding: 10px 16px 13px;
    border-top: 1px solid var(--border-subtle);
    background: var(--bg-app);
  }

  .filter-body {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .test-results {
    margin-top: 8px;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .test-line {
    display: flex;
    justify-content: space-between;
    font-size: 11.5px;
    color: var(--text-muted);
    padding: 4px 8px;
    border-radius: 5px;
    background: var(--bg-surface);
  }

  .test-line.ok {
    color: var(--status-green);
  }

  .acc-note {
    display: block;
    margin-top: 6px;
    font-size: 11.5px;
    color: var(--text-muted);
  }
</style>
