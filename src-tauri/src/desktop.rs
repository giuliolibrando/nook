//! Embedded RDP (`IronRDP`) and VNC (`vnc-rs`) session manager.
//!
//! Bridges `rustconn-core`'s headless `RdpClient` and `VncClient` directly to
//! the Svelte 5 `<canvas>` renderer using Tauri 2 binary `Channel<Response>`
//! streams (zero base64 / zero JSON overhead for framebuffer rectangles).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use rustconn_core::config::{AppSettings, ConfigManager};
use rustconn_core::frame_backlog::FrameBacklog;
use rustconn_core::models::{
    ConnectionHistoryEntry, ProtocolConfig, RdpAudioMode, RdpClipboardDirection,
};
use rustconn_core::rdp_client::{
    AudioFormatInfo, RdpClient, RdpClientCommand, RdpClientConfig, RdpClientEvent,
    RdpCommandSender, SharedFolder,
};
use rustconn_core::vnc_client::{
    VncClient, VncClientCommand, VncClientConfig, VncClientEvent, VncCommandSender,
};
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use tauri::ipc::{Channel, Response};
use uuid::Uuid;

use crate::inventory::resolve_desktop_connection;
use crate::port_check::time_to_answer;
use crate::rdp_files::{RdpFiles, SaveProgress, SavedFiles};
use crate::session_record::SessionRecord;
use crate::vault::VaultState;

/// Binary frame packet header tag: RGBA dirty rectangle.
const FRAME_KIND_RECT: u8 = 1;
/// Binary frame packet header tag: VNC CopyRect blit.
const FRAME_KIND_COPY_RECT: u8 = 2;
/// Binary packet header tag: a piece of 16-bit PCM sound.
const FRAME_KIND_AUDIO: u8 = 3;

/// Input payload from the frontend to launch an embedded RDP or VNC session.
#[expect(
    clippy::struct_excessive_bools,
    reason = "IPC launch payload carries independent connection options"
)]
#[derive(Deserialize)]
pub(crate) struct DesktopStartInput {
    pub(crate) connection_id: Option<String>,
    pub(crate) protocol: String,
    pub(crate) host: String,
    pub(crate) port: u16,
    pub(crate) username: Option<String>,
    pub(crate) password: Option<SecretString>,
    pub(crate) domain: Option<String>,
    pub(crate) width: u16,
    pub(crate) height: u16,
    #[serde(default)]
    pub(crate) ignore_certificate: bool,
    /// The certificate that the user has accepted, by its fingerprint.
    #[serde(default)]
    pub(crate) accepted_fingerprint: Option<String>,
    #[serde(default = "default_true")]
    pub(crate) nla_enabled: bool,
    #[serde(default)]
    pub(crate) view_only: bool,
    #[serde(default)]
    pub(crate) use_vault_credentials: bool,
    #[serde(default)]
    pub(crate) save_password_to_vault: bool,
}

const fn default_true() -> bool {
    true
}

/// Metadata returned synchronously when a desktop session thread starts.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct StartedDesktopSession {
    pub(crate) session_id: String,
    pub(crate) title: String,
    pub(crate) protocol: String,
    pub(crate) target_preview: String,
    /// Why the password the user asked to save was not saved. The session starts anyway.
    pub(crate) vault_warning: Option<String>,
}

/// Structured lifecycle and auxiliary events streamed to the frontend.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum DesktopEvent {
    Connected {
        width: u32,
        height: u32,
        protocol: String,
    },
    ResolutionChanged {
        width: u32,
        height: u32,
    },
    ClipboardText {
        text: String,
    },
    Rtt {
        rtt_ms: u32,
    },
    DisplayControlReady,
    DisplayControlUnavailable {
        width: u32,
        height: u32,
        layout_ignored: bool,
    },
    CertificateChanged {
        host: String,
        port: u16,
        new_fingerprint: String,
        /// `None` when no certificate of this server was accepted before.
        old_fingerprint: Option<String>,
    },
    Error {
        message: String,
    },
    Disconnected {
        reason: Option<String>,
    },
    /// From 0 to 65535.
    AudioVolume {
        left: u16,
        right: u16,
    },
    SharedFolderRejected {
        name: String,
    },
    /// The files that were copied on the remote computer; none when something else was.
    RemoteFiles {
        count: usize,
        bytes: u64,
    },
}

enum DesktopSender {
    Rdp {
        tx: RdpCommandSender,
        view_only: AtomicBool,
        files: Arc<RdpFiles>,
        /// Ends it also while it is connecting, when no command is read.
        stop: Arc<AtomicBool>,
    },
    Vnc {
        tx: VncCommandSender,
        view_only: AtomicBool,
    },
}

impl DesktopSender {
    /// Ends the session, or the attempt to connect.
    fn disconnect(&self) {
        match self {
            Self::Rdp { tx, stop, .. } => {
                stop.store(true, Ordering::SeqCst);
                let _ = tx.send(RdpClientCommand::Disconnect);
            }
            Self::Vnc { tx, .. } => {
                let _ = tx.try_send(VncClientCommand::Disconnect);
            }
        }
    }
}

/// Sends a VNC command on the fast path via `try_send`, falling back to an async task
/// when the bounded channel is momentarily full so keystrokes and clicks are never dropped.
fn send_vnc_reliable(tx: &VncCommandSender, cmd: VncClientCommand) {
    if let Err(tokio::sync::mpsc::error::TrySendError::Full(cmd)) = tx.try_send(cmd) {
        let tx = tx.clone();
        tauri::async_runtime::spawn(async move {
            let _ = tx.send(cmd).await;
        });
    }
}

struct DesktopSession {
    sender: DesktopSender,
    record: SessionRecord,
    /// The pictures the page has not painted yet.
    backlog: Arc<FrameBacklog>,
}

/// Manages active embedded RDP and VNC client sessions.
pub(crate) struct DesktopManager {
    sessions: Arc<Mutex<HashMap<String, DesktopSession>>>,
}

