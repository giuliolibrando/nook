<script lang="ts">
  import { wholeCharacters } from "../lib/typedText";
  import { useCharWidths } from "../lib/charWidths";
  import { rich, tr, trBackend } from "../lib/i18n.svelte";
  import { onDestroy, onMount, untrack } from "svelte";
  import { Terminal } from "@xterm/xterm";
  import { FitAddon } from "@xterm/addon-fit";
  import { WebLinksAddon } from "@xterm/addon-web-links";
  import {
    attachPty,
    cloudSignIn,
    copyTextNative,
    decodeBase64ToBytes,
    getConnectionDetail,
    isTauriRuntime,
    onPtyData,
    ptyShown,
    onPtyExit,
    onPtyReady,
    openExternalUrl,
    readTextNative,
    resizePty,
    resolveTerminalTheme,
    saveTerminalScreenshot,
    startMonitoring,
    stopMonitoring,
    writePty,
  } from "../lib/api";
  import { applyTerminalHighlights, compileHighlightRules } from "../lib/highlight";
  import { entriesOfDrop, hasFiles } from "../lib/droppedFiles";
  import { sendDroppedFiles } from "../lib/fileTransfers.svelte";
  import { RemoteFolder } from "../lib/remoteFolder";
  import { sshFailure, type SshFailure } from "../lib/sshFailure";
  import { store } from "../lib/stores.svelte";
  import { seenOn } from "../lib/contrast";
  import { isTerminalReply, pasted, textOfPaste } from "../lib/terminalInput";
  import TerminalFindBar from "./TerminalFindBar.svelte";
  import { isCloudProtocol, isProxyTab } from "../lib/protocol";
  import type { TerminalViewState } from "../lib/tabWindows";
  import type { AppTab, CloudSignIn, ConnectionDetailDto, MonitoringEventDto, PtyDataEvent } from "../lib/types";
  import { paneModalFocus } from "../lib/modalFocus";

  let {
    tab,
    visible,
    focused = false,
    hideMonitoringBar = false,
  }: {
    tab: AppTab;
    visible: boolean;
    focused?: boolean;
    hideMonitoringBar?: boolean;
  } = $props();

  let containerEl = $state<HTMLDivElement | null>(null);
  let term: Terminal | null = null;
  /** The bar to find a text; its count grows each time the user asks for it. */
  let find = $state<{ term: Terminal; initial: string; count: number } | null>(null);
  let fitAddon: FitAddon | null = null;
  let resizeObserver: ResizeObserver | null = null;
  let unregisterHandle: (() => void) | null = null;
  const displayDecoder = new TextDecoder();
  const textEncoder = new TextEncoder();
  let unlistenData: (() => void) | null = null;
  let unlistenExit: (() => void) | null = null;
  let unlistenReady: (() => void) | null = null;
  let removePasteListener: (() => void) | null = null;
  let terminalBg = $state<string | null>(null);
  let pendingPasteText = $state<string | null>(null);
  let ctxMenu = $state<{ x: number; y: number; hasSelection: boolean } | null>(null);
  /** Address of the link under the pointer. */
  let hoveredLink = $state<string | null>(null);
  let showExitDetails = $state(false);
  let reconnecting = $state(false);
  let lastExitCode = $state<number | null>(null);
  /** The sign-in to a cloud that the end of this session asks for. */
  let signIn = $state<(CloudSignIn & { output: string }) | null>(null);
  /** Whether the session has shown anything yet. */
  let hasOutput = $state(false);
  /** What came before the login was over. */
  let loginOutput = "";
  /** The session ended before its login was over. */
  let neverConnected = $state(false);
  let failure = $state<SshFailure | null>(null);
  let newPassword = $state("");
  let activeSessionId = $state<string | null>(null);

  let connDetail = $state<ConnectionDetailDto | null>(null);
  const groupColors = $derived(
    store.terminalColorsOf(store.connections.find((c) => c.id === tab.connectionId)?.group_id),
  );

  const connection = $derived(store.connections.find((c) => c.id === tab.connectionId));

  const passwordRefused = $derived(
    failure?.kind === "login" &&
      failure.takesPassword &&
      ["vault", "inherit"].includes(connection?.password_source ?? "") &&
      // Not that of a jump host on the way.
      failure.host.toLowerCase() === connection?.host.trim().toLowerCase(),
  );
  const canRetypePassword = $derived(
    passwordRefused &&
      connection?.password_source === "vault" &&
      !connection.is_dynamic &&
      store.settings.policy.saving_passwords,
  );
  /** The user left, or the command did all it had to. */
  const endedWell = $derived(lastExitCode === 0 && !tab.error && !failure);
  const endedBecause = $derived.by((): string => {
    if (tab.error) return trBackend(tab.error);
    if (passwordRefused) return tr("The server refused the password");
    switch (failure?.kind) {
      case "login":
        return tr("{host} refused the login of {user}", { host: failure.host, user: failure.user });
      case "refused":
        return tr("{host} refuses connections on port {port}", { host: failure.host, port: failure.port });
      case "unreachable":
        return tr("{host} does not answer on port {port}", { host: failure.host, port: failure.port });
      case "name":
        return tr("The host name {host} cannot be found", { host: failure.host });
    }
    if (neverConnected) return tr("Could not connect to {title}", { title: tab.title });
    if (endedWell) return tr("Session ended");
    return lastExitCode
      ? tr("Session disconnected (exit {code})", { code: lastExitCode })
      : tr("Session disconnected");
  });

  /** Local address of the SOCKS proxy that this tab runs. */
  const proxyAddress = $derived(
    isProxyTab(tab) && tab.launch?.kind === "tool"
      ? `127.0.0.1:${tab.launch.arg ?? "1080"}`
      : null,
  );

  const pendingPasteLines = $derived(
    pendingPasteText ? pendingPasteText.replace(/\r\n/g, "\n").replace(/[\r\n]$/, "").split(/\r|\n/).length : 0,
  );
  const compiledHighlights = $derived(
    compileHighlightRules(store.settings.highlight_builtin_enabled, [
      ...store.settings.highlight_rules,
      ...(connDetail?.highlight_rules ?? []),
    ]),
  );

  // Remote host monitoring bar (SSH sessions only)
  const canMonitor = $derived(
    !hideMonitoringBar && tab.protocol === "ssh" && Boolean(tab.connectionId),
  );
  let monitoringActive = $state(false);
  let monitoringError = $state<string | null>(null);
  let metrics = $state<Extract<MonitoringEventDto, { type: "update" }> | null>(null);
  let sysInfo = $state<Extract<MonitoringEventDto, { type: "system_info" }> | null>(null);
  let detailLoaded = $state(false);
  let autoMonitoredSession: string | null = null;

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
    const sid = tab.sessionId;
    if (monitoringActive) {
      monitoringActive = false;
      monitoringError = null;
      await stopMonitoring(sid);
      requestAnimationFrame(() => syncSize());
      return;
    }

    monitoringActive = true;
    monitoringError = null;
    try {
      await startMonitoring(sid, tab.connectionId, (ev) => {
        // The monitor of a session that has been replaced by Reconnect.
        if (sid !== tab.sessionId) return;
        switch (ev.type) {
          case "update":
            metrics = ev;
            monitoringError = null;
            break;
          case "system_info":
            sysInfo = ev;
            break;
          case "error": {
            monitoringError = trBackend(ev.message);
            const low = ev.message.toLowerCase();
            if (
              low.includes("permission denied") ||
              low.includes("authentication failed") ||
              low.includes("publickey") ||
              low.includes("host key verification failed") ||
              low.includes("exit status: 255") ||
              low.includes("status: 255") ||
              // The same on Windows.
              low.includes("exit code: 255")
            ) {
              monitoringActive = false;
              void stopMonitoring(sid);
            }
            break;
          }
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

  async function applyTerminalColorTheme(themeName: string): Promise<void> {
    if (!term) return;
    const palette = await resolveTerminalTheme(themeName, store.isDark);
    if (!palette || !term) return;
    const bg = connDetail?.theme_bg?.trim() || groupColors.background || palette.background;
    // Those of the theme are made for its own background.
    const own = bg !== palette.background;
    const fg =
      connDetail?.theme_fg?.trim() ||
      groupColors.foreground ||
      (own ? seenOn(bg, palette.foreground, "#e4e4e7", "#18181b") : palette.foreground);
    const cursor =
      connDetail?.theme_cursor?.trim() || groupColors.cursor || (own ? seenOn(bg, palette.cursor, fg) : palette.cursor);
    terminalBg = bg;
    term.options.theme = {
      background: bg,
      foreground: fg,
      cursor,
      cursorAccent: bg,
      selectionBackground: "rgba(47, 109, 246, 0.35)",
      black: palette.black,
      red: palette.red,
      green: palette.green,
      yellow: palette.yellow,
      blue: palette.blue,
      magenta: palette.magenta,
      cyan: palette.cyan,
      white: palette.white,
      brightBlack: palette.brightBlack,
      brightRed: palette.brightRed,
      brightGreen: palette.brightGreen,
      brightYellow: palette.brightYellow,
      brightBlue: palette.brightBlue,
      brightMagenta: palette.brightMagenta,
      brightCyan: palette.brightCyan,
      brightWhite: palette.brightWhite,
    };
  }

  function sendInput(sessionId: string, data: string): void {
    writePty(sessionId, data).catch((err) => {
      // What is typed after the end of the session has nowhere to go.
      if (tab.status === "exited") return;
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    });
  }

  function sendPasteToPty(text: string): void {
    if (!tab.sessionId || !text) return;
    sendInput(tab.sessionId, pasted(text, term?.modes.bracketedPasteMode ?? false));
    store.broadcastPaste(tab.id, text);
  }

  function requestPaste(text: string): void {
    if (!text) return;
    if (store.asksBeforePaste(tab.id) && /[\r\n]/.test(text)) {
      pendingPasteText = text;
      return;
    }
    sendPasteToPty(text);
  }

  async function readClipboardText(): Promise<string> {
    let text = "";
    try {
      text = await readTextNative();
    } catch {
      // Fallback to WebView clipboard API below.
    }
    if (!text && typeof navigator !== "undefined" && navigator.clipboard?.readText) {
      try {
        text = await navigator.clipboard.readText();
      } catch {
        // Ignore clipboard read denial.
      }
    }
    return text;
  }

  async function copySelection(): Promise<void> {
    ctxMenu = null;
    const sel = term?.getSelection() ?? "";
    if (!sel) return;
    let copied = false;
    try {
      await copyTextNative(sel);
      copied = true;
    } catch {
      // Fallback below.
    }
    if (!copied && typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
      try {
        await navigator.clipboard.writeText(sel);
        copied = true;
      } catch {
        // Ignore denial.
      }
    }
    if (copied) {
      store.showToast(tr("Copied to clipboard"));
    }
    requestAnimationFrame(() => term?.focus());
  }

  async function pasteFromClipboard(): Promise<void> {
    ctxMenu = null;
    if (tab.status !== "connected") return;
    const text = await readClipboardText();
    if (text) {
      requestPaste(text);
    }
    requestAnimationFrame(() => term?.focus());
  }

  function selectAllTerminal(): void {
    ctxMenu = null;
    term?.selectAll();
    requestAnimationFrame(() => term?.focus());
  }

  function clearTerminalView(): void {
    ctxMenu = null;
    term?.clear();
    requestAnimationFrame(() => term?.focus());
  }

  function openFind(): void {
    ctxMenu = null;
    if (!term) return;
    const selected = term.getSelection();
    find = {
      term,
      initial: find || /[\r\n]/.test(selected) ? "" : selected,
      count: (find?.count ?? 0) + 1,
    };
  }

  function closeFind(): void {
    find = null;
    requestAnimationFrame(() => term?.focus());
  }

  async function takeScreenshot(): Promise<void> {
    ctxMenu = null;
    if (!term) return;
    try {
      const buffer = term.buffer.active;
      const rows = term.rows;
      const cols = term.cols;
      const startRow = buffer.viewportY;
      const fontSize = store.settings.terminal_font_size || 12;
      const fontFamily = store.settings.terminal_font_family || "Monospace";
      const bg = terminalBg || "#111113";
      const fg = term.options.theme?.foreground || "#e4e4e7";

      const dpr = 2;
      const padX = 18;
      const padY = 16;
      const lineHeight = Math.round(fontSize * 1.38);

      const measureCanvas = document.createElement("canvas");
      const mctx = measureCanvas.getContext("2d");
      if (!mctx) throw new Error("Canvas 2D context unavailable");
      mctx.font = `${fontSize}px ${fontFamily}, monospace`;
      const charWidth = mctx.measureText("M").width || fontSize * 0.6;

      const width = Math.max(480, Math.ceil(cols * charWidth + padX * 2));
      const height = Math.max(200, Math.ceil(rows * lineHeight + padY * 2));

      const canvas = document.createElement("canvas");
      canvas.width = width * dpr;
      canvas.height = height * dpr;
      const ctx = canvas.getContext("2d");
      if (!ctx) throw new Error("Canvas 2D context unavailable");

      ctx.scale(dpr, dpr);
      ctx.fillStyle = bg;
      ctx.fillRect(0, 0, width, height);

      ctx.font = `${fontSize}px ${fontFamily}, monospace`;
      ctx.fillStyle = fg;
      ctx.textBaseline = "top";

      for (let r = 0; r < rows; r++) {
        const line = buffer.getLine(startRow + r);
        if (!line) continue;
        const text = line.translateToString(true);
        if (text) {
          ctx.fillText(text, padX, padY + r * lineHeight);
        }
      }

      const dataUrl = canvas.toDataURL("image/png");
      const ts = new Date().toISOString().replace(/[:.]/g, "-").slice(0, 19);
      const safeTitle = tab.title.replace(/[^a-zA-Z0-9-_]+/g, "-").replace(/^-+|-+$/g, "") || "terminal";
      const savedPath = await saveTerminalScreenshot(`nook-${safeTitle}-${ts}.png`, dataUrl);
      if (store.settings.ui_screenshot_preview) {
        store.screenshotPreview = { path: savedPath, dataUrl };
        return;
      }
      store.showToast(tr("Screenshot saved: {savedPath}", { savedPath }));
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    }
    requestAnimationFrame(() => term?.focus());
  }

  async function handleRightClick(e: MouseEvent): Promise<void> {
    e.preventDefault();
    if (store.settings.terminal_right_click_pastes && tab.status === "connected") {
      ctxMenu = null;
      const text = await readClipboardText();
      if (text) requestPaste(text);
      return;
    }
    const vw = typeof window !== "undefined" ? window.innerWidth : 1280;
    const vh = typeof window !== "undefined" ? window.innerHeight : 800;
    const x = Math.min(Math.max(8, e.clientX), Math.max(8, vw - 210));
    const y = Math.min(Math.max(8, e.clientY), Math.max(8, vh - 290));
    ctxMenu = { x, y, hasSelection: Boolean(term?.hasSelection()) };
  }

  function confirmPendingPaste(): void {
    const text = pendingPasteText;
    pendingPasteText = null;
    if (text) sendPasteToPty(text);
    requestAnimationFrame(() => term?.focus());
  }

  function cancelPendingPaste(): void {
    pendingPasteText = null;
    requestAnimationFrame(() => term?.focus());
  }

  /** Links come from the remote host: only web pages open, and only on purpose. */
  function openLink(e: MouseEvent, uri: string): void {
    if (!(store.platform === "macos" ? e.metaKey : e.ctrlKey)) return;
    if (!/^https?:\/\//i.test(uri)) {
      store.showToast(tr("Only http and https links can be opened"), "error");
      return;
    }
    openExternalUrl(uri).catch((err) => {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    });
  }

  const linkEvents = {
    hover: (_e: MouseEvent, uri: string): void => {
      hoveredLink = uri;
    },
    leave: (): void => {
      hoveredLink = null;
    },
  };

  let silenceTimer: ReturnType<typeof setTimeout> | undefined;

  /** The activity monitor of the tab, called for every output. */
  function watchOutput(): void {
    clearTimeout(silenceTimer);
    if (replaying) return;
    if (tab.activityMonitorMode === "activity" && !visible) {
      store.raiseActivityAlert(tab);
    } else if (tab.activityMonitorMode === "silence") {
      silenceTimer = setTimeout(() => {
        if (visible || tab.activityMonitorMode !== "silence" || tab.status === "exited") return;
        store.raiseActivityAlert(tab);
      }, store.settings.activity_silence_timeout_secs * 1000);
    }
  }

  $effect(() => {
    if (visible) untrack(() => store.clearActivityAlert(tab.id));
  });

  function syncSize(): void {
    if (!term || !fitAddon || !visible || !tab.sessionId) return;
    const { viewportY, baseY } = term.buffer.active;
    try {
      fitAddon.fit();
      if (viewportY === baseY) term.scrollToBottom();
      if (term.cols > 0 && term.rows > 0) {
        // A session that has just ended has no size to keep.
        resizePty(tab.sessionId, term.cols, term.rows).catch(() => {});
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
      // For the widths of characters.
      allowProposedApi: true,
      cursorBlink: s.terminal_cursor_blink.toLowerCase() !== "off",
      cursorStyle: mapCursorStyle(s.terminal_cursor_shape),
      fontFamily: `${s.terminal_font_family}, "SF Mono", "JetBrains Mono", Menlo, Consolas, monospace`,
      fontSize: s.terminal_font_size || 13,
      lineHeight: 1.25,
      macOptionIsMeta: s.terminal_option_is_meta,
      // Keeps every theme readable, such as a dark blue path on black.
      minimumContrastRatio: 4.5,
      scrollback: s.terminal_scrollback_lines || 10000,
      // Links whose text is not their address.
      linkHandler: { activate: openLink, ...linkEvents },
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
    useCharWidths(term);
    term.loadAddon(fitAddon);
    term.loadAddon(new WebLinksAddon(openLink, linkEvents));
    // Unless keys are meant for the session, those of the app go on to its own handler.
    term.attachCustomKeyEventHandler((e) => {
      if (e.type !== "keydown") return true;
      const copies = e.code === "KeyC" && e.ctrlKey && e.shiftKey && !e.altKey && !e.metaKey;
      if (copies && store.platform !== "macos" && term?.hasSelection()) {
        e.preventDefault();
        void copySelection();
        return false;
      }
      return !store.takesKeyFromTerminal(e);
    });
    term.open(containerEl);
    term.onTitleChange((title) => remoteFolder.onTitle(title));
    term.parser.registerOscHandler(7, (uri) => {
      remoteFolder.onReport(uri);
      return true;
    });
    void applyTerminalColorTheme(s.terminal_color_theme);

    const onHostPaste = (e: ClipboardEvent): void => {
      if (tab.status === "exited" || !store.asksBeforePaste(tab.id)) return;
      const text = e.clipboardData?.getData("text/plain") ?? "";
      if (text && /[\r\n]/.test(text)) {
        e.preventDefault();
        e.stopPropagation();
        pendingPasteText = text;
      }
    };
    containerEl.addEventListener("paste", onHostPaste, true);
    removePasteListener = () => containerEl?.removeEventListener("paste", onHostPaste, true);

    const whole = wholeCharacters();
    term.onData((typed) => {
      const sid = activeSessionId ?? tab.sessionId;
      // The questions in old output were answered when it was new.
      if (!sid || replaying) return;
      const data = whole(typed);
      if (!data) return;
      sendInput(sid, data);
      const paste = textOfPaste(data);
      if (paste !== null) store.broadcastPaste(tab.id, paste);
      // The other terminals give their own answers.
      else if (!isTerminalReply(data)) store.broadcastInput(tab.id, data);
    });

    unregisterHandle = store.registerTerminalHandle(tab.id, {
      getSelection: () => term?.getSelection() ?? "",
      openFind,
      marksPaste: () => term?.modes.bracketedPasteMode ?? false,
      getView,
      getScreen,
      getPlace: () =>
        term ? { column: term.buffer.active.cursorX, cols: term.cols, rows: term.rows } : undefined,
      getOutput: () => {
        if (!term) return "";
        const buf = term.buffer.active;
        const lines: string[] = [];
        for (let i = 0; i < buf.length; i += 1) {
          const line = buf.getLine(i);
          if (!line) continue;
          // A long line goes on in the next rows, up to its last column.
          const goesOn = buf.getLine(i + 1)?.isWrapped ?? false;
          const text = line.translateToString(!goesOn);
          if (line.isWrapped && lines.length > 0) lines[lines.length - 1] += text;
          else lines.push(text);
        }
        return lines.join("\n").trimEnd();
      },
    });

    term.onSelectionChange(() => {
      if (store.settings.terminal_copy_on_select && !find && term?.hasSelection()) {
        const text = term.getSelection();
        if (text) {
          void navigator.clipboard?.writeText(text);
        }
      }
    });

    let exitHandledFor: string | null = null;

    /** Every so many pieces, says how far the terminal is. The backend waits after 128. */
    const REPORT = 16;

    const writeChunk = (dataB64: string, seq = -1) => {
      if (!term) return;
      watchOutput();
      const bytes = decodeBase64ToBytes(dataB64);
      const decodedText = displayDecoder.decode(bytes, { stream: true });
      hasOutput = true;
      if (tab.status === "connecting") loginOutput = (loginOutput + decodedText).slice(-8000);
      const sid = activeSessionId;
      const shown = sid && seq % REPORT === 0 ? () => ptyShown(sid, seq + 1) : undefined;
      if (compiledHighlights.length > 0) {
        // Never the bytes as they came: a character may be split between two chunks.
        term.write(textEncoder.encode(applyTerminalHighlights(decodedText, compiledHighlights)), shown);
      } else {
        term.write(bytes, shown);
      }
    };

    /** Looks in the last lines for the message of a tool whose sign-in has expired. */
    const offerSignIn = () => {
      if (!connection || !isCloudProtocol(connection.protocol)) return;
      // Written before the last lines are on the screen of the terminal.
      term?.write("", () => {
        const buffer = term?.buffer.active;
        if (!buffer || !connection) return;
        const lines: string[] = [];
        for (let y = Math.max(0, buffer.length - 200); y < buffer.length; y += 1) {
          const line = buffer.getLine(y);
          const text = line?.translateToString(true) ?? "";
          if (line?.isWrapped) lines[lines.length - 1] = (lines.at(-1) ?? "") + text;
          else lines.push(text);
        }
        const output = lines.filter((l) => l.trim()).slice(-15).join("\n");
        void cloudSignIn(connection.id, output)
          .then((found) => (signIn = found && { ...found, output }))
          .catch(() => {});
      });
    };

    const handleExit = (exitedSid: string, exitCode: number | null) => {
      if (exitHandledFor === exitedSid) return;
      exitHandledFor = exitedSid;
      lastExitCode = exitCode;
      neverConnected = tab.status === "connecting" && exitCode !== 0;
      failure = neverConnected ? sshFailure(loginOutput) : null;
      store.markSessionExited(exitedSid);
      if (monitoringActive) {
        monitoringActive = false;
        void stopMonitoring(exitedSid);
      }
      if (store.settings.terminal_close_on_clean_exit && exitCode === 0) {
        void store.closeTab(tab.id, true, false);
        return;
      }
      if (exitCode !== 0) offerSignIn();
      const ended = exitCode
        ? tr("Session ended (exit {code})", { code: exitCode })
        : tr("Session ended");
      term?.writeln(`\r\n\x1b[90m[${ended}]\x1b[0m`);
    };

    activeSessionId = sessionId;
    // What comes before the session is attached is in what it replays.
    held = [];

    unlistenData = await onPtyData((ev) => {
      if (ev.session_id !== activeSessionId) return;
      if (held) held.push(ev);
      else writeChunk(ev.data_b64, ev.seq);
    });

    unlistenExit = await onPtyExit((ev) => {
      if (ev.session_id === activeSessionId) {
        handleExit(ev.session_id, ev.exit_code);
      }
    });

    unlistenReady = await onPtyReady((sid) => {
      if (sid === activeSessionId) store.markSessionReady(sid);
    });

    const attachToSession = async (sid: string) => {
      try {
        held ??= [];
        const snap = await attachPty(sid);
        if (snap.replay) {
          await replay(snap.chunks_b64, writeChunk);
        } else {
          for (const chunk of snap.chunks_b64) writeChunk(chunk);
        }
        const late = held;
        held = null;
        for (const ev of late) {
          if (ev.seq >= snap.next_seq) writeChunk(ev.data_b64, ev.seq);
        }
        if (snap.ready) store.markSessionReady(sid);
        if (snap.exited) {
          handleExit(sid, snap.exit_code);
        }
      } catch {
        // Non-fatal if session already closed before mount completed.
        const late = held ?? [];
        held = null;
        for (const ev of late) writeChunk(ev.data_b64, ev.seq);
      }
    };

    attachHelper = attachToSession;
    await attachToSession(sessionId);

    if (tab.connectionId && isTauriRuntime()) {
      try {
        connDetail = await getConnectionDetail(tab.connectionId);
        void applyTerminalColorTheme(store.settings.terminal_color_theme);
      } catch {
        // Non-fatal if connection detail cannot be loaded.
      }
    }

    detailLoaded = true;

    resizeObserver = new ResizeObserver(() => {
      syncSize();
    });
    resizeObserver.observe(containerEl);

    requestAnimationFrame(() => {
      syncSize();
      if (visible && focused) term?.focus();
    });
  });

  /** Output that came while what was before it is still being shown. */
  let held: PtyDataEvent[] | null = null;
  /** Old output is being shown again. */
  let replaying = false;

  /** Shows the output that a session had in another window. */
  async function replay(chunks: string[], write: (chunk: string) => void): Promise<void> {
    const t = term;
    if (!t) return;
    const view = store.takeMovedView(tab.id);
    const writeAll = (before: string): Promise<void> => {
      if (before) t.write(before);
      for (const chunk of chunks) write(chunk);
      return new Promise((done) => t.write("", done));
    };
    replaying = true;
    try {
      // The cursor movements in it are for the size it had.
      if (view) t.resize(view.cols, view.rows);
      await writeAll("");
      if (view?.alternate && t.buffer.active.type !== "alternate") {
        // The start of the full-screen program is no longer in what is kept.
        t.reset();
        await writeAll("\x1b[?1049h");
      }
      if (view?.modes) await new Promise<void>((done) => t.write(view.modes, done));
    } finally {
      replaying = false;
    }
    syncSize();
  }

  function getView(): TerminalViewState | undefined {
    if (!term) return undefined;
    const m = term.modes;
    const mouse = { none: "", x10: "9", vt200: "1000", drag: "1002", any: "1003" }[m.mouseTrackingMode];
    const modes = [
      m.applicationCursorKeysMode && "\x1b[?1h",
      m.applicationKeypadMode && "\x1b=",
      m.bracketedPasteMode && "\x1b[?2004h",
      m.sendFocusMode && "\x1b[?1004h",
      mouse && `\x1b[?${mouse}h\x1b[?1006h`,
    ];
    return {
      cols: term.cols,
      rows: term.rows,
      alternate: term.buffer.active.type === "alternate",
      modes: modes.filter(Boolean).join(""),
    };
  }

  function getScreen(): string {
    const view = getView();
    if (!term || !view) return "";
    const buffer = term.buffer.active;
    const lines: string[] = [];
    for (let row = 0; row < term.rows; row += 1) {
      lines.push(buffer.getLine(buffer.baseY + row)?.translateToString(true) ?? "");
    }
    // Colors are lost; what the program draws next has them.
    const text = lines.map((line, row) => `\x1b[${row + 1};1H${line}`).join("");
    const cursor = `\x1b[${buffer.cursorY + 1};${buffer.cursorX + 1}H`;
    return `${view.alternate ? "\x1b[?1049h" : ""}${text}${cursor}`;
  }

  const remoteFolder = new RemoteFolder();
  /** Files are being dragged over the terminal. */
  let dropping = $state(false);
  let droppingTimer: ReturnType<typeof setTimeout> | undefined;

  function onFilesOver(e: DragEvent): void {
    if (tab.protocol !== "ssh" || tab.launch?.kind === "local" || !hasFiles(e)) return;
    e.preventDefault();
    e.stopPropagation();
    if (e.dataTransfer) e.dataTransfer.dropEffect = "copy";
    dropping = true;
    // It comes again and again until the pointer leaves, which not every web view tells well.
    clearTimeout(droppingTimer);
    droppingTimer = setTimeout(() => (dropping = false), 400);
  }

  function onFilesDropped(e: DragEvent): void {
    if (!dropping || !hasFiles(e)) return;
    e.preventDefault();
    e.stopPropagation();
    dropping = false;
    if (!connection) {
      store.showToast(tr("Save this server as a connection to send files to it"), "error");
      return;
    }
    // Such a terminal is in a container, and SFTP would put the files on the server around it.
    if (/\b(pct (enter|exec)|qm terminal|(docker|podman|kubectl) .*exec)\b/.test(connDetail?.ssh_startup_command ?? "")) {
      store.showToast(tr("Files cannot be sent here: this terminal is inside a container or VM of the server"), "error");
      return;
    }
    const dropped = entriesOfDrop(e);
    if (dropped.length > 0) void sendDroppedFiles(connection, remoteFolder.sftpPath, dropped);
  }

  let attachHelper: ((sid: string) => Promise<void>) | null = null;

  async function handleReconnect(): Promise<void> {
    if (reconnecting) return;
    reconnecting = true;
    signIn = null;
    showExitDetails = false;
    try {
      await store.reconnectTab(tab.id);
    } finally {
      reconnecting = false;
    }
  }

  async function retryWithPassword(e: Event): Promise<void> {
    e.preventDefault();
    if (reconnecting || !connection || !newPassword) return;
    reconnecting = true;
    try {
      await store.retryWithPassword(tab.id, connection, newPassword);
    } finally {
      reconnecting = false;
    }
  }

  /** The field takes the focus only in the terminal the user is working in. */
  function focusIfActive(field: HTMLInputElement): void {
    if (untrack(() => visible && focused)) field.focus();
  }

  // Starts the monitor by itself once the login is over, also after Reconnect.
  $effect(() => {
    const sid = tab.sessionId;
    if (!sid || !canMonitor || !detailLoaded || tab.status !== "connected") return;
    const override = connDetail?.monitoring_override;
    const wanted =
      override === "enabled" || (override !== "disabled" && store.settings.monitoring_enabled);
    if (!wanted || autoMonitoredSession === sid) return;
    autoMonitoredSession = sid;
    untrack(() => {
      if (!monitoringActive) void toggleMonitoring();
    });
  });

  // Re-attach seamlessly when the same tab is reconnected with a new PTY sessionId, preserving scrollback.
  $effect(() => {
    const nextSid = tab.sessionId ?? null;
    if (!nextSid || !activeSessionId || nextSid === activeSessionId || !term) return;
    activeSessionId = nextSid;
    lastExitCode = null;
    hasOutput = false;
    loginOutput = "";
    neverConnected = false;
    failure = null;
    newPassword = "";
    remoteFolder.reset();
    // The monitor belonged to the previous session.
    monitoringActive = false;
    monitoringError = null;
    metrics = null;
    term.writeln(`\r\n\x1b[90m--- ${tr("Reconnected")} ---\x1b[0m\r\n`);
    void attachHelper?.(nextSid);
    requestAnimationFrame(() => {
      syncSize();
      term?.scrollToBottom();
      term?.focus();
    });
  });

  // Reactively apply Settings changes live to all open terminals!
  $effect(() => {
    const s = store.settings;
    const themeName = s.terminal_color_theme;
    const dark = store.isDark;
    if (!term) return;
    term.options.fontFamily = `${s.terminal_font_family}, "SF Mono", "JetBrains Mono", Menlo, Consolas, monospace`;
    term.options.fontSize = s.terminal_font_size || 13;
    term.options.scrollback = s.terminal_scrollback_lines || 10000;
    term.options.cursorStyle = mapCursorStyle(s.terminal_cursor_shape);
    term.options.cursorBlink = s.terminal_cursor_blink.toLowerCase() !== "off";
    term.options.macOptionIsMeta = s.terminal_option_is_meta;
    void dark;
    void groupColors;
    void applyTerminalColorTheme(themeName);
    requestAnimationFrame(() => syncSize());
  });

  // The colors of the connection itself, after it was edited.
  const saved = $derived(store.connections.find((c) => c.id === tab.connectionId));
  let savedBefore: typeof saved;
  $effect(() => {
    const now = saved;
    if (now === savedBefore) return;
    const first = !savedBefore;
    savedBefore = now;
    if (!now || first || !isTauriRuntime()) return;
    getConnectionDetail(now.id)
      .then((detail) => {
        if (!connDetail) return;
        const { theme_bg, theme_fg, theme_cursor } = detail;
        connDetail = { ...connDetail, theme_bg, theme_fg, theme_cursor };
        return applyTerminalColorTheme(store.settings.terminal_color_theme);
      })
      .catch(() => {});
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
    if (monitoringActive && tab.sessionId) {
      void stopMonitoring(tab.sessionId);
    }
    clearTimeout(silenceTimer);
    clearTimeout(droppingTimer);
    resizeObserver?.disconnect();
    removePasteListener?.();
    unregisterHandle?.();
    unlistenData?.();
    unlistenExit?.();
    unlistenReady?.();
    term?.dispose();
  });
</script>

<svelte:window
  onpointerdown={() => {
    if (ctxMenu) ctxMenu = null;
  }}
  onkeydowncapture={(e) => {
    // Before the terminal, which would keep the key for itself.
    if (e.key !== "Escape" || !ctxMenu) return;
    e.preventDefault();
    e.stopPropagation();
    ctxMenu = null;
  }}
/>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class={["terminal-pane", !visible && "hidden"]}
  ondragover={onFilesOver}
  ondrop={onFilesDropped}
  style={terminalBg ? `background: ${terminalBg}` : undefined}
>
  {#if proxyAddress && tab.status === "connected"}
    <div class="proxy-bar" role="status">
      <span>{#each rich("SOCKS5 proxy ready on <1>{proxyAddress}</1>", { proxyAddress }) as part}{#if part.tag === 1}<code>{part.text}</code>{:else}{part.text}{/if}{/each}</span>
      <button
        type="button"
        class="bar-btn"
        onclick={() => void store.copyText(tr("proxy address"), proxyAddress)}
      >
        {tr("Copy Address")}
      </button>
      <span class="proxy-hint">
        {tr("Set it as the SOCKS5 proxy in your browser or app. Only traffic sent to this proxy goes through the server.")}
      </span>
    </div>
  {/if}

  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="terminal-host"
    bind:this={containerEl}
    oncontextmenu={(e) => void handleRightClick(e)}
  ></div>

  {#if tab.status === "connecting" && !hasOutput}
    <div class="waiting" role="status">
      <span class="waiting-spin" aria-hidden="true"></span>
      {tr("Connecting to {title}…", { title: tab.title })}
    </div>
  {/if}

  {#if dropping}
    <div class="drop-hint">
      <span>{tr("Drop to send to {name}", { name: tab.title })}</span>
    </div>
  {/if}

  {#if find}
    <TerminalFindBar
      term={find.term}
      initial={find.initial}
      focusCount={find.count}
      onclose={closeFind}
    />
  {/if}

  {#if hoveredLink}
    <div class="link-hint">
      {tr("{modifier}+click to open {hoveredLink}", { modifier: store.platform === "macos" ? "⌘" : tr("Ctrl"), hoveredLink })}
    </div>
  {/if}

  {#if canMonitor && tab.status === "connected"}
    <div class="monitor-bar">
      <button
        class={["mon-toggle", monitoringActive && "active"]}
        title={monitoringActive ? tr("Stop remote host monitoring") : tr("Start remote host monitoring")}
        onclick={() => void toggleMonitoring()}
      >
        <span class={["mon-dot", monitoringActive && "live"]}></span>
        {tr("Monitor")}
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

          {#if store.settings.monitoring_show_load && metrics.has_load}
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
            {tr("{hostname} · up {uptime}", { hostname: sysInfo.hostname || metrics.os_type, uptime: formatUptime(sysInfo.uptime_secs) })}
          </span>
        {/if}
      {:else if monitoringActive && monitoringError}
        <span class="mon-note err" title={monitoringError}>{monitoringError}</span>
      {:else if monitoringActive}
        <span class="mon-note">{tr("Collecting host metrics…")}</span>
      {:else if monitoringError}
        <span class="mon-note err" title={monitoringError}>{monitoringError}</span>
      {:else}
        <span class="mon-note">{tr("Click Monitor for live CPU / RAM / Load / Disk / Net")}</span>
      {/if}
    </div>
  {/if}

  {#if tab.status === "exited"}
    <div class={["exited-bar", endedWell && "well"]}>
      <div class="exited-left">
        <span>{endedBecause}</span>
        {#if tab.commandPreview}
          <button
            type="button"
            class="details-link"
            onclick={() => (showExitDetails = !showExitDetails)}
          >
            {showExitDetails ? tr("Hide Details") : tr("Details")}
          </button>
        {/if}
        {#if showExitDetails && tab.commandPreview}
          <code class="exited-cmd">{tab.commandPreview}</code>
        {/if}
      </div>
      <div class="exited-actions">
        {#if canRetypePassword}
          <form class="retype" onsubmit={retryWithPassword}>
            <input
              type="password"
              autocomplete="off"
              aria-label={tr("New password")}
              placeholder={tr("New password")}
              title={tr("It replaces the stored one")}
              bind:value={newPassword}
              {@attach focusIfActive}
            />
            <button type="submit" class="bar-btn primary" disabled={reconnecting || !newPassword}>
              {tr("Save and Retry")}
            </button>
          </form>
        {/if}
        {#if signIn && connection}
          <button
            type="button"
            class="bar-btn primary"
            title={signIn.command}
            onclick={() => {
              if (connection && signIn) void store.openConnectionTool(connection, "cloud_sign_in", signIn.output);
            }}
          >
            {tr("Sign In to {provider}", { provider: signIn.provider })}
          </button>
        {/if}
        <button
          type="button"
          class={["bar-btn", !signIn && !canRetypePassword && "primary"]}
          disabled={reconnecting}
          onclick={() => void handleReconnect()}
        >
          {reconnecting ? tr("Reconnecting…") : tr("Reconnect")}
        </button>
        {#if connection && neverConnected}
          <button type="button" class="bar-btn" onclick={() => (store.diagnosing = connection)}>
            {tr("Diagnose…")}
          </button>
        {/if}
        {#if connection}
          <button
            type="button"
            class="bar-btn"
            onclick={() => store.openEditConnectionModal(connection)}
          >
            {tr("Edit")}
          </button>
        {/if}
        <button type="button" class="bar-btn" onclick={() => void store.closeTab(tab.id, true)}>
          {tr("Close Tab")}
        </button>
      </div>
    </div>
  {/if}

  {#if ctxMenu}
    <div
      class="term-ctx-menu"
      role="menu"
      tabindex="-1"
      style={`left: ${ctxMenu.x}px; top: ${ctxMenu.y}px;`}
      onpointerdown={(e) => e.stopPropagation()}
      oncontextmenu={(e) => e.preventDefault()}
    >
      <button
        type="button"
        role="menuitem"
        class="tctx-item"
        disabled={!ctxMenu.hasSelection}
        onclick={() => void copySelection()}
      >
        <i class="fa-regular fa-copy tctx-ico" aria-hidden="true"></i>
        <span>{tr("Copy")}</span>
      </button>
      <button
        type="button"
        role="menuitem"
        class="tctx-item"
        disabled={tab.status === "exited"}
        onclick={() => void pasteFromClipboard()}
      >
        <i class="fa-regular fa-paste tctx-ico" aria-hidden="true"></i>
        <span>{tr("Paste")}</span>
      </button>
      <button
        type="button"
        role="menuitem"
        class="tctx-item"
        onclick={selectAllTerminal}
      >
        <i class="fa-solid fa-highlighter tctx-ico" aria-hidden="true"></i>
        <span>{tr("Select All")}</span>
      </button>
      <button type="button" role="menuitem" class="tctx-item" onclick={openFind}>
        <i class="fa-solid fa-magnifying-glass tctx-ico" aria-hidden="true"></i>
        <span>{tr("Find…")}</span>
      </button>
      <button
        type="button"
        role="menuitem"
        class="tctx-item"
        onclick={clearTerminalView}
      >
        <i class="fa-solid fa-eraser tctx-ico" aria-hidden="true"></i>
        <span>{tr("Clear Terminal")}</span>
      </button>

      <div class="tctx-sep"></div>

      <button
        type="button"
        role="menuitem"
        class="tctx-item"
        onclick={() => void takeScreenshot()}
      >
        <i class="fa-solid fa-camera tctx-ico" aria-hidden="true"></i>
        <span>{tr("Take Screenshot")}</span>
      </button>

      <div class="tctx-sep"></div>

      <button
        type="button"
        role="menuitem"
        class="tctx-item"
        onclick={() => {
          ctxMenu = null;
          store.toggleSplit("right");
        }}
      >
        <i class="fa-solid fa-table-columns tctx-ico" aria-hidden="true"></i>
        <span>{tr("Split Right")}</span>
      </button>
      <button
        type="button"
        role="menuitem"
        class="tctx-item"
        onclick={() => {
          ctxMenu = null;
          store.toggleSplit("down");
        }}
      >
        <i class="fa-solid fa-grip-lines tctx-ico" aria-hidden="true"></i>
        <span>{tr("Split Down")}</span>
      </button>
    </div>
  {/if}

  {#if pendingPasteText !== null}
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="paste-backdrop" {@attach paneModalFocus} onclick={cancelPendingPaste}>
      <div
        class="paste-modal"
        role="dialog"
        aria-modal="true"
        aria-label={tr("Confirm multi-line paste")}
        tabindex="-1"
        onclick={(e) => e.stopPropagation()}
        onkeydown={(e) => {
          if (e.key === "Escape") cancelPendingPaste();
        }}
      >
        <div class="paste-head">
          <strong>{tr("Paste {pendingPasteLines} lines into {title}?", { pendingPasteLines, title: tab.title })}</strong>
          <span>{tr("Multi-line text may immediately execute commands in the active shell.")}</span>
          {#each store.protectedAmong(tab.id) as target}
            <span class="paste-protected">{tr("{target} is in a protected environment.", { target })}</span>
          {/each}
        </div>
        <pre class="paste-preview">{pendingPasteText}</pre>
        <div class="paste-actions">
          <button type="button" class="paste-btn" onclick={cancelPendingPaste}>{tr("Cancel")}</button>
          <button type="button" class={["paste-btn primary", store.protectedAmong(tab.id).length > 0 && "danger"]} onclick={confirmPendingPaste}>
            {tr("Paste")}
          </button>
        </div>
      </div>
    </div>
  {/if}
</div>

<style>
  .terminal-pane {
    position: relative;
    flex: 1;
    display: flex;
    flex-direction: column;
    min-height: 0;
    min-width: 0;
    background: var(--bg-app);
  }

  .proxy-bar {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 4px 10px;
    padding: 6px 12px;
    background: var(--bg-surface);
    border-bottom: 1px solid var(--border-subtle);
    font-size: 12px;
    color: var(--text-primary);
  }

  .proxy-bar code {
    font-family: var(--font-mono);
    font-size: 11.5px;
    user-select: text;
    -webkit-user-select: text;
  }

  .proxy-hint {
    color: var(--text-muted);
  }

  .link-hint {
    position: absolute;
    left: 8px;
    bottom: 38px;
    z-index: 30;
    max-width: calc(100% - 16px);
    padding: 3px 8px;
    border-radius: 6px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 11.5px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    pointer-events: none;
  }

  .term-ctx-menu {
    position: fixed;
    z-index: 120;
    min-width: 192px;
    padding: 5px;
    border-radius: 10px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    box-shadow: 0 16px 40px rgba(0, 0, 0, 0.62);
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .tctx-item {
    width: 100%;
    padding: 6px 10px;
    border-radius: 6px;
    border: none;
    background: transparent;
    color: var(--text-primary);
    font-size: 12.5px;
    display: flex;
    align-items: center;
    gap: 9px;
    text-align: left;
    cursor: pointer;
    transition: background-color 90ms ease, color 90ms ease;
  }

  .tctx-item:hover:not(:disabled) {
    background: var(--accent-blue);
    color: #ffffff;
  }

  .tctx-item:disabled {
    opacity: 0.38;
    cursor: default;
  }

  .tctx-ico {
    width: 14px;
    text-align: center;
    font-size: 12px;
    opacity: 0.85;
  }

  .tctx-sep {
    height: 1px;
    margin: 4px 6px;
    background: var(--border-subtle);
  }

  .paste-backdrop {
    position: absolute;
    inset: 0;
    z-index: 40;
    background: rgba(0, 0, 0, 0.58);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 20px;
  }

  .paste-modal {
    width: 100%;
    max-width: 520px;
    border-radius: 10px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    box-shadow: 0 20px 50px rgba(0, 0, 0, 0.55);
    padding: 16px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .paste-head strong {
    display: block;
    font-size: 13.5px;
    color: var(--text-primary);
  }

  .paste-head span {
    display: block;
    font-size: 11.5px;
    color: var(--text-muted);
    margin-top: 3px;
  }

  .paste-preview {
    margin: 0;
    max-height: 220px;
    overflow: auto;
    padding: 10px;
    border-radius: 7px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    font-family: var(--font-mono);
    font-size: 11.5px;
    color: var(--text-primary);
    white-space: pre-wrap;
    word-break: break-all;
  }

  .paste-head .paste-protected {
    color: var(--status-red);
    font-weight: 600;
  }

  .paste-actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }

  .exited-left {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
    min-width: 0;
  }

  .details-link {
    background: transparent;
    border: none;
    color: var(--text-secondary);
    font-size: 11.5px;
    text-decoration: underline;
    cursor: pointer;
    padding: 0 2px;
  }

  .details-link:hover {
    color: var(--text-primary);
  }

  .exited-cmd {
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--text-secondary);
    background: rgba(0, 0, 0, 0.25);
    padding: 2px 6px;
    border-radius: 4px;
    word-break: break-all;
  }

  .waiting {
    position: absolute;
    top: 50%;
    left: 50%;
    transform: translate(-50%, -50%);
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 16px;
    border: 1px solid var(--border-strong);
    border-radius: 9px;
    background: var(--bg-surface);
    color: var(--text-primary);
    font-size: 13px;
    /* What is typed and clicked is for the terminal below. */
    pointer-events: none;
  }

  .waiting-spin {
    width: 15px;
    height: 15px;
    border: 2px solid var(--border-strong);
    border-top-color: var(--accent-blue);
    border-radius: 50%;
    animation: waiting-spin 0.9s linear infinite;
  }

  @keyframes waiting-spin {
    to {
      transform: rotate(360deg);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .waiting-spin {
      animation: none;
    }
  }

  .retype {
    display: flex;
    gap: 6px;
  }

  .retype input {
    width: 170px;
    padding: 4px 9px;
    border: 1px solid var(--border-strong);
    border-radius: 5px;
    background: var(--bg-app);
    color: var(--text-primary);
    font-size: 12px;
  }

  .exited-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .bar-btn.primary {
    background: var(--accent-blue);
    border-color: var(--accent-blue);
    color: #ffffff;
  }

  .bar-btn.primary:hover:not(:disabled) {
    background: var(--accent-blue-hover);
  }

  .paste-btn {
    height: 30px;
    padding: 0 13px;
    border-radius: 6px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 500;
  }

  .paste-btn.primary {
    background: var(--accent-blue);
    border-color: var(--accent-blue);
    color: #fff;
  }

  .paste-btn.danger {
    background: var(--status-red);
    border-color: var(--status-red);
  }

  .drop-hint {
    position: absolute;
    inset: 6px;
    z-index: 20;
    display: grid;
    place-items: center;
    pointer-events: none;
    font-size: 14px;
    font-weight: 600;
    color: var(--text-primary);
    background: color-mix(in srgb, var(--accent-blue) 18%, transparent);
    border: 2px dashed var(--accent-blue);
    border-radius: 10px;
  }

  .drop-hint span {
    padding: 8px 14px;
    background: var(--bg-surface);
    border-radius: 8px;
  }

  .terminal-pane.hidden {
    display: none;
  }

  .terminal-host {
    flex: 1;
    min-height: 0;
    overflow: hidden;
  }

  /* Not on the host: the fit addon ignores its padding and would make the last row too low. */
  .terminal-host :global(.xterm) {
    height: 100%;
    padding: 8px 10px 6px;
  }

  .exited-bar {
    flex-wrap: wrap;
    min-height: 34px;
    flex-shrink: 0;
    padding: 4px 14px;
    gap: 10px;
    /* Not transparent: the terminal behind has colors of its own. */
    background: color-mix(in srgb, var(--status-red) 12%, var(--bg-surface));
    border-top: 1px solid rgba(241, 92, 92, 0.35);
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 12px;
    color: var(--text-primary);
  }

  .exited-bar.well {
    background: linear-gradient(var(--bg-hover), var(--bg-hover)), var(--bg-surface);
    border-top-color: var(--border-subtle);
  }

  .bar-btn {
    padding: 4px 10px;
    border-radius: 5px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    font-size: 12px;
  }

  .bar-btn:hover {
    background: var(--bg-hover);
  }

  .monitor-bar {
    height: 30px;
    padding: 0 12px;
    background: var(--bg-chrome);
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
    background: color-mix(in srgb, var(--text-primary) 8%, transparent);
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
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--status-red);
  }
</style>
