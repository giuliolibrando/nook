//! The lock with a password: while it is closed the windows show nothing and the commands of the
//! interface are refused. The sessions keep running.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use rustconn_core::config::{AppLock, ConfigManager};
use rustconn_core::error::ConfigResult;
use secrecy::SecretString;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

/// What a refused command answers. The interface waits for the lock to open and asks again.
pub(crate) const LOCKED: &str = "Nook is locked";
const CHANGED_EVENT: &str = "app-lock:changed";
/// Wrong passwords in a row before each other one has to wait.
const FREE_ATTEMPTS: u32 = 3;

/// The commands that work while the app is locked: those of the lock itself, those that a running
/// session needs, and those of a window that opens or closes.
const ALLOWED: &[&str] = &[
    // Sessions go on under the lock.
    "pty_shown",
    "app_lock_state_cmd",
    "unlock_app_cmd",
    "lock_app_cmd",
    "note_activity_cmd",
    "get_settings",
    "translate_menu_cmd",
    "quit_app_cmd",
    // The answers of a terminal to the program that runs in it.
    "write_pty",
    "resize_pty",
    // The keys and buttons that were down when it locked have to come up.
    "desktop_key",
    "desktop_mouse_button",
    "desktop_resize",
    "desktop_frames_shown",
    "desktop_refresh",
    "desktop_set_visible",
];

pub(crate) struct AppLockState {
    enabled: AtomicBool,
    locked: AtomicBool,
    idle_minutes: AtomicU32,
    last_activity: Mutex<SystemTime>,
    /// One attempt at a time, so that several together cannot go around the wait.
    attempts: tokio::sync::Mutex<Attempts>,
}

#[derive(Default)]
struct Attempts {
    wrong: u32,
    last: Option<Instant>,
}

impl Attempts {
    /// How long the next attempt has to wait still.
    fn wait(&self) -> Duration {
        let Some(last) = self.last.filter(|_| self.wrong >= FREE_ATTEMPTS) else {
            return Duration::ZERO;
        };
        let delay = 5u64 << (self.wrong - FREE_ATTEMPTS).min(6);
        Duration::from_secs(delay).saturating_sub(last.elapsed())
    }

    fn note(&mut self, right: bool) {
        self.wrong = if right {
            0
        } else {
            self.wrong.saturating_add(1)
        };
        self.last = Some(Instant::now());
    }
}

/// What the interface knows about the lock.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct AppLockDto {
    enabled: bool,
    locked: bool,
    idle_minutes: u32,
}

impl AppLockState {
    /// Closed from the start when a lock is set, or when its file cannot be read.
    pub(crate) fn at_startup() -> Self {
        let lock = ConfigManager::new().and_then(|cm| cm.load_app_lock());
        let enabled = !matches!(lock, Ok(None));
        let lock = lock.ok().flatten();
        let minutes = lock.as_ref().map_or(0, |l| l.idle_minutes);
        let wrong = lock.map_or(0, |l| l.wrong_attempts);
        Self {
            enabled: AtomicBool::new(enabled),
            locked: AtomicBool::new(enabled),
            idle_minutes: AtomicU32::new(minutes),
            last_activity: Mutex::new(SystemTime::now()),
            attempts: tokio::sync::Mutex::new(Attempts {
                wrong,
                last: (wrong > 0).then(Instant::now),
            }),
        }
    }

    pub(crate) fn is_locked(&self) -> bool {
        self.locked.load(Ordering::SeqCst)
    }

    /// Whether the interface may run `command` now.
    pub(crate) fn allows(&self, command: &str) -> bool {
        !self.is_locked() || ALLOWED.contains(&command)
    }

    fn dto(&self) -> AppLockDto {
        AppLockDto {
            enabled: self.enabled.load(Ordering::SeqCst),
            locked: self.is_locked(),
            idle_minutes: self.idle_minutes.load(Ordering::SeqCst),
        }
    }

    fn touch(&self) {
        *self
            .last_activity
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = SystemTime::now();
    }

