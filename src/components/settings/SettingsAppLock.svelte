<script lang="ts">
  import { appLock } from "../../lib/appLock.svelte";
  import { tr } from "../../lib/i18n.svelte";
  import { store } from "../../lib/stores.svelte";

  const MIN_CHARS = 8;
  const MINUTES = [1, 2, 5, 10, 15, 30, 60];

  /** What the form on screen is for. */
  let form = $state<"on" | "change" | "off" | null>(null);
  let current = $state("");
  let password = $state("");
  let repeated = $state("");
  let minutes = $state(5);
  let busy = $state(false);
  let problem = $state<string | null>(null);

  const status = $derived(appLock.status);
  const lockFile = $derived(`${store.configDir}${store.platform === "windows" ? "\\" : "/"}app_lock.toml`);

  function show(next: typeof form): void {
    form = next;
    current = password = repeated = "";
    problem = null;
  }

  async function submit(e: SubmitEvent): Promise<void> {
    e.preventDefault();
    if (busy) return;
    problem = null;
    if (form !== "off") {
      if ([...password].length < MIN_CHARS) {
        problem = tr("Use at least {count} characters", { count: MIN_CHARS });
        return;
      }
      if (password !== repeated) {
        problem = tr("The two passwords are different");
        return;
      }
    }
    busy = true;
    try {
      if (form === "off") await appLock.turnOff(current);
      else if (form === "change") await appLock.turnOn(current, password, status.idle_minutes);
      else await appLock.turnOn(null, password, minutes);
      show(null);
    } catch (err) {
      problem = err instanceof Error ? err.message : String(err);
    } finally {
      busy = false;
    }
  }

  async function setMinutes(value: number): Promise<void> {
    minutes = value;
    if (!status.enabled) return;
    try {
      await appLock.setIdleMinutes(value);
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }
</script>

<div class="s-card">
  <div class="s-card-title">{tr("App Lock")}</div>

  <div class="s-row">
    <div class="s-meta">
      <strong>{tr("Lock Nook with a password")}</strong>
      <span>
        {tr("Nook asks for it when it starts and after a time without use. Sessions keep running while it is locked. It keeps others away from the windows, but does not encrypt the files of Nook.")}
      </span>
    </div>
    {#if !form}
      <button type="button" class="s-btn-subtle" onclick={() => show(status.enabled ? "off" : "on")}>
        {status.enabled ? tr("Turn Off…") : tr("Turn On…")}
      </button>
    {/if}
  </div>

  {#if form}
    <form class="lock-form" oninput={() => (problem = null)} {@attach (el) => el.querySelector("input")?.focus()} onsubmit={(e) => void submit(e)}>
      {#if form !== "on"}
        <input type="password" class="s-input" autocomplete="off" placeholder={tr("Current password")} aria-label={tr("Current password")} bind:value={current} />
      {/if}
      {#if form !== "off"}
        <input type="password" class="s-input" autocomplete="off" placeholder={tr("New password")} aria-label={tr("New password")} bind:value={password} />
        <input type="password" class="s-input" autocomplete="off" placeholder={tr("Repeat the password")} aria-label={tr("Repeat the password")} bind:value={repeated} />
        <p>{tr("Nook cannot recover a forgotten password: you would have to quit Nook and delete the file {path}.", { path: lockFile })}</p>
      {/if}
      {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
      <div class="btns">
        <button type="button" class="s-btn-subtle" disabled={busy} onclick={() => show(null)}>{tr("Cancel")}</button>
        <button type="submit" class="s-btn-primary" disabled={busy}>
          {form === "off" ? tr("Turn Off") : form === "on" ? tr("Turn On") : tr("Change Password")}
        </button>
      </div>
    </form>
  {/if}

  {#if status.enabled || form === "on"}
    <div class="s-row">
      <div class="s-meta">
        <strong>{tr("Lock after")}</strong>
        <span>{tr("Time without keyboard or mouse in the windows of Nook")}</span>
      </div>
      <select
        class="s-select"
        aria-label={tr("Lock after")}
        value={status.enabled ? status.idle_minutes : minutes}
        onchange={(e) => void setMinutes(Number(e.currentTarget.value))}
      >
        {#each MINUTES as count (count)}
          <option value={count}>{tr("{count} min", { count })}</option>
        {/each}
        <option value={0}>{tr("Never")}</option>
      </select>
    </div>
  {/if}

  {#if status.enabled && !form}
    <div class="s-row">
      <div class="s-meta">
        <strong>{tr("Password")}</strong>
      </div>
      <div class="btns">
        <button type="button" class="s-btn-subtle" onclick={() => show("change")}>{tr("Change Password")}</button>
        <button type="button" class="s-btn-primary" onclick={() => void appLock.lock()}>{tr("Lock Now")}</button>
      </div>
    </div>
  {/if}
</div>

<style>
  .lock-form {
    display: flex;
    flex-direction: column;
    gap: 10px;
    max-width: 420px;
    padding: 4px 16px 16px;
  }

  p {
    margin: 0;
    font-size: 12px;
    line-height: 1.45;
    color: var(--text-secondary);
    overflow-wrap: anywhere;
  }

  .problem {
    color: var(--status-red);
  }

  .btns {
    display: flex;
    gap: 8px;
  }
</style>
