<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { Terminal } from "@xterm/xterm";
  import { FitAddon } from "@xterm/addon-fit";
  import { WebLinksAddon } from "@xterm/addon-web-links";
  import {
    decodeBase64ToBytes,
    onPtyData,
    onPtyExit,
    resizePty,
    startMonitoring,
    stopMonitoring,
    writePty,
  } from "../lib/api";
  import { store } from "../lib/stores.svelte";
  import type { AppTab, MonitoringEventDto } from "../lib/types";

  let {
    tab,
    visible,
    focused = false,
  }: {
    tab: AppTab;
    visible: boolean;
    focused?: boolean;
  } = $props();

  let containerEl = $state<HTMLDivElement | null>(null);
  let term: Terminal | null = null;
  let fitAddon: FitAddon | null = null;
  let resizeObserver: ResizeObserver | null = null;
  let unregisterHandle: (() => void) | null = null;
  const textDecoder = new TextDecoder();
  let unlistenData: (() => void) | null = null;
  let unlistenExit: (() => void) | null = null;

  // Remote host monitoring bar (SSH sessions only)
  const canMonitor = $derived(tab.protocol === "ssh" && Boolean(tab.connectionId));
  let monitoringActive = $state(false);
  let monitoringError = $state<string | null>(null);
  let metrics = $state<Extract<MonitoringEventDto, { type: "update" }> | null>(null);
  let sysInfo = $state<Extract<MonitoringEventDto, { type: "system_info" }> | null>(null);
  let autoMonitorTimer: ReturnType<typeof setTimeout> | null = null;

  function formatGiB(kib: number): string {
    const gib = kib / (1024 * 1024);
    if (gib >= 10) return `${gib.toFixed(1)}G`;
    if (gib >= 1) return `${gib.toFixed(2)}G`;
    return `${Math.round(kib / 1024)}M`;
  }

  function formatRate(bps: number): string {
    if (bps < 1024) return `${Math.round(bps)}B/s`;
    if (bps < 1024 * 1024) return `${(bps / 1024).toFixed(1)}K/s`;
    return `${(bps / (1024 * 1024)).toFixed(1)}M/s`;
  }

  function formatUptime(secs: number): string {
    const days = Math.floor(secs / 86400);
    const hrs = Math.floor((secs % 86400) / 3600);
    const mins = Math.floor((secs % 3600) / 60);
    if (days > 0) return `${days}d ${hrs}h`;
    if (hrs > 0) return `${hrs}h ${mins}m`;
    return `${mins}m`;
  }

  function levelClass(pct: number): string {
    if (pct >= 85) return "high";
    if (pct >= 60) return "mid";
    return "low";
  }

  async function toggleMonitoring(): Promise<void> {
    if (!tab.sessionId || !tab.connectionId) return;
    if (monitoringActive) {
      monitoringActive = false;
      monitoringError = null;
      await stopMonitoring(tab.sessionId);
      requestAnimationFrame(() => syncSize());
      return;
    }

    monitoringActive = true;
    monitoringError = null;
    try {
      await startMonitoring(tab.sessionId, tab.connectionId, (ev) => {
        switch (ev.type) {
          case "update":
            metrics = ev;
            monitoringError = null;
            break;
          case "system_info":
            sysInfo = ev;
            break;
          case "error":
            monitoringError = ev.message;
            break;
          case "stopped":
            monitoringActive = false;
            break;
        }
      });
    } catch (err) {
      monitoringActive = false;
      monitoringError = err instanceof Error ? err.message : String(err);
    }
    requestAnimationFrame(() => syncSize());
  }

  function mapCursorStyle(shape: string): "bar" | "block" | "underline" {
    const low = shape.toLowerCase();
    if (low === "block") return "block";
    if (low === "underline") return "underline";
    return "bar";
  }

  function syncSize(): void {
    if (!term || !fitAddon || !visible || !tab.sessionId) return;
    try {
      fitAddon.fit();
      if (term.cols > 0 && term.rows > 0) {
        void resizePty(tab.sessionId, term.cols, term.rows);
      }
    } catch {
      // Ignore layout fit errors when element is collapsed.
    }
  }

  onMount(async () => {
    if (!containerEl || !tab.sessionId) return;

    const sessionId = tab.sessionId;
    const s = store.settings;
    term = new Terminal({
      cursorBlink: s.terminal_cursor_blink.toLowerCase() !== "off",
      cursorStyle: mapCursorStyle(s.terminal_cursor_shape),
      fontFamily: `${s.terminal_font_family}, "SF Mono", "JetBrains Mono", Menlo, Consolas, monospace`,
      fontSize: s.terminal_font_size || 13,
      lineHeight: 1.25,
      scrollback: s.terminal_scrollback_lines || 10000,
      theme: {
        background: "#111113",
        foreground: "#e4e4e7",
        cursor: "#ff5200",
        cursorAccent: "#111113",
        selectionBackground: "rgba(47, 109, 246, 0.35)",
        black: "#18181b",
        red: "#f15c5c",
        green: "#38d399",
        yellow: "#f5b942",
        blue: "#4f86f7",
        magenta: "#c084fc",
        cyan: "#22d3ee",
        white: "#e4e4e7",
        brightBlack: "#52525b",
        brightRed: "#f87171",
        brightGreen: "#6ee7b7",
        brightYellow: "#fcd34d",
        brightBlue: "#7aa7ff",
        brightMagenta: "#d8b4fe",
        brightCyan: "#67e8f9",
        brightWhite: "#ffffff",
      },
    });

    fitAddon = new FitAddon();
    term.loadAddon(fitAddon);
    term.loadAddon(new WebLinksAddon());
    term.open(containerEl);

    term.onData((data) => {
      void writePty(sessionId, data);
      store.broadcastInput(tab.id, data);
    });

    unregisterHandle = store.registerTerminalHandle(tab.id, {
      getSelection: () => term?.getSelection() ?? "",
      getOutput: () => {
        if (!term) return "";
        const buf = term.buffer.active;
        const lines: string[] = [];
        for (let i = 0; i < buf.length; i += 1) {
          const line = buf.getLine(i);
          if (line) lines.push(line.translateToString(true));
        }
        return lines.join("\n").trimEnd();
      },
    });

    term.onSelectionChange(() => {
      if (store.settings.terminal_copy_on_select && term?.hasSelection()) {
        const text = term.getSelection();
        if (text) {
          void navigator.clipboard?.writeText(text);
        }
      }
    });

    unlistenData = await onPtyData((ev) => {
      if (ev.session_id === sessionId && term) {
        const bytes = decodeBase64ToBytes(ev.data_b64);
        term.write(bytes);
        if (tab.recording) {
          store.appendRecordingChunk(tab.id, textDecoder.decode(bytes, { stream: true }));
        }
      }
    });

    unlistenExit = await onPtyExit((ev) => {
      if (ev.session_id === sessionId) {
        store.markSessionExited(sessionId);
        if (monitoringActive) {
          monitoringActive = false;
          void stopMonitoring(sessionId);
        }
        term?.writeln("\r\n\x1b[90m[Session ended]\x1b[0m");
      }
    });

    if (canMonitor && store.settings.monitoring_enabled) {
      autoMonitorTimer = setTimeout(() => {
        if (tab.status === "connected" && !monitoringActive) {
          void toggleMonitoring();
        }
      }, 1500);
    }

    resizeObserver = new ResizeObserver(() => {
      syncSize();
    });
    resizeObserver.observe(containerEl);

    requestAnimationFrame(() => {
      syncSize();
      if (visible && focused) term?.focus();
    });
  });

  // Reactively apply Settings changes live to all open terminals!
  $effect(() => {
    const s = store.settings;
    if (!term) return;
    term.options.fontFamily = `${s.terminal_font_family}, "SF Mono", "JetBrains Mono", Menlo, Consolas, monospace`;
    term.options.fontSize = s.terminal_font_size || 13;
    term.options.scrollback = s.terminal_scrollback_lines || 10000;
    term.options.cursorStyle = mapCursorStyle(s.terminal_cursor_shape);
    term.options.cursorBlink = s.terminal_cursor_blink.toLowerCase() !== "off";
    requestAnimationFrame(() => syncSize());
  });

  $effect(() => {
    if (visible && term) {
      requestAnimationFrame(() => {
        syncSize();
        if (focused) term?.focus();
      });
    }
  });

  // Explicit focus requests (e.g. the Activities "Focus session" button).
  $effect(() => {
    const req = store.focusRequest;
    if (!req || req.tabId !== tab.id || !term) return;
    requestAnimationFrame(() => {
      syncSize();
      term?.focus();
    });
  });

  onDestroy(() => {
    if (autoMonitorTimer) clearTimeout(autoMonitorTimer);
    if (monitoringActive && tab.sessionId) {
      void stopMonitoring(tab.sessionId);
    }
    resizeObserver?.disconnect();
    unregisterHandle?.();
    unlistenData?.();
    unlistenExit?.();
    term?.dispose();
  });
