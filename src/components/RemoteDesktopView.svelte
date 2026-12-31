<script lang="ts">
  import { tr, trBackend, trn } from "../lib/i18n.svelte";
  import { onDestroy, onMount, untrack } from "svelte";
  import {
    checkConnectionSecret,
    closeDesktopSession,
    copyTextNative,
    desktopClipboardSet,
    desktopCtrlAltDel,
    desktopKey,
    desktopMouseButton,
    desktopMouseMove,
    desktopRefresh,
    desktopSetVisible,
    desktopResize,
    desktopSetViewOnly,
    desktopTypeText,
    desktopWheel,
    readTextNative,
    startDesktopSession,
  } from "../lib/api";
  import {
    WheelNotches,
    domButtonToRdp,
    domButtonsToVncMask,
    domCodeToRdpScancode,
    domKeyToX11Keysym,
  } from "../lib/keymap";
  import { entriesOfDrop, hasFiles } from "../lib/droppedFiles";
  import { offerDroppedFiles, saveRemoteFiles } from "../lib/fileTransfers.svelte";
  import { RemoteAudio } from "../lib/remoteAudio";
  import { remoteDesktopSize } from "../lib/remoteSize";
  import { store } from "../lib/stores.svelte";
  import type { AppTab, DesktopEvent } from "../lib/types";

  let {
    tab,
    visible,
    focused = false,
  }: {
    tab: AppTab;
    visible: boolean;
    focused?: boolean;
  } = $props();

  type Phase = "auth" | "connecting" | "connected" | "disconnected";

  const cfg = $derived(tab.desktopConfig);
  const protocol = $derived(cfg?.protocol ?? "rdp");

  let phase = $state<Phase>("auth");
  let sessionId = $state<string | null>(null);
  let errorMessage = $state<string | null>(null);
  let certMismatch = $state<{
    host: string;
    port: number;
    newFingerprint: string;
    oldFingerprint: string | null;
  } | null>(null);

  // Auth form fields (initialized from tab.desktopConfig on mount)
  let username = $state("");
  let password = $state("");
  let domain = $state("");
  let ignoreCertificate = $state(false);
  let nlaEnabled = $state(true);
  let viewOnly = $state(false);
  let savePasswordToVault = $state(false);
  let vaultHasPassword = $state(false);
  let vaultBackendLabel = $state("");

  // Canvas & display state
  let rootEl = $state<HTMLDivElement | null>(null);
  let viewportEl = $state<HTMLDivElement | null>(null);
  let canvasEl = $state<HTMLCanvasElement | null>(null);
  let ctx: CanvasRenderingContext2D | null = null;
  let fbWidth = $state(1280);
  let fbHeight = $state(720);
  let scaleMode = $state<"fit" | "actual">("fit");
  let autoResize = $state(true);
  let displayControlReady = $state(false);
  let rttMs = $state<number | null>(null);
  let toolbarPinned = $state(true);
  let toolbarHover = $state(false);
  let isFullscreen = $state(false);
  let hasFrames = $state(false);
  let clipboardSyncEnabled = $state(true);
  const audio = new RemoteAudio();
  /** The mute button appears with the first sound. */
  let hasAudio = $state(false);
  /** Files on the clipboard of the remote computer. */
  let remoteFileCount = $state(0);
  let savingFiles = $state(false);
  let muted = $state(false);
  /** The failure is reported once, not for every copy on the remote side. */
  let clipboardFailureShown = false;

  const MODIFIER_CODES = new Set([
    "ControlLeft",
    "ControlRight",
    "ShiftLeft",
    "ShiftRight",
    "AltLeft",
    "AltRight",
    "MetaLeft",
    "MetaRight",
  ]);
  interface RemoteKey {
    scancode: number | null;
    extended: boolean;
    unicode: string | null;
    keysym: number | null;
  }
  /** The keys that are down on the remote side, by their code. */
  const pressedKeys = new Map<string, RemoteKey>();

  let resizeObserver: ResizeObserver | null = null;
  let resizeTimer: ReturnType<typeof setTimeout> | null = null;
  let pendingMove: { x: number; y: number; buttons: number } | null = null;
  let moveRafId: number | null = null;
  let passwordInputEl = $state<HTMLInputElement | null>(null);
  let usernameInputEl = $state<HTMLInputElement | null>(null);

  function ensureContext(): CanvasRenderingContext2D | null {
    if (!canvasEl) return null;
    if (!ctx) {
      ctx = canvasEl.getContext("2d", { alpha: false });
    }
    return ctx;
  }

  function resizeCanvas(width: number, height: number, preserve = false): void {
    if (!canvasEl || width <= 0 || height <= 0) return;
    if (canvasEl.width === width && canvasEl.height === height) {
      fbWidth = width;
      fbHeight = height;
      return;
    }

    let snapshot: HTMLCanvasElement | null = null;
    if (preserve && canvasEl.width > 0 && canvasEl.height > 0 && hasFrames) {
      snapshot = document.createElement("canvas");
      snapshot.width = canvasEl.width;
      snapshot.height = canvasEl.height;
      const snapCtx = snapshot.getContext("2d");
      snapCtx?.drawImage(canvasEl, 0, 0);
    }

    canvasEl.width = width;
    canvasEl.height = height;
    fbWidth = width;
    fbHeight = height;
    ctx = canvasEl.getContext("2d", { alpha: false });
    if (ctx) {
      ctx.fillStyle = "#0b0b0d";
      ctx.fillRect(0, 0, width, height);
      if (snapshot) {
        ctx.drawImage(snapshot, 0, 0);
      }
    }
  }

  let lastVisibleSize = { width: 1280, height: 720 };

  function desiredViewportResolution(): { width: number; height: number } {
    const rect = viewportEl?.getBoundingClientRect();
    // A hidden tab measures nothing: it keeps the size it had on screen.
    if (rect && rect.width > 0 && rect.height > 0) {
      lastVisibleSize = { width: rect.width, height: rect.height };
    }
    return remoteDesktopSize(lastVisibleSize.width, lastVisibleSize.height);
  }

  function handleFrame(buf: ArrayBuffer): void {
    if (buf.byteLength < 12) return;
    const view = new DataView(buf);
    const kind = view.getUint8(0);

    if (kind === 3) {
      hasAudio = true;
      audio.play(buf);
      return;
    }

    if (kind === 1) {
      const x = view.getUint16(2, true);
      const y = view.getUint16(4, true);
      const w = view.getUint16(6, true);
      const h = view.getUint16(8, true);
      const expected = w * h * 4;
      if (w === 0 || h === 0 || buf.byteLength < 12 + expected) return;

      if (!canvasEl) return;
      if (x + w > canvasEl.width || y + h > canvasEl.height) {
        resizeCanvas(Math.max(canvasEl.width, x + w), Math.max(canvasEl.height, y + h), true);
      }
      const context = ensureContext();
      if (!context) return;

      const pixels = new Uint8ClampedArray(buf, 12, expected);
      const img = new ImageData(pixels, w, h);
      context.putImageData(img, x, y);
      hasFrames = true;
    } else if (kind === 2 && buf.byteLength >= 14) {
      const dx = view.getUint16(2, true);
      const dy = view.getUint16(4, true);
      const w = view.getUint16(6, true);
      const h = view.getUint16(8, true);
      const sx = view.getUint16(10, true);
      const sy = view.getUint16(12, true);
      const context = ensureContext();
      if (!context || !canvasEl || w === 0 || h === 0) return;
      context.drawImage(canvasEl, sx, sy, w, h, dx, dy, w, h);
      hasFrames = true;
    }
  }

  let firstFrameRefreshTimer: ReturnType<typeof setTimeout> | null = null;
  let reconnectResizeTimer: ReturnType<typeof setTimeout> | null = null;
  /** Grows with every connection and disconnection: what an older one still reports is ignored. */
  let attempt = 0;

  /** When the window last changed size, to tell that the user has finished dragging its edge. */
  let lastViewportChange = 0;

  function scheduleResizeReconnect(width: number, height: number): void {
    if (reconnectResizeTimer) clearTimeout(reconnectResizeTimer);
    reconnectResizeTimer = setTimeout(() => {
      reconnectResizeTimer = null;
      if (!sessionId || phase !== "connected" || !visible) return;
      if (Date.now() - lastViewportChange < 1000) {
        const size = desiredViewportResolution();
        scheduleResizeReconnect(size.width, size.height);
        return;
      }
      const oldSid = sessionId;
      sessionId = null;
      attempt += 1;
      const mine = attempt;
      void closeDesktopSession(oldSid)
        .catch(() => {})
        .finally(() => {
          // Unless the user disconnected meanwhile.
          if (mine === attempt) void connect(null, false, { width, height });
        });
    }, 350);
  }

  function handleDesktopEvent(ev: DesktopEvent): void {
    switch (ev.type) {
      case "connected": {
        phase = "connected";
        errorMessage = null;
        certMismatch = null;
        if (ev.width > 0 && ev.height > 0) {
          resizeCanvas(ev.width, ev.height, hasFrames);
        }
        store.updateTabState(tab.id, { status: "connected" });
        void store.loadHistory();
        if (firstFrameRefreshTimer) clearTimeout(firstFrameRefreshTimer);
        firstFrameRefreshTimer = setTimeout(() => {
          firstFrameRefreshTimer = null;
          // Also after a first frame: servers often send a black one before the desktop is drawn.
          if (sessionId && phase === "connected") {
            void desktopRefresh(sessionId);
          }
        }, 600);
        if (protocol === "vnc" && autoResize) {
          scheduleDynamicResize();
        }
        requestAnimationFrame(() => canvasEl?.focus());
        break;
      }
      case "resolution_changed": {
        if (ev.width > 0 && ev.height > 0) {
          resizeCanvas(ev.width, ev.height, false);
        }
        break;
      }
      case "clipboard_text": {
        // The web view only lets a page write the clipboard right after a click or a key.
        if (clipboardSyncEnabled && ev.text) {
          copyTextNative(ev.text).then(
            () => (clipboardFailureShown = false),
            (err) => {
              if (clipboardFailureShown) return;
              clipboardFailureShown = true;
              store.showToast(
                tr("The remote clipboard was not copied here: {error}", { error: err instanceof Error ? err.message : String(err) }),
                "error",
              );
            },
          );
        }
        break;
      }
      case "rtt": {
        rttMs = ev.rtt_ms;
        break;
      }
      case "display_control_ready": {
        displayControlReady = true;
        if (autoResize) {
          scheduleDynamicResize();
        }
        break;
      }
      case "display_control_unavailable": {
        // A server that ignored one size still has the channel open. Without it, a change made
        // while this tab was hidden would be the last one ever asked for.
        displayControlReady = ev.layout_ignored;
        if (ev.width > 0 && ev.height > 0) {
          scheduleResizeReconnect(ev.width, ev.height);
        }
        break;
      }
      case "certificate_changed": {
        certMismatch = {
          host: ev.host,
          port: ev.port,
          newFingerprint: ev.new_fingerprint,
          oldFingerprint: ev.old_fingerprint,
        };
        errorMessage = ev.old_fingerprint
          ? tr("TLS certificate changed for {host}:{port}", { host: ev.host, port: ev.port })
          : tr("The certificate of {host}:{port} is not accepted yet", { host: ev.host, port: ev.port });
        break;
      }
      case "audio_volume": {
        audio.setVolume(Math.max(ev.left, ev.right) / 65535);
        break;
      }
      case "shared_folder_rejected": {
        store.showToast(tr("The remote computer refused the shared folder “{name}”", { name: ev.name }), "error");
        break;
      }
      case "remote_files": {
        remoteFileCount = ev.count;
        break;
      }
      case "error": {
        errorMessage = trBackend(ev.message);
        break;
      }
      case "disconnected": {
        const wasConnected = phase === "connected";
        if (ev.reason && !errorMessage) {
          errorMessage = trBackend(ev.reason);
        }
        endSession(wasConnected ? "disconnected" : "auth");
        break;
      }
    }
  }

  /** Forgets the session, which is over. */
  function endSession(next: Phase): void {
    attempt += 1;
    if (firstFrameRefreshTimer) {
      clearTimeout(firstFrameRefreshTimer);
      firstFrameRefreshTimer = null;
    }
    sessionId = null;
    heldOption = null;
    pressedKeys.clear();
    audio.close();
    hasAudio = false;
    remoteFileCount = 0;
    displayControlReady = false;
    rttMs = null;
    store.updateTabState(tab.id, { sessionId: undefined, status: "exited" });
    void store.loadHistory();
    phase = next;
  }

  let destroyed = false;

  async function connect(
    acceptedFingerprint: string | null = null,
    useVault = false,
    explicitSize?: { width: number; height: number },
  ): Promise<void> {
    if (!cfg || destroyed || phase === "connecting") return;

    attempt += 1;
    const mine = attempt;
    errorMessage = null;
    certMismatch = null;
    displayControlReady = false;
    rttMs = null;
    hasFrames = false;
    heldOption = null;
    pressedKeys.clear();
    phase = "connecting";
    store.updateTabState(tab.id, { status: "connecting" });

    const { width, height } = explicitSize ?? desiredViewportResolution();
    resizeCanvas(width, height, false);

    const typedPassword = password || null;
    const shouldUseVault = useVault || (!typedPassword && vaultHasPassword);
    const shouldSaveToVault = Boolean(cfg.connectionId && typedPassword && savePasswordToVault);

    try {
      const started = await startDesktopSession(
        {
          connection_id: cfg.connectionId,
          protocol: cfg.protocol,
          host: cfg.host,
          port: cfg.port,
          username: username.trim() || null,
          password: typedPassword,
          domain: domain.trim() || null,
          width,
          height,
          ignore_certificate: ignoreCertificate,
          accepted_fingerprint: acceptedFingerprint,
          nla_enabled: nlaEnabled,
          view_only: viewOnly,
          use_vault_credentials: shouldUseVault,
          save_password_to_vault: shouldSaveToVault,
        },
        (frame) => {
          if (mine === attempt) handleFrame(frame);
        },
        (ev) => {
          if (mine === attempt) handleDesktopEvent(ev);
        },
      );
      if (started.vault_warning) {
        store.showToast(tr("Password not saved: {vault_warning}", { vault_warning: trBackend(started.vault_warning) }), "error");
      }
      if (destroyed || mine !== attempt) {
        // The tab was closed, or the session ended, before there was a session to close.
        void closeDesktopSession(started.session_id).catch(() => {});
        return;
      }
      if (!started.vault_warning && shouldSaveToVault) {
        vaultHasPassword = true;
        savePasswordToVault = false;
        password = "";
      }
      sessionId = started.session_id;
      store.updateTabState(tab.id, {
        sessionId: started.session_id,
        commandPreview: started.target_preview,
      });
    } catch (err) {
      if (mine !== attempt) return;
      errorMessage = err instanceof Error ? err.message : String(err);
      phase = "auth";
      store.updateTabState(tab.id, { sessionId: undefined, status: "exited" });
    }
  }

  async function disconnect(): Promise<void> {
    const sid = sessionId;
    endSession("disconnected");
    if (!sid) return;
    try {
      await closeDesktopSession(sid);
      void store.loadHistory();
    } catch {
      // Ignore already-closed errors.
    }
  }

  function scheduleDynamicResize(): void {
    if (!autoResize || phase !== "connected" || !sessionId || !visible) return;
    if (protocol === "rdp" && !displayControlReady) return;
    if (resizeTimer) clearTimeout(resizeTimer);
    resizeTimer = setTimeout(() => {
      if (!sessionId || phase !== "connected" || !autoResize || !visible) return;
      const { width, height } = desiredViewportResolution();
      if (Math.abs(width - fbWidth) < 8 && Math.abs(height - fbHeight) < 8) return;
      void desktopResize(sessionId, width, height, null);
    }, 450);
  }

  function fitResolutionNow(): void {
    if (!sessionId || phase !== "connected") return;
    const { width, height } = desiredViewportResolution();
    void desktopResize(sessionId, width, height, null);
    store.showToast(tr("Requested resize to {width}×{height}", { width, height }));
  }

  function canvasCoords(e: MouseEvent): [number, number] {
    if (!canvasEl || fbWidth <= 0 || fbHeight <= 0) return [0, 0];
    const rect = canvasEl.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return [0, 0];
    const x = Math.round(((e.clientX - rect.left) / rect.width) * fbWidth);
    const y = Math.round(((e.clientY - rect.top) / rect.height) * fbHeight);
    return [
      Math.max(0, Math.min(fbWidth - 1, x)),
      Math.max(0, Math.min(fbHeight - 1, y)),
    ];
  }

  function flushPendingMove(): void {
    moveRafId = null;
    if (!pendingMove || !sessionId || phase !== "connected" || viewOnly) {
      pendingMove = null;
      return;
    }
    const { x, y, buttons } = pendingMove;
    pendingMove = null;
    void desktopMouseMove(sessionId, x, y, buttons);
  }

  function handleMouseMove(e: MouseEvent): void {
    if (!sessionId || phase !== "connected" || viewOnly) return;
    const [x, y] = canvasCoords(e);
    const buttons = protocol === "vnc" ? domButtonsToVncMask(e.buttons) : e.buttons;
    pendingMove = { x, y, buttons };
    if (moveRafId === null) {
      moveRafId = requestAnimationFrame(flushPendingMove);
    }
  }

  function handleMouseDown(e: MouseEvent): void {
    audio.resume();
    canvasEl?.focus();
    if (!sessionId || phase !== "connected" || viewOnly) return;
    e.preventDefault();
    const [x, y] = canvasCoords(e);
    const rdpBtn = domButtonToRdp(e.button);
    const vncMask = domButtonsToVncMask(e.buttons);
    sendHeldOption();
    void desktopMouseButton(sessionId, x, y, rdpBtn, true, vncMask);
  }

  function handleMouseUp(e: MouseEvent): void {
    if (!sessionId || phase !== "connected" || viewOnly) return;
    e.preventDefault();
    const [x, y] = canvasCoords(e);
    const rdpBtn = domButtonToRdp(e.button);
    const vncMask = domButtonsToVncMask(e.buttons);
    void desktopMouseButton(sessionId, x, y, rdpBtn, false, vncMask);
  }

  const wheelNotches = new WheelNotches();

  function handleWheel(e: WheelEvent): void {
    if (!sessionId || phase !== "connected" || viewOnly) return;
    e.preventDefault();
    const [x, y] = canvasCoords(e);
    const { horizontal, vertical } = wheelNotches.add(e);
    if (horizontal === 0 && vertical === 0) return;
    const vncMask = domButtonsToVncMask(e.buttons);
    void desktopWheel(sessionId, x, y, horizontal, vertical, vncMask);
  }

  function sendKey(key: RemoteKey, pressed: boolean): void {
    if (!sessionId || phase !== "connected" || viewOnly) return;
    void desktopKey(sessionId, key.scancode, key.extended, key.unicode, key.keysym, pressed);
  }

  /** Releases on the remote side the keys that are down, or those of them that `which` takes. */
  function releaseKeys(which: (code: string) => boolean = () => true): void {
    for (const [code, key] of [...pressedKeys]) {
      if (!which(code)) continue;
      sendKey(key, false);
      pressedKeys.delete(code);
    }
  }

  function releaseAllKeys(): void {
    heldOption = null;
    releaseKeys();
  }

  function remoteKeyOf(e: KeyboardEvent): RemoteKey | null {
    const none = { scancode: null, extended: false, unicode: null, keysym: null };
    if (protocol !== "rdp") {
      const keysym = domKeyToX11Keysym(e);
      return keysym === null ? null : { ...none, keysym };
    }
    const mapped = domCodeToRdpScancode(e.code);
    if (mapped) return { ...none, scancode: mapped[0], extended: mapped[1] };
    return e.key.length === 1 ? { ...none, unicode: e.key } : null;
  }

  /** The Option key of a Mac that is down, until it is clear that it is not there to type a character. */
  let heldOption: { code: string; key: RemoteKey } | null = null;

  function sendHeldOption(): void {
    if (!heldOption) return;
    sendKey(heldOption.key, true);
    pressedKeys.set(heldOption.code, heldOption.key);
    heldOption = null;
  }

  /**
   * AltGr, and Option on a Mac, only choose the character: VNC sends the character itself, and with
   * Alt or Ctrl down too the remote side would take `[` for Esc. Returns whether to send nothing.
   */
  function chooseCharacter(e: KeyboardEvent, pressed: boolean): boolean {
    if (e.key === "AltGraph") return true;
    const isOption = store.platform === "macos" && (e.code === "AltLeft" || e.code === "AltRight");
    if (isOption && pressed) {
      const key = remoteKeyOf(e);
      if (key && !pressedKeys.has(e.code)) heldOption ??= { code: e.code, key };
      return true;
    }
    if (isOption && heldOption?.code === e.code) {
      heldOption = null;
      return true;
    }
    if (!pressed || MODIFIER_CODES.has(e.code)) return false;
    const isCharacter = e.key.length === 1 || e.key === "Dead";
    if (heldOption && (!isCharacter || e.ctrlKey || e.metaKey)) sendHeldOption();
    // Ctrl and Alt together do the same as AltGr on Windows.
    if (isCharacter && e.getModifierState("AltGraph")) {
      releaseKeys((code) => code.startsWith("Control") || code.startsWith("Alt"));
    }
    return false;
  }

  function forwardKey(e: KeyboardEvent, pressed: boolean): void {
    if (!sessionId || phase !== "connected" || viewOnly) return;
    const down = pressedKeys.get(e.code);
    // Left to the shortcuts of the app, unless the remote side still has the key down.
    if (store.takesKeyFromSession(e) && (pressed || !down)) return;
    e.preventDefault();
    e.stopPropagation();
    // With AltGr, Windows says that Ctrl went down just before.
    if (pressed && e.key === "AltGraph") releaseKeys((code) => code === "ControlLeft");
    if (protocol === "vnc" && chooseCharacter(e, pressed)) return;

    const isMac = store.platform === "macos";
    const isModifier = MODIFIER_CODES.has(e.code);
    const key = remoteKeyOf(e);
    if (isMac && e.code === "CapsLock") {
      // It tells when the light goes on and off, not when the key goes down and up.
      if (key) {
        sendKey(key, true);
        sendKey(key, false);
      }
      return;
    }
    if (!pressed) {
      // The same key as when it went down: Shift may have changed what it types.
      const released = down ?? key;
      if (released) sendKey(released, false);
      pressedKeys.delete(e.code);
    } else if (key) {
      sendKey(key, true);
      // While Command is down, macOS does not tell when the other keys go up.
      if (isMac && e.metaKey && !isModifier) {
        sendKey(key, false);
        pressedKeys.delete(e.code);
      } else {
        pressedKeys.set(e.code, key);
      }
    }
    // Nor of those that went down before it.
    if (isMac && !pressed && (e.code === "MetaLeft" || e.code === "MetaRight")) {
      releaseKeys((code) => !MODIFIER_CODES.has(code));
    }
  }

  async function sendCtrlAltDel(): Promise<void> {
    if (!sessionId) return;
    try {
      await desktopCtrlAltDel(sessionId);
      store.showToast(tr("Sent Ctrl+Alt+Del"));
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }

  async function pushLocalClipboard(typeDirectly = false): Promise<void> {
    if (!sessionId) return;
    try {
      const text = await readTextNative();
      if (!text) {
        store.showToast(tr("Local clipboard is empty"));
        return;
      }
      if (typeDirectly) {
        await desktopTypeText(sessionId, text);
        store.showToast(tr("Typed {count} chars into remote session", { count: text.length }));
      } else {
        await desktopClipboardSet(sessionId, text);
        store.showToast(tr("Synced local clipboard to remote"));
      }
    } catch (err) {
      store.showToast(
        err instanceof Error ? err.message : String(err),
        "error",
      );
    }
  }

  function onFilesOver(e: DragEvent): void {
    if (protocol !== "rdp" || phase !== "connected" || viewOnly || !hasFiles(e)) return;
    e.preventDefault();
    e.stopPropagation();
    if (e.dataTransfer) e.dataTransfer.dropEffect = "copy";
  }

  function onFilesDropped(e: DragEvent): void {
    if (protocol !== "rdp" || phase !== "connected" || viewOnly || !sessionId || !hasFiles(e)) return;
    e.preventDefault();
    e.stopPropagation();
    const dropped = entriesOfDrop(e);
    if (dropped.length > 0) void offerDroppedFiles(sessionId, tab.title, dropped);
  }

  async function saveFiles(): Promise<void> {
    if (!sessionId || savingFiles) return;
    savingFiles = true;
    await saveRemoteFiles(sessionId, tab.title, remoteFileCount);
    savingFiles = false;
  }

  async function toggleViewOnly(): Promise<void> {
    viewOnly = !viewOnly;
    if (sessionId) {
      await desktopSetViewOnly(sessionId, viewOnly);
    }
    store.showToast(viewOnly ? tr("View-only mode enabled") : tr("Interactive control enabled"));
  }

  async function toggleFullscreen(): Promise<void> {
    if (!rootEl) return;
    try {
      if (document.fullscreenElement) {
        await document.exitFullscreen();
      } else {
        await rootEl.requestFullscreen();
      }
    } catch {
      // Ignore fullscreen denial in restricted environments.
    }
  }

  function handleFullscreenChange(): void {
    isFullscreen = document.fullscreenElement === rootEl;
    if (autoResize) {
      scheduleDynamicResize();
    }
  }

  onMount(() => {
    if (cfg) {
      username = cfg.username ?? "";
      domain = cfg.domain ?? "";
      ignoreCertificate = cfg.ignoreCertificate;
      nlaEnabled = cfg.nlaEnabled;
      viewOnly = cfg.viewOnly;
      scaleMode = cfg.scaleToFit ? "fit" : "actual";
    }

    document.addEventListener("fullscreenchange", handleFullscreenChange);
    window.addEventListener("blur", releaseAllKeys);

    if (viewportEl) {
      resizeObserver = new ResizeObserver(() => {
        if (!visible) return;
        lastViewportChange = Date.now();
        if (phase === "connected" && autoResize) {
          scheduleDynamicResize();
        }
      });
      resizeObserver.observe(viewportEl);
    }

    if (cfg?.connectionId) {
      void checkConnectionSecret(cfg.connectionId)
        .then((info) => {
          vaultHasPassword = info.has_password;
          // A password can also come from a script, a variable or the group.
          vaultBackendLabel = info.password_source === "vault" ? info.backend_label : "";
          if (!username && info.username) username = info.username;
          if (!domain && info.domain) domain = info.domain;
          if (info.has_password && phase === "auth") {
            void connect(null, true);
            return;
          }
          focusAuthInput();
        })
        .catch(() => {
          focusAuthInput();
        });
    } else {
      const quickPw = store.consumeDesktopPassword(tab.id);
      if (quickPw) {
        password = quickPw;
        if (protocol === "vnc" || username.trim().length > 0) {
          void connect(null, false);
          return;
        }
      }
      focusAuthInput();
    }
  });

  function focusAuthInput(): void {
    requestAnimationFrame(() => {
      if (protocol === "rdp" && !username) {
        usernameInputEl?.focus();
      } else {
        passwordInputEl?.focus();
      }
    });
  }

  // A desktop that stays hidden needs no pictures. Not at once: the user may only pass by.
  let suspendedSession: string | null = null;
  $effect(() => {
    if (!sessionId || phase !== "connected") return;
    const sid = sessionId;
    if (visible) {
      if (suspendedSession === sid) void desktopSetVisible(sid, true).catch(() => {});
      suspendedSession = null;
      return;
    }
    const timer = setTimeout(() => {
      suspendedSession = sid;
      void desktopSetVisible(sid, false).catch(() => {});
    }, 1500);
    return () => clearTimeout(timer);
  });

  // The window may have changed size while this tab was hidden.
  $effect(() => {
    if (visible && phase === "connected") untrack(scheduleDynamicResize);
  });

  $effect(() => {
    const req = store.focusRequest;
    if (!req || req.tabId !== tab.id || phase !== "connected") return;
    requestAnimationFrame(() => canvasEl?.focus());
  });

  $effect(() => {
    if (visible && focused && phase === "connected") {
      requestAnimationFrame(() => canvasEl?.focus());
    }
  });

  onDestroy(() => {
    destroyed = true;
    audio.close();
    releaseAllKeys();
    document.removeEventListener("fullscreenchange", handleFullscreenChange);
    window.removeEventListener("blur", releaseAllKeys);
    resizeObserver?.disconnect();
    if (resizeTimer) clearTimeout(resizeTimer);
    if (firstFrameRefreshTimer) clearTimeout(firstFrameRefreshTimer);
    if (reconnectResizeTimer) clearTimeout(reconnectResizeTimer);
    if (moveRafId !== null) cancelAnimationFrame(moveRafId);
    if (sessionId) {
      void closeDesktopSession(sessionId);
    }
  });
</script>

<div class={["desktop-root", !visible && "hidden"]} bind:this={rootEl}>
  <!-- Top hover sensor to reveal unpinned floating toolbar -->
  {#if phase === "connected" && !toolbarPinned}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="toolbar-sensor"
      onmouseenter={() => (toolbarHover = true)}
      onmouseleave={() => (toolbarHover = false)}
    ></div>
  {/if}

  {#if phase === "connected"}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class={["floating-toolbar", toolbarPinned ? "docked" : toolbarHover && "visible"]}
      onmouseenter={() => (toolbarHover = true)}
      onmouseleave={() => (toolbarHover = false)}
    >
      <span class={["proto-pill", protocol === "rdp" ? "rdp" : "vnc"]}>
        {protocol.toUpperCase()}
      </span>
      <span class="meta-text">{fbWidth}×{fbHeight}</span>
      {#if rttMs !== null}
        <span class="meta-text rtt">{tr("{rttMs} ms", { rttMs })}</span>
      {/if}

      <div class="tb-sep"></div>

      <button class="tb-btn" title={tr("Send Ctrl+Alt+Del")} onclick={() => void sendCtrlAltDel()}>
        {tr("Ctrl+Alt+Del")}
      </button>

      <button
        class={["tb-btn", scaleMode === "fit" && "active"]}
        title={tr("Toggle Fit / 1:1 Scaling")}
        onclick={() => (scaleMode = scaleMode === "fit" ? "actual" : "fit")}
      >
        {scaleMode === "fit" ? tr("Fit") : "1:1"}
      </button>

      <button
        class={["tb-btn", autoResize && "active"]}
        title={tr("Auto-resize remote desktop with window")}
        onclick={() => {
          autoResize = !autoResize;
          if (autoResize) fitResolutionNow();
        }}
      >
        {tr("Auto-Resize")}
      </button>

      <button
        class="tb-btn"
        title={tr("Sync local clipboard to remote (Shift+Click to auto-type text)")}
        onclick={(e) => void pushLocalClipboard(e.shiftKey)}
      >
        {tr("Clipboard")}
      </button>

      <button
        class={["tb-btn", clipboardSyncEnabled && "active"]}
        title={clipboardSyncEnabled
          ? tr("Remote-to-local clipboard sync is ON (click to disable)")
          : tr("Remote-to-local clipboard sync is OFF (click to enable)")}
        onclick={() => {
          clipboardSyncEnabled = !clipboardSyncEnabled;
          store.showToast(
            clipboardSyncEnabled
              ? tr("Remote clipboard sync enabled")
              : tr("Remote clipboard sync disabled"),
          );
        }}
      >
        {clipboardSyncEnabled ? tr("Clip Sync") : tr("Clip Off")}
      </button>

      {#if remoteFileCount > 0 && !viewOnly}
        <button
          class="tb-btn active"
          title={tr("Save here the files that were copied on the remote computer")}
          disabled={savingFiles}
          onclick={() => void saveFiles()}
        >
          {trn(remoteFileCount, "Save {n} File…", "Save {n} Files…")}
        </button>
      {/if}

      {#if hasAudio}
        <button
          class={["tb-btn", !muted && "active"]}
          title={muted ? tr("Turn the sound on") : tr("Turn the sound off")}
          onclick={() => {
            muted = !muted;
            audio.setMuted(muted);
            audio.resume();
          }}
        >
          {muted ? tr("Muted") : tr("Sound")}
        </button>
      {/if}

      <button
        class={["tb-btn", viewOnly && "warn"]}
        title={tr("Toggle View-Only mode")}
        onclick={() => void toggleViewOnly()}
      >
        {viewOnly ? tr("View Only") : tr("Control")}
      </button>

      <button
        class="tb-btn"
        title={tr("Request full screen refresh")}
        onclick={() => sessionId && void desktopRefresh(sessionId)}
      >
        {tr("Refresh")}
      </button>

      <button
        class={["tb-btn", isFullscreen && "active"]}
        title={tr("Toggle Fullscreen")}
        onclick={() => void toggleFullscreen()}
      >
        {isFullscreen ? tr("Exit FS") : tr("Fullscreen")}
      </button>

      <button
        class={["tb-btn", toolbarPinned && "active"]}
        title={toolbarPinned ? tr("Auto-hide toolbar") : tr("Pin toolbar")}
        onclick={() => (toolbarPinned = !toolbarPinned)}
      >
        {toolbarPinned ? tr("Pinned") : tr("Pin")}
      </button>

      <div class="tb-sep"></div>

      <button class="tb-btn danger" title={tr("Disconnect session")} onclick={() => void disconnect()}>
        {tr("Disconnect")}
      </button>
    </div>
  {/if}

  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class={["viewport", scaleMode === "actual" && "scrollable"]}
    bind:this={viewportEl}
    ondragover={onFilesOver}
    ondrop={onFilesDropped}
  >
    <canvas
      bind:this={canvasEl}
      class={[
        "desktop-canvas",
        scaleMode === "fit" ? "mode-fit" : "mode-actual",
        phase !== "connected" && !hasFrames && "invisible",
        viewOnly && "view-only",
      ]}
      tabindex="0"
      data-remote-canvas="true"
      onmousemove={handleMouseMove}
      onmousedown={handleMouseDown}
      onmouseup={handleMouseUp}
      onwheel={handleWheel}
      oncontextmenu={(e) => e.preventDefault()}
      onkeydown={(e) => forwardKey(e, true)}
      onblur={releaseAllKeys}
      onkeyup={(e) => forwardKey(e, false)}
    ></canvas>

    {#if phase === "auth"}
      <div class="overlay">
        <form
          class="connect-card"
          onsubmit={(e) => {
            e.preventDefault();
            void connect();
          }}
        >
          <div class="card-header">
            <span class={["proto-pill", protocol === "rdp" ? "rdp" : "vnc"]}>
              {protocol.toUpperCase()}
            </span>
            <div class="card-titles">
              <h3>{tab.title}</h3>
              <span class="target-sub">{cfg?.host}:{cfg?.port}</span>
            </div>
          </div>

          {#if certMismatch}
            <div class="cert-alert">
              {#if certMismatch.oldFingerprint}
                <strong>{tr("TLS Certificate Changed")}</strong>
                <p>{tr("The server has another certificate than the one you accepted. Somebody may be in between: accept it only if you know why it changed.")}</p>
                <div class="fp-row">
                  <span>{tr("Previous:")}</span>
                  <code>{certMismatch.oldFingerprint}</code>
                </div>
              {:else}
                <strong>{tr("First Connection to {host}", { host: certMismatch.host })}</strong>
                <p>{tr("Nook does not know this server yet. Compare the SHA-256 fingerprint of its certificate with the real one, if you can, before your password is sent.")}</p>
              {/if}
              <div class="fp-row">
                <span>{certMismatch.oldFingerprint ? tr("New:") : tr("Fingerprint:")}</span>
                <code>{certMismatch.newFingerprint}</code>
              </div>
              <button
                type="button"
                class="btn warn-btn"
                onclick={() => void connect(certMismatch?.newFingerprint)}
              >
                {tr("Accept and Connect")}
              </button>
            </div>
          {:else if errorMessage}
            <div class="error-banner">{errorMessage}</div>
          {/if}

          {#if protocol === "rdp"}
            <div class="field-grid">
              <label class="field">
                <span>{tr("Username")}</span>
                <input
                  bind:this={usernameInputEl}
                  type="text"
                  placeholder={tr("Administrator")}
                  autocomplete="username"
                  bind:value={username}
                />
              </label>

              <label class="field">
                <span>{tr("Domain (optional)")}</span>
                <input type="text" placeholder="WORKGROUP" bind:value={domain} />
              </label>
            </div>
          {/if}

          <label class="field">
            <span>
              {vaultHasPassword
                ? tr("Password ({where} — leave empty to use it)", { where: vaultBackendLabel ? tr("stored in {vaultBackendLabel}", { vaultBackendLabel }) : tr("one is already set") })
                : protocol === "vnc"
                  ? tr("Password (leave empty if none)")
                  : tr("Password")}
            </span>
            <input
              bind:this={passwordInputEl}
              type="password"
              placeholder={vaultHasPassword ? tr("Using the saved password") : tr("Enter password")}
              autocomplete="current-password"
              bind:value={password}
            />
          </label>

          <div class="check-row">
            {#if protocol === "rdp"}
              <label class="check">
                <input type="checkbox" bind:checked={nlaEnabled} />
                <span>{tr("Enable NLA (CredSSP)")}</span>
              </label>
              <label class="check">
                <input type="checkbox" bind:checked={ignoreCertificate} disabled={!store.settings.policy.ignoring_certificates} />
                <span>{tr("Ignore TLS certificate")}</span>
              </label>
            {/if}
            <label class="check">
              <input type="checkbox" bind:checked={viewOnly} />
              <span>{tr("View only")}</span>
            </label>
            {#if cfg?.connectionId && store.settings.policy.saving_passwords}
              <label class="check">
                <input type="checkbox" bind:checked={savePasswordToVault} />
                <span>{tr("Save password to Vault")}</span>
              </label>
            {/if}
          </div>

          <div class="card-footer">
            <span class="hint">
              {vaultHasPassword
                ? vaultBackendLabel
                  ? tr("Vault ready ({vaultBackendLabel})", { vaultBackendLabel })
                  : tr("Saved password ready")
                : tr("Passwords never touch config files")}
            </span>
            <div class="card-actions">
              <button type="button" class="btn" onclick={() => void store.closeTab(tab.id)}>
                {tr("Close")}
              </button>
              <button type="submit" class="btn primary">
                {vaultHasPassword && !password ? tr("Connect with saved password") : tr("Connect")}
              </button>
            </div>
          </div>
        </form>
      </div>
    {:else if phase === "connecting"}
      <div class="overlay">
        <div class="status-card">
          <div class="spinner"></div>
          <div class="status-text">
            <strong>{tr("Connecting to {title}…", { title: tab.title })}</strong>
            <span>{protocol.toUpperCase()} · {cfg?.host}:{cfg?.port}</span>
          </div>
          <button type="button" class="btn" onclick={() => void disconnect()}>{tr("Cancel")}</button>
        </div>
      </div>
    {:else if phase === "disconnected"}
      <div class="overlay dimmed">
        <div class="status-card">
          <div class="status-text">
            <strong>{tr("Session Disconnected")}</strong>
            <span>{errorMessage ?? `${protocol.toUpperCase()} · ${cfg?.host}:${cfg?.port}`}</span>
          </div>
          <div class="card-actions">
            <button type="button" class="btn" onclick={() => (phase = "auth")}>
              {tr("Credentials")}
            </button>
            <button type="button" class="btn primary" onclick={() => void connect()}>
              {tr("Reconnect")}
            </button>
            <button type="button" class="btn" onclick={() => void store.closeTab(tab.id)}>
              {tr("Close Tab")}
            </button>
          </div>
        </div>
      </div>
    {/if}
  </div>
</div>

<style>
  .desktop-root {
    position: relative;
    flex: 1;
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    background: #0b0b0d;
    overflow: hidden;
  }

  .desktop-root.hidden {
    display: none;
  }

  .toolbar-sensor {
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    height: 14px;
    z-index: 25;
  }

  .floating-toolbar {
    position: absolute;
    top: 10px;
    left: 50%;
    transform: translate(-50%, -140%);
    opacity: 0;
    pointer-events: none;
    transition: transform 0.16s ease, opacity 0.16s ease;
    z-index: 30;
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 4px 8px;
    border-radius: 10px;
    background: color-mix(in srgb, var(--bg-surface) 92%, transparent);
    backdrop-filter: blur(12px);
    border: 1px solid var(--border-strong);
    box-shadow: 0 10px 30px rgba(0, 0, 0, 0.35);
    max-width: calc(100% - 20px);
    overflow-x: auto;
    scrollbar-width: none;
  }

  .floating-toolbar::-webkit-scrollbar {
    display: none;
  }

  .floating-toolbar.visible {
    transform: translate(-50%, 0);
    opacity: 1;
    pointer-events: auto;
  }

  /* Pinned, it has a place of its own instead of hiding the top of the remote screen. */
  .floating-toolbar.docked {
    position: static;
    flex-shrink: 0;
    max-width: none;
    transform: none;
    opacity: 1;
    pointer-events: auto;
    flex-wrap: wrap;
    justify-content: center;
    border-width: 0 0 1px;
    border-radius: 0;
    box-shadow: none;
  }

  .proto-pill {
    font-size: 10px;
    font-weight: 700;
    letter-spacing: 0.05em;
    padding: 2px 6px;
    border-radius: 5px;
    flex-shrink: 0;
  }

  .proto-pill.rdp {
    background: rgba(47, 109, 246, 0.22);
    color: color-mix(in srgb, var(--accent-blue) 65%, var(--text-primary));
  }

  .proto-pill.vnc {
    background: rgba(56, 211, 153, 0.18);
    color: var(--status-green);
  }

  .meta-text {
    font-size: 11px;
    font-family: var(--font-mono);
    color: var(--text-secondary);
    padding: 0 4px;
    white-space: nowrap;
  }

  .meta-text.rtt {
    color: var(--status-green);
  }

  .tb-sep {
    width: 1px;
    height: 16px;
    background: var(--border-strong);
    margin: 0 2px;
    flex-shrink: 0;
  }

  .tb-btn {
    height: 24px;
    padding: 0 8px;
    border-radius: 6px;
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-secondary);
    white-space: nowrap;
    flex-shrink: 0;
    transition: background-color 0.12s ease, color 0.12s ease;
  }

  .tb-btn:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .tb-btn.active {
    background: var(--accent-blue);
    color: #fff;
  }

  .tb-btn.warn {
    background: color-mix(in srgb, var(--status-amber) 18%, transparent);
    color: var(--status-amber);
  }

  .tb-btn.danger {
    color: var(--status-red);
  }

  .tb-btn.danger:hover {
    background: color-mix(in srgb, var(--status-red) 20%, transparent);
    color: var(--status-red);
  }

  .viewport {
    position: relative;
    flex: 1;
    display: flex;
    align-items: center;
    justify-content: center;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
  }

  .viewport.scrollable {
    overflow: auto;
    align-items: flex-start;
    justify-content: flex-start;
  }

  .desktop-canvas {
    display: block;
    outline: none;
    background: #0b0b0d;
    image-rendering: auto;
    -webkit-user-select: none;
    user-select: none;
  }

  .desktop-canvas.mode-fit {
    max-width: 100%;
    max-height: 100%;
    width: auto;
    height: auto;
    object-fit: contain;
  }

  .desktop-canvas.mode-actual {
    flex-shrink: 0;
  }

  .desktop-canvas.invisible {
    opacity: 0;
    pointer-events: none;
  }

  .desktop-canvas.view-only {
    cursor: default;
  }

  .overlay {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 20px;
    background: rgba(11, 11, 13, 0.72);
    z-index: 20;
  }

  .overlay.dimmed {
    backdrop-filter: blur(3px);
  }

  .connect-card {
    width: min(460px, 100%);
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    border-radius: 12px;
    padding: 18px 20px;
    box-shadow: 0 24px 60px rgba(0, 0, 0, 0.45);
    display: flex;
    flex-direction: column;
    gap: 13px;
  }

  .card-header {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .card-titles {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .card-titles h3 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .target-sub {
    font-size: 12px;
    font-family: var(--font-mono);
    color: var(--text-muted);
  }

  .error-banner {
    padding: 9px 11px;
    border-radius: 8px;
    background: color-mix(in srgb, var(--status-red) 14%, transparent);
    border: 1px solid color-mix(in srgb, var(--status-red) 40%, transparent);
    color: var(--status-red);
    font-size: 12px;
    line-height: 1.45;
    word-break: break-word;
  }

  .cert-alert {
    padding: 10px 12px;
    border-radius: 8px;
    background: color-mix(in srgb, var(--status-amber) 14%, transparent);
    border: 1px solid color-mix(in srgb, var(--status-amber) 45%, transparent);
    color: var(--status-amber);
    font-size: 12px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .cert-alert p {
    margin: 0;
    color: var(--text-secondary);
  }

  .fp-row {
    display: flex;
    flex-direction: column;
    gap: 2px;
    font-size: 11px;
  }

  .fp-row code {
    font-family: var(--font-mono);
    font-size: 10.5px;
    color: var(--text-primary);
    word-break: break-all;
  }

  .field-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 10px;
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .field span {
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .field input {
    height: 34px;
    padding: 0 10px;
    border-radius: 7px;
    background: var(--bg-app);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 13px;
    outline: none;
  }

  .field input:focus {
    border-color: var(--accent-blue);
  }

  .check-row {
    display: flex;
    flex-wrap: wrap;
    gap: 14px;
  }

  .check {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    color: var(--text-secondary);
    cursor: pointer;
  }

  .check input {
    accent-color: var(--accent-blue);
  }

  .card-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    margin-top: 2px;
  }

  .hint {
    font-size: 11px;
    color: var(--text-muted);
  }

  .card-actions {
    display: flex;
    gap: 8px;
  }

  .status-card {
    min-width: 300px;
    max-width: 440px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    border-radius: 12px;
    padding: 20px 22px;
    box-shadow: 0 24px 60px rgba(0, 0, 0, 0.65);
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    gap: 14px;
  }

  .status-text {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .status-text strong {
    font-size: 14px;
    color: var(--text-primary);
  }

  .status-text span {
    font-size: 12px;
    color: var(--text-muted);
    word-break: break-word;
  }

  .spinner {
    width: 26px;
    height: 26px;
    border-radius: 50%;
    border: 2.5px solid color-mix(in srgb, var(--text-primary) 14%, transparent);
    border-top-color: var(--accent-blue);
    animation: spin 0.75s linear infinite;
  }

  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }

  .btn {
    height: 32px;
    padding: 0 13px;
    border-radius: 7px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 500;
  }

  .btn:hover {
    background: var(--bg-active-row);
  }

  .btn.primary {
    background: var(--accent-blue);
    border-color: var(--accent-blue);
    color: #fff;
  }

  .btn.primary:hover {
    background: var(--accent-blue-hover);
  }

  .btn.warn-btn {
    align-self: flex-start;
    background: rgba(245, 185, 66, 0.22);
    border-color: rgba(245, 185, 66, 0.5);
    color: var(--text-primary);
  }
</style>
