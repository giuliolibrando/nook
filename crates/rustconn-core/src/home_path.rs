//! Paths in the home folder of the user, as people write them.

use std::path::{Path, PathBuf};

/// `raw` with `~` at its start replaced by the home folder. On Windows `~\` works as `~/` does.
#[must_use]
pub fn expand_tilde(raw: &str) -> PathBuf {
    dirs::home_dir().map_or_else(
        || PathBuf::from(raw),
        |home| expand_tilde_in(raw, &home, cfg!(windows)),
    )
}

fn expand_tilde_in(raw: &str, home: &Path, windows: bool) -> PathBuf {
    let Some(rest) = raw.strip_prefix('~') else {
        return PathBuf::from(raw);
    };
    if rest.is_empty() {
        return home.to_path_buf();
    }
    let rest = rest
        .strip_prefix('/')
        .or_else(|| rest.strip_prefix('\\').filter(|_| windows));
    rest.map_or_else(|| PathBuf::from(raw), |rest| home.join(rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_home_folder_replaces_the_tilde() {
        let home = Path::new("/home/ops");
        for windows in [false, true] {
            let expand = |raw| expand_tilde_in(raw, home, windows);
            assert_eq!(expand("~"), home);
            assert_eq!(expand("~/.ssh/id"), home.join(".ssh/id"));
            assert_eq!(expand("~other/x"), Path::new("~other/x"));
            assert_eq!(expand("/etc/~/x"), Path::new("/etc/~/x"));
        }
        assert_eq!(
            expand_tilde_in(r"~\Desktop", home, true),
            home.join("Desktop")
        );
        assert_eq!(
            expand_tilde_in(r"~\Desktop", home, false),
            Path::new(r"~\Desktop")
        );
    }
}