</script>

<div class={["terminal-pane", !visible && "hidden"]}>
  <div class="terminal-host" bind:this={containerEl}></div>

  {#if canMonitor && tab.status === "connected"}
    <div class="monitor-bar">
      <button
        class={["mon-toggle", monitoringActive && "active"]}
        title={monitoringActive ? "Stop remote host monitoring" : "Start remote host monitoring"}
        onclick={() => void toggleMonitoring()}
      >
        <span class={["mon-dot", monitoringActive && "live"]}></span>
        Monitor
      </button>

      {#if monitoringActive && metrics}
        <div class="mon-metrics">
          {#if store.settings.monitoring_show_cpu}
            <span class="mon-item">
              <span class="mon-k">CPU</span>
              <span class="mini-track">
                <span
                  class={["mini-fill", levelClass(metrics.cpu_percent)]}
                  style="width: {Math.min(100, Math.max(0, metrics.cpu_percent))}%"
                ></span>
              </span>
              <span class="mon-v">{metrics.cpu_percent.toFixed(1)}%</span>
            </span>
          {/if}

          {#if store.settings.monitoring_show_memory}
            <span class="mon-item">
              <span class="mon-k">RAM</span>
              <span class="mini-track">
                <span
                  class={["mini-fill", levelClass(metrics.mem_percent)]}
                  style="width: {Math.min(100, Math.max(0, metrics.mem_percent))}%"
                ></span>
              </span>
              <span class="mon-v">
                {formatGiB(metrics.mem_used_kib)}/{formatGiB(metrics.mem_total_kib)} ({Math.round(metrics.mem_percent)}%)
              </span>
            </span>
          {/if}

          {#if store.settings.monitoring_show_load}
            <span class="mon-item">
              <span class="mon-k">LOAD</span>
              <span class="mon-v">
                {metrics.load_1.toFixed(2)} {metrics.load_5.toFixed(2)} {metrics.load_15.toFixed(2)}
              </span>
            </span>
          {/if}

          {#if store.settings.monitoring_show_disk && metrics.disk_total_kib > 0}
            <span class="mon-item">
              <span class="mon-k">{metrics.disk_mount}</span>
              <span class="mon-v">{Math.round(metrics.disk_percent)}%</span>
            </span>
          {/if}

          {#if store.settings.monitoring_show_network}
            <span class="mon-item">
              <span class="mon-k">NET</span>
              <span class="mon-v">
                ↓{formatRate(metrics.net_rx_bps)} ↑{formatRate(metrics.net_tx_bps)}
              </span>
            </span>
          {/if}
        </div>

        {#if store.settings.monitoring_show_system_info && sysInfo}
          <span class="mon-sys" title={`${sysInfo.distro} · ${sysInfo.kernel} · ${sysInfo.arch}`}>
            {sysInfo.hostname || metrics.os_type} · up {formatUptime(sysInfo.uptime_secs)}
          </span>
        {/if}
      {:else if monitoringActive && monitoringError}
        <span class="mon-note err">{monitoringError}</span>
      {:else if monitoringActive}
        <span class="mon-note">Collecting host metrics…</span>
      {:else}
        <span class="mon-note">Click Monitor for live CPU / RAM / Load / Disk / Net</span>
      {/if}
    </div>
  {/if}

  {#if tab.status === "exited"}
    <div class="exited-bar">
      <span>Session disconnected ({tab.commandPreview ?? tab.title})</span>
      <button class="bar-btn" onclick={() => void store.closeTab(tab.id)}>Close Tab</button>
    </div>
  {/if}
</div>

<style>
  .terminal-pane {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-height: 0;
    min-width: 0;
    background: var(--bg-app);
  }

  .terminal-pane.hidden {
    display: none;
  }

  .terminal-host {
    flex: 1;
    min-height: 0;
    padding: 8px 10px 6px;
    overflow: hidden;
  }

  .exited-bar {
    height: 34px;
    padding: 0 14px;
    background: rgba(241, 92, 92, 0.12);
    border-top: 1px solid rgba(241, 92, 92, 0.35);
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 12px;
    color: var(--text-primary);
  }

  .bar-btn {
    padding: 4px 10px;
    border-radius: 5px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    font-size: 12px;
  }

  .bar-btn:hover {
    background: #2f2f37;
  }

  .monitor-bar {
    height: 30px;
    padding: 0 12px;
    background: #141418;
    border-top: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    gap: 12px;
    font-size: 11.5px;
    color: var(--text-secondary);
    flex-shrink: 0;
    overflow-x: auto;
    scrollbar-width: none;
  }

  .monitor-bar::-webkit-scrollbar {
    display: none;
  }

  .mon-toggle {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 22px;
    padding: 0 9px;
    border-radius: 6px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 11px;
    font-weight: 500;
    flex-shrink: 0;
  }

  .mon-toggle:hover {
    color: var(--text-primary);
    border-color: var(--border-strong);
  }

  .mon-toggle.active {
    background: var(--bg-surface);
    border-color: var(--border-strong);
    color: var(--text-primary);
  }

  .mon-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--text-muted);
  }

  .mon-dot.live {
    background: var(--status-green);
  }

  .mon-metrics {
    display: flex;
    align-items: center;
    gap: 12px;
    flex-shrink: 0;
  }

  .mon-item {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    white-space: nowrap;
  }

  .mon-k {
    font-size: 10px;
    font-weight: 600;
    color: var(--text-muted);
  }

  .mon-v {
    font-family: var(--font-mono);
    font-size: 10.5px;
    color: var(--text-primary);
  }

  .mini-track {
    width: 34px;
    height: 5px;
    border-radius: 99px;
    background: rgba(255, 255, 255, 0.08);
    overflow: hidden;
    display: inline-block;
  }

  .mini-fill {
    display: block;
    height: 100%;
    border-radius: 99px;
  }

  .mini-fill.low {
    background: var(--status-green);
  }

  .mini-fill.mid {
    background: var(--status-amber);
  }

  .mini-fill.high {
    background: var(--status-red);
  }

  .mon-sys {
    margin-left: auto;
    font-family: var(--font-mono);
    font-size: 10.5px;
    color: var(--text-muted);
    white-space: nowrap;
  }

  .mon-note {
    font-size: 11px;
    color: var(--text-muted);
    white-space: nowrap;
  }

  .mon-note.err {
    color: #fca5a5;
  }
</style>