    /// Whether nobody has used the app for the time that was set. By the clock of the computer,
    /// so the time in which it slept counts too.
    fn is_idle(&self, now: SystemTime) -> bool {
        let minutes = self.idle_minutes.load(Ordering::SeqCst);
        if minutes == 0 || !self.enabled.load(Ordering::SeqCst) {
            return false;
        }
        let last = *self
            .last_activity
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let Ok(idle) = now.duration_since(last) else {
            // The clock was set back.
            self.touch();
            return false;
        };
        idle >= Duration::from_secs(u64::from(minutes) * 60)
    }

    /// Checks `password` against the lock that is set. `false` when it is wrong.
    async fn check(&self, password: String) -> Result<bool, String> {
        let mut attempts = self.attempts.lock().await;
        let wait = attempts.wait();
        if !wait.is_zero() {
            let seconds = wait.as_secs() + 1;
            return Err(format!(
                "Too many wrong passwords. Try again in {seconds} s"
            ));
        }
        let password = SecretString::from(password);
        let checked = tokio::task::spawn_blocking(move || -> ConfigResult<bool> {
            let cm = ConfigManager::new()?;
            // Without its file there is no lock left to open.
            let Some(mut lock) = cm.load_app_lock()? else {
                return Ok(true);
            };
            let right = lock.verify(&password)?;
            let wrong = if right {
                0
            } else {
                lock.wrong_attempts.saturating_add(1)
            };
            if wrong != lock.wrong_attempts {
                lock.wrong_attempts = wrong;
                if let Err(err) = cm.save_app_lock(&lock) {
                    tracing::warn!(%err, "The wrong passwords were not counted");
                }
            }
            Ok(right)
        })
        .await
        .map_err(|e| format!("The password could not be checked: {e}"))?;
        let right = checked.map_err(|e| format!("The password could not be checked: {e}"))?;
        attempts.note(right);
        drop(attempts);
        Ok(right)
    }

    async fn require(&self, password: Option<String>) -> Result<(), String> {
        if !self.enabled.load(Ordering::SeqCst) {
            return Ok(());
        }
        if self.check(password.unwrap_or_default()).await? {
            return Ok(());
        }
        Err("The current password is wrong".to_string())
    }
}

/// Closes or opens the lock, and tells every window.
fn set_locked(app: &AppHandle, locked: bool) {
    let state = app.state::<AppLockState>();
    if state.locked.swap(locked, Ordering::SeqCst) != locked {
        crate::server_browser::hide_all(app, locked);
    }
    state.touch();
    let _ = app.emit(CHANGED_EVENT, state.dto());
}

/// Locks the app when nobody uses it for the time that was set.
pub(crate) fn watch(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(5)).await;
            let state = app.state::<AppLockState>();
            if !state.is_locked() && state.is_idle(SystemTime::now()) {
                set_locked(&app, true);
            }
        }
    });
}

#[tauri::command]
pub(crate) fn app_lock_state_cmd(state: State<'_, AppLockState>) -> AppLockDto {
    state.dto()
}

#[tauri::command]
pub(crate) fn note_activity_cmd(app: AppHandle, state: State<'_, AppLockState>) {
    // After the computer slept the mouse moves before the time is looked at.
    if state.is_idle(SystemTime::now()) {
        set_locked(&app, true);
    } else {
        state.touch();
    }
}

#[tauri::command]
pub(crate) fn lock_app_cmd(app: AppHandle, state: State<'_, AppLockState>) {
    if state.enabled.load(Ordering::SeqCst) {
        set_locked(&app, true);
    }
}

/// Opens the lock. `false` when the password is wrong.
#[tauri::command]
pub(crate) async fn unlock_app_cmd(
    app: AppHandle,
    state: State<'_, AppLockState>,
    password: String,
) -> Result<bool, String> {
    let right = state.check(password).await?;
    if right {
        set_locked(&app, false);
    }
    Ok(right)
}

