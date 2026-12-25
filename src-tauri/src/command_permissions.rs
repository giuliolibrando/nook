//! Checks that every command is allowed to the windows that use it, and that none is left over.

use std::collections::BTreeSet;

fn listed(source: &str, start: &str, end: &str) -> BTreeSet<String> {
    let (_, rest) = source.split_once(start).expect("the start of the list");
    let (list, _) = rest.split_once(end).expect("the end of the list");
    list.lines()
        .map(|line| line.trim().trim_matches([',', '"']))
        .filter(|line| !line.is_empty() && !line.starts_with("//"))
        .map(|line| line.rsplit("::").next().unwrap_or(line).to_string())
        .collect()
}

#[test]
fn every_command_is_allowed_to_a_window() {
    let permissions = include_str!("../permissions/commands.toml");
    let (app, bar) = permissions
        .split_once("identifier = \"allow-server-browser-bar\"")
        .expect("two permissions");
    let app = listed(app, "commands.allow = [", "]");
    let bar = listed(bar, "commands.allow = [", "]");
    let handled = listed(include_str!("lib.rs"), "generate_handler![", "])");
    let allowed: BTreeSet<_> = app.union(&bar).cloned().collect();
    assert_eq!(allowed, handled);

    // Beside its own commands the bar reads the settings, and nothing else.
    let others: Vec<_> = bar.intersection(&app).collect();
    assert_eq!(others, ["get_settings"]);
}
