//! Nook on the X11 display of another computer, as with `ssh -X`.
//!
//! With hardware acceleration `WebKitGTK` sends the whole window at each change, even for the
//! blinking caret: megabytes that a network queues up, so that what is typed shows seconds
//! later. Without it, only the part that changed is sent.

use std::ffi::OsStr;

const NO_ACCELERATION: &str = "WEBKIT_DISABLE_COMPOSITING_MODE";

/// Whether the display of the environment is an X11 display reached over the network.
fn is_remote() -> bool {
    let set = |name| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    !set("WAYLAND_DISPLAY") && std::env::var_os("DISPLAY").is_some_and(|name| over_network(&name))
}

/// Whether the name of a display has a host, as `localhost:10.0` that ssh sets.
fn over_network(display: &OsStr) -> bool {
    display
        .to_str()
        .and_then(|name| name.rsplit_once(':'))
        .is_some_and(|(host, _)| !host.is_empty() && host != "unix" && !host.contains('/'))
}

/// Turns hardware acceleration off for a remote display, unless the user decided about it.
/// Only for the start of the program, when it has no other thread.
#[expect(unsafe_code, reason = "WebKitGTK reads this only from the environment")]
pub(super) fn prepare() {
    if is_remote() && std::env::var_os(NO_ACCELERATION).is_none() {
        // SAFETY: called first in `run`, before anything starts a thread.
        unsafe { std::env::set_var(NO_ACCELERATION, "1") };
    }
}

/// Turns the animations off for a remote display: each step of them is sent.
pub(super) fn calm() {
    use gtk::prelude::GtkSettingsExt;

    if is_remote()
        && let Some(settings) = gtk::Settings::default()
    {
        settings.set_gtk_enable_animations(false);
    }
}

#[cfg(test)]
mod tests {
    use super::over_network;

    #[test]
    fn a_display_with_a_host_is_remote() {
        for (name, remote) in [
            ("localhost:10.0", true),
            ("192.0.2.7:0", true),
            ("desk.example.org:1.0", true),
            (":0", false),
            (":1.0", false),
            ("unix:0", false),
            ("/tmp/launch/org.example:0", false),
            ("", false),
        ] {
            assert_eq!(over_network(name.as_ref()), remote, "{name}");
        }
    }
}