/// Sets a lock, or gives the one that is set another password.
#[tauri::command]
pub(crate) async fn set_app_lock_cmd(
    app: AppHandle,
    state: State<'_, AppLockState>,
    current: Option<String>,
    password: String,
    idle_minutes: u32,
) -> Result<AppLockDto, String> {
    state.require(current).await?;
    let password = SecretString::from(password);
    tokio::task::spawn_blocking(move || {
        ConfigManager::new()?.save_app_lock(&AppLock::new(&password, idle_minutes)?)
    })
    .await
    .map_err(|e| format!("The lock could not be saved: {e}"))?
    .map_err(|e| format!("The lock could not be saved: {e}"))?;
    state.idle_minutes.store(idle_minutes, Ordering::SeqCst);
    state.enabled.store(true, Ordering::SeqCst);
    set_locked(&app, false);
    Ok(state.dto())
}

/// Changes after how many minutes the app locks by itself; 0 for never.
#[tauri::command]
pub(crate) fn set_app_lock_idle_cmd(
    app: AppHandle,
    state: State<'_, AppLockState>,
    idle_minutes: u32,
) -> Result<AppLockDto, String> {
    let saved = ConfigManager::new().and_then(|cm| {
        if let Some(mut lock) = cm.load_app_lock()? {
            lock.idle_minutes = idle_minutes;
            cm.save_app_lock(&lock)?;
        }
        Ok(())
    });
    saved.map_err(|e| format!("The lock could not be saved: {e}"))?;
    state.idle_minutes.store(idle_minutes, Ordering::SeqCst);
    set_locked(&app, false);
    Ok(state.dto())
}

#[tauri::command]
pub(crate) async fn remove_app_lock_cmd(
    app: AppHandle,
    state: State<'_, AppLockState>,
    current: String,
) -> Result<AppLockDto, String> {
    state.require(Some(current)).await?;
    ConfigManager::new()
        .and_then(|cm| cm.remove_app_lock())
        .map_err(|e| format!("The lock could not be removed: {e}"))?;
    state.enabled.store(false, Ordering::SeqCst);
    set_locked(&app, false);
    Ok(state.dto())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(minutes: u32) -> AppLockState {
        AppLockState {
            enabled: AtomicBool::new(true),
            locked: AtomicBool::new(false),
            idle_minutes: AtomicU32::new(minutes),
            last_activity: Mutex::new(SystemTime::now()),
            attempts: tokio::sync::Mutex::default(),
        }
    }

    #[test]
    fn a_locked_app_runs_only_what_the_lock_and_the_sessions_need() {
        let state = state(0);
        assert!(state.allows("get_inventory"));
        state.locked.store(true, Ordering::SeqCst);
        for refused in [
            "get_inventory",
            "spawn_connection",
            "reveal_connection_secret_cmd",
            "remove_app_lock_cmd",
            "set_app_lock_cmd",
        ] {
            assert!(!state.allows(refused), "{refused}");
        }
        assert!(state.allows("unlock_app_cmd") && state.allows("write_pty"));
    }

    #[test]
    fn it_locks_after_the_minutes_that_were_set() {
        let now = SystemTime::now();
        let later = |minutes: u64| now + Duration::from_secs(minutes * 60 + 1);
        assert!(!state(5).is_idle(later(4)));
        assert!(state(5).is_idle(later(5)));
        assert!(!state(0).is_idle(later(600)));
        let off = state(5);
        off.enabled.store(false, Ordering::SeqCst);
        assert!(!off.is_idle(later(600)));
    }

    #[test]
    fn wrong_passwords_in_a_row_have_to_wait_longer_and_longer() {
        let mut attempts = Attempts::default();
        for _ in 0..FREE_ATTEMPTS - 1 {
            attempts.note(false);
            assert!(attempts.wait().is_zero());
        }
        attempts.note(false);
        let first = attempts.wait();
        assert!(first > Duration::from_secs(4));
        attempts.note(false);
        assert!(attempts.wait() > first);
        // As after a restart, which reads how many there were.
        attempts.last = Some(Instant::now());
        assert!(!attempts.wait().is_zero());
        attempts.wrong = u32::MAX - 1;
        assert!(attempts.wait() <= Duration::from_secs(320));
        attempts.note(true);
        assert!(attempts.wait().is_zero());
    }
}
