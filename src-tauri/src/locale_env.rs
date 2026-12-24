//! UTF-8 locale for child processes when the app was started without one, as from the Finder.

/// `LC_CTYPE=UTF-8` is valid on macOS only. `ssh` and `mosh` forward it, and servers then end up
/// without a usable locale: `mosh-server` refuses to start.
const MACOS_ONLY_CTYPE: &str = "UTF-8";

/// Returns the variables to set so that a child runs, and forwards, a UTF-8 locale that exists
/// on other systems too.
pub(crate) fn utf8_locale_overrides() -> Vec<(&'static str, &'static str)> {
    if cfg!(windows) {
        return Vec::new();
    }
    let default = if cfg!(target_os = "macos") {
        "en_US.UTF-8"
    } else {
        "C.UTF-8"
    };
    overrides_for(|key| std::env::var(key).ok(), default)
}

fn overrides_for(
    get: impl Fn(&str) -> Option<String>,
    default: &'static str,
) -> Vec<(&'static str, &'static str)> {
    let set = |key: &str| get(key).filter(|v| !v.trim().is_empty());
    let is_utf8 = |value: &String| {
        let upper = value.to_ascii_uppercase();
        upper.contains("UTF-8") || upper.contains("UTF8")
    };
    let ctype = set("LC_CTYPE");
    let mut overrides = Vec::new();
    // The first variable that is set decides the character encoding.
    let effective = set("LC_ALL")
        .or_else(|| ctype.clone())
        .or_else(|| set("LANG"));
    let has_utf8 = effective.as_ref().is_some_and(is_utf8);
    if !has_utf8 {
        overrides.push(("LANG", default));
    }
    if ctype.is_some_and(|v| v == MACOS_ONLY_CTYPE || !has_utf8) {
        overrides.push(("LC_CTYPE", default));
    }
    overrides
}

#[cfg(test)]
mod tests {
    use super::overrides_for;

    fn with(vars: &[(&str, &str)]) -> Vec<(&'static str, &'static str)> {
        overrides_for(
            |key| {
                vars.iter()
                    .find(|(k, _)| *k == key)
                    .map(|(_, v)| (*v).to_string())
            },
            "en_US.UTF-8",
        )
    }

    #[test]
    fn never_forwards_a_locale_that_only_macos_knows() {
        assert_eq!(with(&[]), [("LANG", "en_US.UTF-8")]);
        assert_eq!(
            with(&[("LC_CTYPE", "UTF-8")]),
            [("LC_CTYPE", "en_US.UTF-8")]
        );
        assert_eq!(
            with(&[("LANG", "it_IT.UTF-8"), ("LC_CTYPE", "C")]),
            [("LANG", "en_US.UTF-8"), ("LC_CTYPE", "en_US.UTF-8")]
        );
    }

    #[test]
    fn keeps_a_working_locale() {
        assert_eq!(with(&[("LANG", "it_IT.UTF-8")]), []);
        assert_eq!(with(&[("LC_ALL", "de_DE.utf8"), ("LANG", "C")]), []);
    }
}