impl DesktopManager {
    /// Creates an empty desktop session registry.
    #[must_use]
    pub(crate) fn new() -> Self {
        Self {
            sessions: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Starts an embedded RDP or VNC session and streams frames/events over Tauri channels.
    pub(crate) async fn start_session(
        &self,
        vault: &VaultState,
        input: DesktopStartInput,
        on_frame: Channel<Response>,
        on_event: Channel<DesktopEvent>,
    ) -> Result<StartedDesktopSession, String> {
        let proto = input.protocol.trim().to_ascii_lowercase();
        match proto.as_str() {
            "rdp" => Box::pin(self.start_rdp(vault, input, on_frame, on_event)).await,
            "vnc" => Box::pin(self.start_vnc(vault, input, on_frame, on_event)).await,
            other => Err(format!(
                "Protocol '{other}' does not have an embedded canvas client yet"
            )),
        }
    }

    async fn start_rdp(
        &self,
        vault: &VaultState,
        input: DesktopStartInput,
        on_frame: Channel<Response>,
        on_event: Channel<DesktopEvent>,
    ) -> Result<StartedDesktopSession, String> {
        let initial_view_only = input.view_only;
        let vault_warning = save_typed_password(vault, &input).await.err();
        let (title, config, history_entry) = Box::pin(build_rdp_config(vault, input)).await?;
        let target_preview = format!("rdp://{}:{}", config.host, config.port);

        let files = Arc::new(RdpFiles::new(matches!(
            config.clipboard_direction,
            RdpClipboardDirection::Both | RdpClipboardDirection::LocalToRemote
        )));
        let mut client = RdpClient::new(config);
        client
            .connect()
            .map_err(|e| format!("Failed to start RDP client: {e}"))?;

        let cmd_tx = client
            .command_sender()
            .ok_or_else(|| "RDP client did not expose a command channel".to_string())?;

        let session_id = Uuid::new_v4().to_string();
        let record = SessionRecord::default().with_history(Some(history_entry));
        {
            let mut guard = self
                .sessions
                .lock()
                .map_err(|_| "Desktop session store lock poisoned".to_string())?;
            guard.insert(
                session_id.clone(),
                DesktopSession {
                    sender: DesktopSender::Rdp {
                        tx: cmd_tx.clone(),
                        view_only: AtomicBool::new(initial_view_only),
                        files: Arc::clone(&files),
                        stop: client.stop_signal(),
                    },
                    record: record.clone(),
                    backlog: client.backlog(),
                },
            );
        }

        let sessions_ref = Arc::clone(&self.sessions);
        let sid_thread = session_id.clone();

        std::thread::Builder::new()
            .name(format!("nook-rdp-{}", &session_id[..8]))
            .spawn(move || {
                pump_rdp_events(client, &cmd_tx, &on_frame, &on_event, &record, &files);
                files.close();
                if let Ok(mut guard) = sessions_ref.lock() {
                    guard.remove(&sid_thread);
                }
            })
            .map_err(|e| format!("Failed to spawn RDP event bridge: {e}"))?;

        Ok(StartedDesktopSession {
            session_id,
            title,
            protocol: "rdp".to_string(),
            target_preview,
            vault_warning,
        })
    }

    async fn start_vnc(
        &self,
        vault: &VaultState,
        input: DesktopStartInput,
        on_frame: Channel<Response>,
        on_event: Channel<DesktopEvent>,
    ) -> Result<StartedDesktopSession, String> {
        let initial_view_only = input.view_only;
        let vault_warning = save_typed_password(vault, &input).await.err();
        let (title, config, history_entry) = Box::pin(build_vnc_config(vault, input)).await?;
        let target_preview = format!("vnc://{}:{}", config.host, config.port);

        let mut client = VncClient::new(config);
        client
            .connect()
            .map_err(|e| format!("Failed to start VNC client: {e}"))?;

        let cmd_tx = client
            .command_sender()
            .ok_or_else(|| "VNC client did not expose a command channel".to_string())?;

        let session_id = Uuid::new_v4().to_string();
        let record = SessionRecord::default().with_history(Some(history_entry));
        {
            let mut guard = self
                .sessions
                .lock()
                .map_err(|_| "Desktop session store lock poisoned".to_string())?;
            guard.insert(
                session_id.clone(),
                DesktopSession {
                    sender: DesktopSender::Vnc {
                        tx: cmd_tx,
                        view_only: AtomicBool::new(initial_view_only),
                    },
                    record: record.clone(),
                    backlog: client.backlog(),
                },
            );
        }

        let sessions_ref = Arc::clone(&self.sessions);
        let sid_thread = session_id.clone();

        std::thread::Builder::new()
            .name(format!("nook-vnc-{}", &session_id[..8]))
            .spawn(move || {
                pump_vnc_events(client, &on_frame, &on_event, &record);
                if let Ok(mut guard) = sessions_ref.lock() {
                    guard.remove(&sid_thread);
                }
            })
            .map_err(|e| format!("Failed to spawn VNC event bridge: {e}"))?;

        Ok(StartedDesktopSession {
            session_id,
            title,
            protocol: "vnc".to_string(),
            target_preview,
            vault_warning,
        })
    }

    fn with_session<R>(
        &self,
        session_id: &str,
        f: impl FnOnce(&DesktopSender) -> R,
    ) -> Result<Option<R>, String> {
        let out = self
            .sessions
            .lock()
            .map_err(|_| "Desktop session store lock poisoned".to_string())?
            .get(session_id)
            .map(|session| f(&session.sender));
        Ok(out)
    }

    /// Forwards pointer motion to an active RDP or VNC session.
    pub(crate) fn mouse_move(
        &self,
        session_id: &str,
        x: u16,
        y: u16,
        buttons: u8,
    ) -> Result<(), String> {
        self.with_session(session_id, |handle| match handle {
            DesktopSender::Rdp { tx, view_only, .. } => {
                if !view_only.load(Ordering::Relaxed) {
                    let _ = tx.send(RdpClientCommand::PointerEvent { x, y, buttons });
                }
            }
            DesktopSender::Vnc { tx, view_only } => {
                if !view_only.load(Ordering::Relaxed) {
                    let _ = tx.try_send(VncClientCommand::PointerEvent { x, y, buttons });
                }
            }
        })?;
        Ok(())
    }

    /// Forwards mouse button press/release events.
    ///
    /// `button` follows RustConn's convention (`1`=left, `2`=right, `3`=middle, `4`=x1, `5`=x2).
    /// `vnc_buttons_mask` follows RFB convention (bit 0=left, bit 1=middle, bit 2=right).
    pub(crate) fn mouse_button(
        &self,
        session_id: &str,
        x: u16,
        y: u16,
        button: u8,
        pressed: bool,
        vnc_buttons_mask: u8,
    ) -> Result<(), String> {
        self.with_session(session_id, |handle| match handle {
            DesktopSender::Rdp { tx, view_only, .. } => {
                if !view_only.load(Ordering::Relaxed) {
                    let cmd = if pressed {
                        RdpClientCommand::MouseButtonPress { x, y, button }
                    } else {
                        RdpClientCommand::MouseButtonRelease { x, y, button }
                    };
                    let _ = tx.send(cmd);
                }
            }
            DesktopSender::Vnc { tx, view_only } => {
                if !view_only.load(Ordering::Relaxed) {
                    send_vnc_reliable(
                        tx,
                        VncClientCommand::PointerEvent {
                            x,
                            y,
                            buttons: vnc_buttons_mask,
                        },
                    );
                }
            }
        })?;
        Ok(())
    }

    /// Forwards scroll wheel events.
    pub(crate) fn wheel(
        &self,
        session_id: &str,
        x: u16,
        y: u16,
        horizontal: i16,
        vertical: i16,
        vnc_buttons_mask: u8,
    ) -> Result<(), String> {
        self.with_session(session_id, |handle| match handle {
            DesktopSender::Rdp { tx, view_only, .. } => {
                if !view_only.load(Ordering::Relaxed) {
                    let _ = tx.send(RdpClientCommand::WheelEvent {
                        horizontal,
                        vertical,
                    });
                }
            }
            DesktopSender::Vnc { tx, view_only } => {
                if view_only.load(Ordering::Relaxed) {
                    return;
                }
                let mut wheel_bit: u8 = 0;
                if vertical > 0 {
                    wheel_bit |= 1 << 3; // button 4: wheel up
                } else if vertical < 0 {
                    wheel_bit |= 1 << 4; // button 5: wheel down
                }
                if horizontal < 0 {
                    wheel_bit |= 1 << 5; // button 6: wheel left
                } else if horizontal > 0 {
                    wheel_bit |= 1 << 6; // button 7: wheel right
                }
                if wheel_bit != 0 {
                    let _ = tx.try_send(VncClientCommand::PointerEvent {
                        x,
                        y,
                        buttons: vnc_buttons_mask | wheel_bit,
                    });
                    let _ = tx.try_send(VncClientCommand::PointerEvent {
                        x,
                        y,
                        buttons: vnc_buttons_mask,
                    });
                }
            }
        })?;
        Ok(())
    }

    /// Forwards a keyboard press/release event to RDP (scancode/unicode) or VNC (X11 keysym).
    pub(crate) fn key_event(
        &self,
        session_id: &str,
        scancode: Option<u16>,
        extended: bool,
        unicode: Option<char>,
        keysym: Option<u32>,
        pressed: bool,
    ) -> Result<(), String> {
        self.with_session(session_id, |handle| match handle {
            DesktopSender::Rdp { tx, view_only, .. } => {
                if view_only.load(Ordering::Relaxed) {
                    return;
                }
                if let Some(sc) = scancode {
                    let _ = tx.send(RdpClientCommand::KeyEvent {
                        scancode: sc,
                        pressed,
                        extended,
                    });
                } else if let Some(ch) = unicode {
                    let _ = tx.send(RdpClientCommand::UnicodeEvent {
                        character: ch,
                        pressed,
                    });
                }
            }
            DesktopSender::Vnc { tx, view_only } => {
                if !view_only.load(Ordering::Relaxed)
                    && let Some(ks) = keysym
                {
                    send_vnc_reliable(
                        tx,
                        VncClientCommand::KeyEvent {
                            keysym: ks,
                            pressed,
                        },
                    );
                }
            }
        })?;
        Ok(())
    }

    /// Sends the Ctrl+Alt+Del secure attention sequence.
    pub(crate) fn send_ctrl_alt_del(&self, session_id: &str) -> Result<(), String> {
        let res = self.with_session(session_id, |handle| match handle {
            DesktopSender::Rdp { tx, .. } => tx
                .send(RdpClientCommand::SendCtrlAltDel)
                .map_err(|e| format!("Failed to send Ctrl+Alt+Del: {e}")),
            DesktopSender::Vnc { tx, .. } => tx
                .try_send(VncClientCommand::SendCtrlAltDel)
                .map_err(|e| format!("Failed to send Ctrl+Alt+Del: {e}")),
        })?;
        res.ok_or_else(|| "Desktop session not active".to_string())?
    }

    /// Requests a dynamic desktop resolution change (MS-RDPEDISP / RFB ExtendedDesktopSize).
    pub(crate) fn resize(
        &self,
        session_id: &str,
        width: u16,
        height: u16,
        scale_percent: Option<u32>,
    ) -> Result<(), String> {
        let (w, h) = clamp_desktop_dimensions(width, height);
        self.with_session(session_id, |handle| match handle {
            DesktopSender::Rdp { tx, .. } => {
                let _ = tx.send(RdpClientCommand::SetDesktopSize {
                    width: w,
                    height: h,
                    scale_percent,
                });
            }
            DesktopSender::Vnc { tx, .. } => {
                let _ = tx.try_send(VncClientCommand::SetDesktopSize {
                    width: w,
                    height: h,
                });
            }
        })?;
        Ok(())
    }

    /// Requests a full framebuffer repaint from the remote server.
    pub(crate) fn refresh(&self, session_id: &str) -> Result<(), String> {
        self.with_session(session_id, |handle| match handle {
            DesktopSender::Rdp { tx, .. } => {
                let _ = tx.send(RdpClientCommand::RefreshScreen);
            }
            DesktopSender::Vnc { tx, .. } => {
                let _ = tx.try_send(VncClientCommand::RefreshScreen);
            }
        })?;
        Ok(())
    }

    /// Pictures of a desktop that nobody sees are not worth their work.
    pub(crate) fn set_visible(&self, session_id: &str, visible: bool) -> Result<(), String> {
        self.with_session(session_id, |handle| match handle {
            DesktopSender::Rdp { tx, .. } => {
                let _ = tx.send(RdpClientCommand::SetVisible(visible));
            }
            DesktopSender::Vnc { tx, .. } => {
                let _ = tx.try_send(VncClientCommand::SetVisible(visible));
            }
        })?;
        Ok(())
    }

    /// The page has painted this many bytes of pixels. A session that is over needs no answer.
    pub(crate) fn frames_shown(&self, session_id: &str, bytes: usize) {
        if let Ok(guard) = self.sessions.lock()
            && let Some(session) = guard.get(session_id)
        {
            session.backlog.shown(bytes);
        }
    }

    /// Sends local clipboard text to the remote desktop session.
    pub(crate) fn set_clipboard(&self, session_id: &str, text: String) -> Result<(), String> {
        self.with_session(session_id, |handle| match handle {
            DesktopSender::Rdp { tx, .. } => {
                let _ = tx.send(RdpClientCommand::ClipboardText(text));
            }
            DesktopSender::Vnc { tx, .. } => {
                let _ = tx.try_send(VncClientCommand::ClipboardText(text));
            }
        })?;
        Ok(())
    }

    fn rdp_files(&self, session_id: &str) -> Result<(RdpCommandSender, Arc<RdpFiles>), String> {
        self.with_session(session_id, |handle| match handle {
            DesktopSender::Rdp {
                tx,
                view_only,
                files,
                ..
            } if !view_only.load(Ordering::Relaxed) => Ok((tx.clone(), Arc::clone(files))),
            DesktopSender::Rdp { .. } => Err("This session is view only".to_string()),
            DesktopSender::Vnc { .. } => Err("Only RDP sessions can copy files".to_string()),
        })?
        .ok_or_else(|| "Desktop session not active".to_string())?
    }

    /// Puts the files of a drop on the clipboard of the remote computer.
    pub(crate) fn offer_files(&self, session_id: &str, folder: String) -> Result<usize, String> {
        match self.rdp_files(session_id) {
            Ok((tx, files)) => files.offer(&tx, folder),
            Err(e) => {
                let _ = crate::dropped_files::end(&folder);
                Err(e)
            }
        }
    }

    /// Saves the files that were copied on the remote computer.
    pub(crate) async fn save_files(
        &self,
        session_id: &str,
        folder: &std::path::Path,
        report: impl FnMut(SaveProgress) + Send,
    ) -> Result<SavedFiles, String> {
        let (tx, files) = self.rdp_files(session_id)?;
        files.save(&tx, folder, report).await
    }

    pub(crate) fn cancel_save(&self, session_id: &str) -> Result<(), String> {
        self.with_session(session_id, |handle| {
            if let DesktopSender::Rdp { files, .. } = handle {
                files.cancel();
            }
        })?;
        Ok(())
    }

    /// Types text into the remote desktop as Unicode / keysym keystrokes.
    pub(crate) fn type_text(&self, session_id: &str, text: String) -> Result<(), String> {
        self.with_session(session_id, |handle| match handle {
            DesktopSender::Rdp { tx, view_only, .. } => {
                if !view_only.load(Ordering::Relaxed) {
                    let _ = tx.send(RdpClientCommand::AutotypeText {
                        text,
                        inter_char_delay_ms: 12,
                        initial_delay_ms: 0,
                    });
                }
            }
            DesktopSender::Vnc { tx, view_only } => {
                if !view_only.load(Ordering::Relaxed) {
                    let _ = tx.try_send(VncClientCommand::TypeText(text));
                }
            }
        })?;
        Ok(())
    }

    /// Toggles view-only input gating for an active desktop session.
    pub(crate) fn set_view_only(&self, session_id: &str, enabled: bool) -> Result<(), String> {
        self.with_session(session_id, |handle| match handle {
            DesktopSender::Rdp { view_only, .. } | DesktopSender::Vnc { view_only, .. } => {
                view_only.store(enabled, Ordering::Relaxed);
            }
        })?;
        Ok(())
    }

    /// Gracefully disconnects an active RDP or VNC session.
    pub(crate) fn close(&self, session_id: &str) -> Result<(), String> {
        let handle = {
            let mut guard = self
                .sessions
                .lock()
                .map_err(|_| "Desktop session store lock poisoned".to_string())?;
            guard.remove(session_id)
        };
        if let Some(session) = handle {
            session.sender.disconnect();
        }
        Ok(())
    }

    /// Gracefully disconnects every active RDP/VNC session on application exit.
    pub(crate) fn close_all(&self) {
        let handles: Vec<DesktopSession> = {
            let Ok(mut guard) = self.sessions.lock() else {
                return;
            };
            guard.drain().map(|(_, h)| h).collect()
        };
        for session in handles {
            session.record.finish(None, None);
            session.sender.disconnect();
        }
    }
}

fn non_empty_trimmed(value: Option<String>) -> Option<String> {
    value
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn clamp_desktop_dimensions(width: u16, height: u16) -> (u16, u16) {
    // Round width down to an even number (IronRDP / MS-RDPEDISP requirement).
    let w = (width.clamp(640, 4096)) & !1;
    // A narrow pane is asked for as a tall desktop, so that it keeps its shape.
    let h = (height.clamp(480, 4096)) & !1;
    (w, h)
}

/// Saves the password typed for a saved connection when the user asked for it.
async fn save_typed_password(vault: &VaultState, input: &DesktopStartInput) -> Result<(), String> {
    if let Some(id) = &input.connection_id
        && let Some(password) = &input.password
        && input.save_password_to_vault
        && !password.expose_secret().is_empty()
    {
        let (username, domain) = (input.username.clone(), input.domain.clone());
        Box::pin(vault.store_for_connection(id, username, password.clone(), domain)).await?;
    }
    Ok(())
}

async fn build_rdp_config(
    vault: &VaultState,
    input: DesktopStartInput,
) -> Result<(String, RdpClientConfig, ConnectionHistoryEntry), String> {
    let (width, height) = clamp_desktop_dimensions(input.width, input.height);
    let supplied_password = input
        .password
        .filter(|secret| !secret.expose_secret().is_empty());

    let (title, mut cfg, history_entry) = if let Some(ref conn_id) = input.connection_id {
        let resolved = resolve_desktop_connection(conn_id)?;
        let conn = resolved.connection;

        let vault_creds = if supplied_password.is_none() && input.use_vault_credentials {
            vault
                .resolve_for_connection(&conn, &resolved.groups, &resolved.settings)
                .await
                .ok()
                .flatten()
        } else {
            None
        };

        let mut cfg = RdpClientConfig::new(conn.host.clone())
            .with_port(conn.port)
            .with_resolution(width, height)
            .with_dynamic_resolution(true)
            .with_clipboard_direction(RdpClipboardDirection::Both);
        cfg.connection_name = Some(conn.name.clone());
        cfg.username = non_empty_trimmed(input.username)
            .or_else(|| vault_creds.as_ref().and_then(|c| c.username.clone()))
            .or(resolved.effective_username);
        cfg.domain = non_empty_trimmed(input.domain)
            .or_else(|| vault_creds.as_ref().and_then(|c| c.domain.clone()))
            .or(resolved.effective_domain);
        cfg.password = supplied_password.or_else(|| vault_creds.and_then(|c| c.password));
        if let Some(secs) = time_to_answer(&resolved.settings, Some(&conn)) {
            cfg.reach_timeout_secs = secs;
        }

        if let ProtocolConfig::Rdp(rdp_cfg) = conn.protocol_config {
            cfg.performance_mode = rdp_cfg.performance_mode;
            cfg.graphics_mode = rdp_cfg.graphics_mode;
            if let Some(depth) = rdp_cfg.color_depth {
                cfg.color_depth = depth;
            }
            cfg.keyboard_layout = rdp_cfg.keyboard_layout;
            cfg.mptcp = rdp_cfg.mptcp;
            cfg.admin_session = rdp_cfg.admin_session;
            cfg.clipboard_direction = rdp_cfg.effective_clipboard_direction();
            cfg.audio_enabled = rdp_cfg.effective_audio_mode() == RdpAudioMode::Local;
            cfg.shared_folders = rdp_cfg
                .shared_folders
                .iter()
                .map(|f| {
                    let path = crate::expand_home(&f.local_path.to_string_lossy());
                    SharedFolder::new(f.share_name.clone(), path)
                })
                .collect();
            if let Some(gone) = cfg.shared_folders.iter().find(|f| !f.path.is_dir()) {
                return Err(format!(
                    "The shared folder '{}' does not exist",
                    gone.path.display()
                ));
            }
        }
        (conn.name, cfg, resolved.history_entry)
    } else {
        let host = input.host.trim().to_string();
        if host.is_empty() {
            return Err("Host cannot be empty".to_string());
        }
        let port = if input.port == 0 { 3389 } else { input.port };
        let username = non_empty_trimmed(input.username);
        let mut cfg = RdpClientConfig::new(host.clone())
            .with_port(port)
            .with_resolution(width, height)
            .with_dynamic_resolution(true)
            .with_clipboard_direction(RdpClipboardDirection::Both);
        cfg.username.clone_from(&username);
        cfg.domain = non_empty_trimmed(input.domain);
        cfg.password = supplied_password;
        if let Some(secs) = time_to_answer(&saved_settings(), None) {
            cfg.reach_timeout_secs = secs;
        }
        cfg.connection_name = Some(host.clone());

        let history = ConnectionHistoryEntry::new_quick_connect(
            host.clone(),
            port,
            "rdp".to_string(),
            username,
        );
        (host, cfg, history)
    };

    cfg.ignore_certificate =
        input.ignore_certificate && crate::policy::current().allows_ignoring_certificates();
    cfg.ask_about_new_certificate = true;
    cfg.accepted_fingerprint = input.accepted_fingerprint;
    cfg.nla_enabled = input.nla_enabled;

    cfg.validate()
        .map_err(|e| format!("Invalid RDP configuration: {e}"))?;

    Ok((title, cfg, history_entry))
}

fn saved_settings() -> AppSettings {
    ConfigManager::new()
        .ok()
        .and_then(|cm| cm.load_settings().ok())
        .unwrap_or_default()
}

async fn build_vnc_config(
    vault: &VaultState,
    input: DesktopStartInput,
) -> Result<(String, VncClientConfig, ConnectionHistoryEntry), String> {
    let supplied_password = input
        .password
        .filter(|secret| !secret.expose_secret().is_empty());

    let (title, mut cfg, history_entry) = if let Some(ref conn_id) = input.connection_id {
        let resolved = resolve_desktop_connection(conn_id)?;
        let conn = resolved.connection;

        let vault_creds = if supplied_password.is_none() && input.use_vault_credentials {
            vault
                .resolve_for_connection(&conn, &resolved.groups, &resolved.settings)
                .await
                .ok()
                .flatten()
        } else {
            None
        };

        let mut cfg = VncClientConfig::new(conn.host.clone()).with_port(conn.port);
        cfg.password = supplied_password.or_else(|| vault_creds.and_then(|c| c.password));
        if let Some(secs) = time_to_answer(&resolved.settings, Some(&conn)) {
            cfg.reach_timeout_secs = secs;
        }
        if let ProtocolConfig::Vnc(vnc_cfg) = conn.protocol_config {
            cfg.mptcp = vnc_cfg.mptcp;
            if let Some(enc) = vnc_cfg.encoding.as_deref() {
                cfg.prefer_encoding(enc);
            }
        }
        (conn.name, cfg, resolved.history_entry)
    } else {
        let host = input.host.trim().to_string();
        if host.is_empty() {
            return Err("Host cannot be empty".to_string());
        }
        let port = if input.port == 0 { 5900 } else { input.port };
        let mut cfg = VncClientConfig::new(host.clone()).with_port(port);
        cfg.password = supplied_password;
        if let Some(secs) = time_to_answer(&saved_settings(), None) {
            cfg.reach_timeout_secs = secs;
        }
        let history = ConnectionHistoryEntry::new_quick_connect(
            host.clone(),
            port,
            "vnc".to_string(),
            non_empty_trimmed(input.username),
        );
        (host, cfg, history)
    };

    cfg.view_only = input.view_only;

    Ok((title, cfg, history_entry))
}

/// Converts a BGRA dirty rectangle into a binary frame packet containing RGBA pixels.
///
/// Header (12 bytes, 4-byte aligned payload):
/// `[kind=1, 0, x_lo, x_hi, y_lo, y_hi, w_lo, w_hi, h_lo, h_hi, 0, 0, rgba...]`
fn encode_frame_rect(x: u16, y: u16, w: u16, h: u16, bgra: &[u8]) -> Option<Vec<u8>> {
    let expected = usize::from(w).checked_mul(usize::from(h))?.checked_mul(4)?;
    if expected == 0 || bgra.len() < expected {
        return None;
    }

    let mut packet = Vec::with_capacity(12 + expected);
    packet.push(FRAME_KIND_RECT);
    packet.push(0);
    packet.extend_from_slice(&x.to_le_bytes());
    packet.extend_from_slice(&y.to_le_bytes());
    packet.extend_from_slice(&w.to_le_bytes());
    packet.extend_from_slice(&h.to_le_bytes());
    packet.extend_from_slice(&[0, 0]);

    // Copied whole and changed in place: the compiler does many pixels at once.
    packet.extend_from_slice(&bgra[..expected]);
    for px in packet[12..].as_chunks_mut::<4>().0 {
        px.swap(0, 2);
        px[3] = 255; // An opaque framebuffer
    }
    Some(packet)
}

/// The number of channels, the rate and the samples of a piece of sound. The samples start at byte
/// 8, where the frontend can read them in place.
fn encode_audio(format: &AudioFormatInfo, samples: &[u8]) -> Option<Vec<u8>> {
    if !format.is_pcm() || format.bits_per_sample != 16 || samples.is_empty() {
        return None;
    }
    let channels = u8::try_from(format.channels).ok().filter(|c| *c > 0)?;
    let mut packet = Vec::with_capacity(8 + samples.len());
    packet.extend_from_slice(&[FRAME_KIND_AUDIO, channels, 0, 0]);
    packet.extend_from_slice(&format.samples_per_sec.to_le_bytes());
    packet.extend_from_slice(samples);
    Some(packet)
}

/// Encodes a VNC CopyRect blit command into a 16-byte binary packet.
fn encode_copy_rect(dst_x: u16, dst_y: u16, w: u16, h: u16, src_x: u16, src_y: u16) -> Vec<u8> {
    let mut packet = Vec::with_capacity(16);
    packet.push(FRAME_KIND_COPY_RECT);
    packet.push(0);
    packet.extend_from_slice(&dst_x.to_le_bytes());
    packet.extend_from_slice(&dst_y.to_le_bytes());
    packet.extend_from_slice(&w.to_le_bytes());
    packet.extend_from_slice(&h.to_le_bytes());
    packet.extend_from_slice(&src_x.to_le_bytes());
    packet.extend_from_slice(&src_y.to_le_bytes());
    packet.extend_from_slice(&[0, 0]);
    packet
}

#[expect(
    clippy::too_many_lines,
    reason = "explicitly enumerates every RdpClientEvent variant without a wildcard catch-all"
)]
fn pump_rdp_events(
    mut client: RdpClient,
    cmd_tx: &RdpCommandSender,
    on_frame: &Channel<Response>,
    on_event: &Channel<DesktopEvent>,
    record: &SessionRecord,
    files: &RdpFiles,
) {
    let backlog = client.backlog();
    let mut last_error: Option<String> = None;
    let mut audio_format: Option<AudioFormatInfo> = None;

    if let Some(rx) = client.event_receiver() {
        while let Ok(event) = rx.recv() {
            match event {
                RdpClientEvent::Connected { width, height } => {
                    record.mark_ready();
                    let _ = on_event.send(DesktopEvent::Connected {
                        width: u32::from(width),
                        height: u32::from(height),
                        protocol: "rdp".to_string(),
                    });
                    // Safety net for first-login black screen (e.g. xrdp): request a full refresh
                    // immediately after the session reports connected.
                    let _ = cmd_tx.send(RdpClientCommand::RefreshScreen);
                }
                RdpClientEvent::ResolutionChanged { width, height } => {
                    let _ = on_event.send(DesktopEvent::ResolutionChanged {
                        width: u32::from(width),
                        height: u32::from(height),
                    });
                }
                RdpClientEvent::FrameUpdate { rect, data } => {
                    let packet = encode_frame_rect(rect.x, rect.y, rect.width, rect.height, &data);
                    let Some(packet) = packet else {
                        // The page never hears of it.
                        backlog.shown(FrameBacklog::size_of(rect.width, rect.height));
                        continue;
                    };
                    if on_frame.send(Response::new(packet)).is_err() {
                        break;
                    }
                }
                RdpClientEvent::FullFrameUpdate {
                    width,
                    height,
                    data,
                } => {
                    if let Some(packet) = encode_frame_rect(0, 0, width, height, &data)
                        && on_frame.send(Response::new(packet)).is_err()
                    {
                        break;
                    }
                }
                // The clipboard channel only opens with this first, empty list.
                RdpClientEvent::ClipboardInitiateCopy(formats) => {
                    let _ = cmd_tx.send(RdpClientCommand::ClipboardCopy(formats));
                }
                // The engine asks for what was copied on the server: its text, then its files.
                RdpClientEvent::ClipboardPasteRequest(format) => {
                    let _ = cmd_tx.send(RdpClientCommand::RequestClipboardData {
                        format_id: format.id,
                    });
                }
                // The user pastes on the server.
                RdpClientEvent::ClipboardDataReady { format_id, data } => {
                    let _ = cmd_tx.send(RdpClientCommand::ClipboardData { format_id, data });
                }
                RdpClientEvent::ClipboardDataRequest(format) => {
                    // There is no such thing here, but the server waits for an answer.
                    let _ = cmd_tx.send(RdpClientCommand::ClipboardData {
                        format_id: format.id,
                        data: Vec::new(),
                    });
                }
                RdpClientEvent::ClipboardText(text) => {
                    let _ = on_event.send(DesktopEvent::ClipboardText { text });
                }
                RdpClientEvent::Rtt { rtt_ms } => {
                    let _ = on_event.send(DesktopEvent::Rtt { rtt_ms });
                }
                RdpClientEvent::DisplayControlReady => {
                    let _ = on_event.send(DesktopEvent::DisplayControlReady);
                }
                RdpClientEvent::DisplayControlUnavailable {
                    width,
                    height,
                    layout_ignored,
                } => {
                    let _ = on_event.send(DesktopEvent::DisplayControlUnavailable {
                        width: u32::from(width),
                        height: u32::from(height),
                        layout_ignored,
                    });
                }
                RdpClientEvent::CertificateChanged {
                    host,
                    port,
                    new_fingerprint,
                    old_fingerprint,
                } => {
                    last_error = Some(if old_fingerprint.is_some() {
                        format!("TLS certificate changed for {host}:{port}")
                    } else {
                        format!("The certificate of {host}:{port} is not accepted yet")
                    });
                    let _ = on_event.send(DesktopEvent::CertificateChanged {
                        host,
                        port,
                        new_fingerprint,
                        old_fingerprint,
                    });
                }
                RdpClientEvent::Error(msg) | RdpClientEvent::ConnectionLost(msg) => {
                    let msg = explain_unreachable(msg);
                    last_error = Some(msg.clone());
                    let _ = on_event.send(DesktopEvent::Error { message: msg });
                }
                RdpClientEvent::Disconnected => {
                    // First, so that the frontend finds the end in the history.
                    record.finish(None, last_error.clone());
                    let _ = on_event.send(DesktopEvent::Disconnected {
                        reason: last_error.clone(),
                    });
                    break;
                }
                RdpClientEvent::AudioFormatChanged(format) => audio_format = Some(format),
                RdpClientEvent::AudioData { data, .. } => {
                    if let Some(packet) = audio_format
                        .as_ref()
                        .and_then(|format| encode_audio(format, &data))
                        && on_frame.send(Response::new(packet)).is_err()
                    {
                        break;
                    }
                }
                RdpClientEvent::AudioVolume { left, right } => {
                    let _ = on_event.send(DesktopEvent::AudioVolume { left, right });
                }
                RdpClientEvent::AudioClose => audio_format = None,
                RdpClientEvent::SharedFolderRejected { name } => {
                    let _ = on_event.send(DesktopEvent::SharedFolderRejected { name });
                }
                RdpClientEvent::ClipboardFileList(list) => {
                    let (count, bytes) = files.set_offered(list);
                    let _ = on_event.send(DesktopEvent::RemoteFiles { count, bytes });
                }
                RdpClientEvent::ClipboardFileContents { stream_id, data } => {
                    files.part_received(stream_id, data);
                }
                RdpClientEvent::ClipboardFileError { stream_id } => files.part_refused(stream_id),
                RdpClientEvent::FileClipboardUnsupported => files.set_unsupported(),
                RdpClientEvent::FileContentsRequested {
                    stream_id,
                    file_index,
                    is_size_request,
                    offset,
                    requested_size,
                } => {
                    files.being_read();
                    let _ = cmd_tx.send(RdpClientCommand::ProvideFileContents {
                        stream_id,
                        file_index,
                        request_size: is_size_request,
                        offset,
                        length: requested_size,
                    });
                }
                // Intentionally ignored auxiliary RDP events (explicitly enumerated so new core
                // variants produce a compile error until reviewed).
                RdpClientEvent::CursorUpdate { .. }
                | RdpClientEvent::CursorPosition { .. }
                | RdpClientEvent::CursorDefault
                | RdpClientEvent::CursorHidden
                | RdpClientEvent::ClipboardFormatsAvailable(_)
                | RdpClientEvent::ClipboardFileSize { .. }
                | RdpClientEvent::AuthRequired
                | RdpClientEvent::ServerMessage(_)
                | RdpClientEvent::MicrophoneOpened { .. }
                | RdpClientEvent::MicrophoneClosed
                | RdpClientEvent::GraphicsModeActive { .. }
                | RdpClientEvent::H264Unavailable { .. }
                | RdpClientEvent::GfxDecodeFailure { .. }
                | RdpClientEvent::GfxUnsupportedCodec { .. } => {}
            }
        }
    }

    record.finish(None, last_error);
    client.disconnect();
}

fn pump_vnc_events(
    mut client: VncClient,
    on_frame: &Channel<Response>,
    on_event: &Channel<DesktopEvent>,
    record: &SessionRecord,
) {
    let backlog = client.backlog();
    let mut last_error: Option<String> = None;

    if let Some(rx) = client.event_receiver() {
        while let Ok(event) = rx.recv() {
            match event {
                VncClientEvent::Connected => {
                    record.mark_ready();
                    let _ = on_event.send(DesktopEvent::Connected {
                        width: 0,
                        height: 0,
                        protocol: "vnc".to_string(),
                    });
                }
                VncClientEvent::ResolutionChanged { width, height } => {
                    let _ = on_event.send(DesktopEvent::ResolutionChanged { width, height });
                }
                VncClientEvent::FrameUpdate { rect, data } => {
                    let packet = encode_frame_rect(rect.x, rect.y, rect.width, rect.height, &data);
                    let Some(packet) = packet else {
                        // The page never hears of it.
                        backlog.shown(FrameBacklog::size_of(rect.width, rect.height));
                        continue;
                    };
                    if on_frame.send(Response::new(packet)).is_err() {
                        break;
                    }
                }
                VncClientEvent::CopyRect { dst, src } => {
                    let packet =
                        encode_copy_rect(dst.x, dst.y, dst.width, dst.height, src.x, src.y);
                    if on_frame.send(Response::new(packet)).is_err() {
                        break;
                    }
                }
                VncClientEvent::ClipboardText(text) => {
                    let _ = on_event.send(DesktopEvent::ClipboardText { text });
                }
                VncClientEvent::Error(msg) => {
                    let msg = explain_unreachable(msg);
                    last_error = Some(msg.clone());
                    let _ = on_event.send(DesktopEvent::Error { message: msg });
                }
                VncClientEvent::Disconnected => {
                    // First, so that the frontend finds the end in the history.
                    record.finish(None, last_error.clone());
                    let _ = on_event.send(DesktopEvent::Disconnected {
                        reason: last_error.clone(),
                    });
                    break;
                }
                VncClientEvent::CursorUpdate { .. }
                | VncClientEvent::Bell
                | VncClientEvent::AuthRequired => {}
            }
        }
    }

    record.finish(None, last_error);
    client.disconnect();
}

/// Tells the user what to check when nothing answers at the address.
fn explain_unreachable(message: String) -> String {
    let unreachable = message
        .strip_prefix("Connection failed: Failed to connect to ")
        .and_then(|rest| rest.split_once(": "));
    match unreachable {
        Some((server, reason)) => format!(
            "Could not connect to {server}. Check the address and the port, and that the computer is on ({reason})"
        ),
        None => message,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_that_does_not_answer_is_told_in_plain_words() {
        let raw =
            "Connection failed: Failed to connect to [::1]:3389: Connection refused (os error 111)";
        let told = super::explain_unreachable(raw.to_string());
        assert!(
            told.starts_with("Could not connect to [::1]:3389. "),
            "{told}"
        );
        assert!(
            told.ends_with("(Connection refused (os error 111))"),
            "{told}"
        );
        let other = "Authentication failed".to_string();
        assert_eq!(super::explain_unreachable(other.clone()), other);
    }

    #[test]
    fn encode_frame_rect_swaps_bgra_to_opaque_rgba() {
        // 2x1 BGRA pixels: (B=10, G=20, R=30, A=0) and (B=1, G=2, R=3, A=128)
        let bgra = [10, 20, 30, 0, 1, 2, 3, 128];
        let pkt = encode_frame_rect(5, 7, 2, 1, &bgra).expect("valid frame");
        assert_eq!(pkt.len(), 12 + 8);
        assert_eq!(pkt[0], FRAME_KIND_RECT);
        assert_eq!(u16::from_le_bytes([pkt[2], pkt[3]]), 5);
        assert_eq!(u16::from_le_bytes([pkt[4], pkt[5]]), 7);
        assert_eq!(u16::from_le_bytes([pkt[6], pkt[7]]), 2);
        assert_eq!(u16::from_le_bytes([pkt[8], pkt[9]]), 1);
        assert_eq!(&pkt[12..], &[30, 20, 10, 255, 3, 2, 1, 255]);
    }

    #[test]
    fn encode_frame_rect_rejects_empty_or_short_buffer() {
        assert!(encode_frame_rect(0, 0, 0, 10, &[]).is_none());
        assert!(encode_frame_rect(0, 0, 2, 2, &[0u8; 12]).is_none());
    }

    #[test]
    fn encode_copy_rect_packs_coordinates_little_endian() {
        let pkt = encode_copy_rect(100, 200, 320, 240, 10, 20);
        assert_eq!(pkt.len(), 16);
        assert_eq!(pkt[0], FRAME_KIND_COPY_RECT);

        let sound = AudioFormatInfo::cd_quality();
        let pkt = encode_audio(&sound, &[1, 2, 3, 4]).expect("PCM");
        assert_eq!(
            pkt,
            [FRAME_KIND_AUDIO, 2, 0, 0, 0x44, 0xac, 0, 0, 1, 2, 3, 4]
        );
        assert!(encode_audio(&sound, &[]).is_none());

        let pkt = encode_copy_rect(100, 200, 320, 240, 10, 20);
        assert_eq!(u16::from_le_bytes([pkt[2], pkt[3]]), 100);
        assert_eq!(u16::from_le_bytes([pkt[4], pkt[5]]), 200);
        assert_eq!(u16::from_le_bytes([pkt[6], pkt[7]]), 320);
        assert_eq!(u16::from_le_bytes([pkt[8], pkt[9]]), 240);
        assert_eq!(u16::from_le_bytes([pkt[10], pkt[11]]), 10);
        assert_eq!(u16::from_le_bytes([pkt[12], pkt[13]]), 20);
    }

    #[test]
    fn clamp_desktop_dimensions_enforces_even_bounds() {
        assert_eq!(clamp_desktop_dimensions(300, 200), (640, 480));
        assert_eq!(clamp_desktop_dimensions(1365, 769), (1364, 768));
        assert_eq!(clamp_desktop_dimensions(9000, 5000), (4096, 4096));
    }
}
