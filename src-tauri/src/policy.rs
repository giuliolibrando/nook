//! Rules an administrator sets for all users of a computer.
//!
//! On Windows they come from Group Policy: the templates in `packaging/windows/policies` write them
//! to `Software\Policies\Nook`, where a user without administrator rights cannot change them.
//! They are read again each time they matter, and never written into the settings of the user,
//! who gets their own values back when a rule goes away.

use rustconn_core::config::{AppSettings, SecretBackendType};
use serde::{Deserialize, Serialize};

use crate::vault::backend_type_to_id;

/// What a rule can hold in the registry.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    all(not(windows), not(debug_assertions)),
    expect(dead_code, reason = "only Windows has rules")
)]
enum Value {
    Number(u32),
    Text(String),
    List(Vec<String>),
}

/// The rules in force. `None` leaves the choice to the user.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Policy {
    sharing: Option<bool>,
    sharing_with_people: Option<bool>,
    sharing_with_ai: Option<bool>,
    update_check: Option<bool>,
    recording: Option<bool>,
    saving_passwords: Option<bool>,
    ignoring_certificates: Option<bool>,
    /// The vaults that may get passwords, by their identifiers.
    vaults: Option<Vec<String>>,
    logging: Option<bool>,
    log_directory: Option<String>,
    log_retention_days: Option<u32>,
}

/// The rules as the interface needs them, to lock what they decide.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
#[expect(clippy::struct_excessive_bools, reason = "one switch per rule")]
pub(crate) struct PolicyDto {
    /// The fields of the settings that the user cannot change.
    managed: Vec<String>,
    update_check: bool,
    recording: bool,
    saving_passwords: bool,
    ignoring_certificates: bool,
    vaults: Option<Vec<String>>,
}

impl Default for PolicyDto {
    fn default() -> Self {
        Policy::default().dto()
    }
}

/// The rules in force now.
pub(crate) fn current() -> Policy {
    #[cfg(windows)]
    {
        // The rules of the computer come before those of the user.
        let keys = [
            windows_registry::LOCAL_MACHINE,
            windows_registry::CURRENT_USER,
        ]
        .map(|root| root.open(r"Software\Policies\Nook").ok());
        Policy::read(|name| {
            keys.iter()
                .flatten()
                .find_map(|key| registry_value(key, name))
        })
    }
    #[cfg(all(not(windows), debug_assertions, not(test)))]
    {
        // Lets the interface be tried on a system without Group Policy, in development only.
        let rules = std::env::var_os("NOOK_POLICY_FILE")
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .unwrap_or_default();
        Policy::read(|name| json_value(&rules[name]))
    }
    #[cfg(all(not(windows), any(not(debug_assertions), test)))]
    Policy::read(|_| None)
}

#[cfg(windows)]
fn registry_value(key: &windows_registry::Key, name: &str) -> Option<Value> {
    if let Ok(number) = key.get_u32(name) {
        return Some(Value::Number(number));
    }
    if let Ok(text) = key.get_string(name) {
        return Some(Value::Text(text));
    }
    if let Ok(list) = key.get_multi_string(name) {
        return Some(Value::List(list));
    }
    // Something else is there: a rule that cannot be read is not the same as none.
    key.get_type(name).ok().map(|_| Value::Text(String::new()))
}

#[cfg(all(not(windows), debug_assertions, not(test)))]
fn json_value(value: &serde_json::Value) -> Option<Value> {
    use serde_json::Value as Json;
    Some(match value {
        Json::Null => return None,
        Json::Number(n) => Value::Number(u32::try_from(n.as_u64()?).ok()?),
        Json::Array(items) => Value::List(
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect(),
        ),
        other => Value::Text(other.as_str().unwrap_or_default().to_string()),
    })
}

/// Only 1 is a yes, so that a rule written wrongly allows nothing.
fn yes(value: &Value) -> bool {
    match value {
        Value::Number(number) => *number == 1,
        Value::Text(text) => text.trim() == "1",
        Value::List(_) => false,
    }
}

/// Fills in the `%NAME%` parts, which Windows leaves to the program.
fn expand(text: &str, variable: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('%') {
        out.push_str(before);
        let filled = after
            .split_once('%')
            .and_then(|(name, tail)| Some((variable(name)?, tail)));
        if let Some((value, tail)) = filled {
            out.push_str(&value);
            rest = tail;
        } else {
            out.push('%');
            rest = after;
        }
    }
    out + rest
}

impl Policy {
    fn read(value: impl Fn(&str) -> Option<Value>) -> Self {
        let flag = |name: &str| value(name).map(|v| yes(&v));
        // For these a yes leaves the choice to the user.
        let allow = |name: &str| flag(name).filter(|allowed| !allowed);
        Self {
            sharing: allow("AllowSharing"),
            sharing_with_people: allow("AllowSharingWithPeople"),
            sharing_with_ai: allow("AllowSharingWithAI"),
            update_check: allow("AllowUpdateCheck"),
            recording: allow("AllowSessionRecording"),
            saving_passwords: allow("AllowSavingPasswords"),
            ignoring_certificates: allow("AllowIgnoringCertificates"),
            vaults: value("AllowedVaults").map(|v| {
                let names = match v {
                    Value::List(names) => names,
                    Value::Text(text) => text.split([',', ';']).map(str::to_string).collect(),
                    Value::Number(_) => Vec::new(),
                };
                names
                    .iter()
                    .map(|name| name.trim().to_ascii_lowercase())
                    .filter(|name| !name.is_empty())
                    .collect()
            }),
            logging: flag("SessionLogging"),
            log_directory: value("SessionLogDirectory").and_then(|v| match v {
                Value::Text(text) if !text.trim().is_empty() => {
                    Some(expand(text.trim(), |name| std::env::var(name).ok()))
                }
                _ => None,
            }),
            log_retention_days: value("SessionLogRetentionDays").and_then(|v| match v {
                Value::Number(days) => Some(days.clamp(1, 3650)),
                _ => None,
            }),
        }
    }

    pub(crate) fn dto(&self) -> PolicyDto {
        let managed = [
            ("sharing_enabled", self.sharing.is_some()),
            ("person_sharing_enabled", self.sharing_with_people.is_some()),
            ("ai_sharing_enabled", self.sharing_with_ai.is_some()),
            ("ai_all_connections", self.forbids_sharing_with_ai()),
            ("logging_enabled", self.logging.is_some()),
            ("logging_directory", self.log_directory.is_some()),
            ("logging_retention_days", self.log_retention_days.is_some()),
        ];
        PolicyDto {
            managed: managed
                .iter()
                .filter(|(_, is_managed)| *is_managed)
                .map(|(name, _)| (*name).to_string())
                .collect(),
            update_check: self.allows_update_check(),
            recording: self.allows_recording(),
            saving_passwords: self.saving_passwords.unwrap_or(true),
            ignoring_certificates: self.allows_ignoring_certificates(),
            vaults: self.vaults.clone(),
        }
    }

    fn forbids_sharing_with_ai(&self) -> bool {
        self.sharing == Some(false) || self.sharing_with_ai == Some(false)
    }

    /// Puts the rules over the settings of the user. The result is for use, not for saving.
    pub(crate) fn apply(&self, settings: &mut AppSettings) {
        let set = |target: &mut bool, rule: Option<bool>| *target = rule.unwrap_or(*target);
        set(&mut settings.ui.sharing_enabled, self.sharing);
        set(
            &mut settings.ui.person_sharing_enabled,
            self.sharing_with_people,
        );
        set(&mut settings.ui.ai_sharing_enabled, self.sharing_with_ai);
        if self.forbids_sharing_with_ai() {
            settings.ui.ai_all_connections = false;
        }
        set(&mut settings.logging.enabled, self.logging);
        if let Some(directory) = &self.log_directory {
            settings.logging.log_directory = directory.into();
        }
        if let Some(days) = self.log_retention_days {
            settings.logging.retention_days = days;
        }
    }

    /// Puts back what the user had chosen where a rule decides, before `settings` are saved.
    pub(crate) fn keep_own(&self, settings: &mut AppSettings, own: &AppSettings) {
        if self.sharing.is_some() {
            settings.ui.sharing_enabled = own.ui.sharing_enabled;
        }
        if self.sharing_with_people.is_some() {
            settings.ui.person_sharing_enabled = own.ui.person_sharing_enabled;
        }
        if self.sharing_with_ai.is_some() {
            settings.ui.ai_sharing_enabled = own.ui.ai_sharing_enabled;
        }
        if self.forbids_sharing_with_ai() {
            settings.ui.ai_all_connections = own.ui.ai_all_connections;
        }
        if self.logging.is_some() {
            settings.logging.enabled = own.logging.enabled;
        }
        if self.log_directory.is_some() {
            settings
                .logging
                .log_directory
                .clone_from(&own.logging.log_directory);
        }
        if self.log_retention_days.is_some() {
            settings.logging.retention_days = own.logging.retention_days;
        }
    }

    /// Whether every session is logged, or none, whatever a connection says.
    pub(crate) const fn decides_logging(&self) -> bool {
        self.logging.is_some()
    }

    pub(crate) fn allows_update_check(&self) -> bool {
        self.update_check.unwrap_or(true)
    }

    pub(crate) fn allows_recording(&self) -> bool {
        self.recording.unwrap_or(true)
    }

    pub(crate) fn allows_ignoring_certificates(&self) -> bool {
        self.ignoring_certificates.unwrap_or(true)
    }

    /// Whether passwords may be saved in this kind of vault.
    pub(crate) fn allows_vault(&self, vault: SecretBackendType) -> bool {
        self.vaults
            .as_ref()
            .is_none_or(|allowed| allowed.iter().any(|id| id == backend_type_to_id(vault)))
    }

    /// Refuses to save a password where the rules forbid it.
    pub(crate) fn check_saving(&self, vault: SecretBackendType) -> Result<(), String> {
        if self.saving_passwords == Some(false) {
            return Err("Your organization does not allow passwords to be saved".to_string());
        }
        if !self.allows_vault(vault) {
            return Err(format!(
                "Your organization does not allow passwords in {}",
                vault.display_name()
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy(rules: &[(&str, Value)]) -> Policy {
        Policy::read(|name| {
            rules
                .iter()
                .find(|(rule, _)| *rule == name)
                .map(|(_, value)| value.clone())
        })
    }

    #[test]
    fn without_rules_nothing_changes() {
        let none = policy(&[]);
        assert_eq!(none, Policy::default());
        let own = AppSettings::default();
        let mut settings = own.clone();
        none.apply(&mut settings);
        assert_eq!(settings, own);
        assert!(none.dto().managed.is_empty());
        assert!(none.check_saving(SecretBackendType::Pass).is_ok());
        assert!(none.allows_recording() && none.allows_update_check());
        assert!(none.allows_ignoring_certificates() && !none.decides_logging());
    }

    #[test]
    fn a_rule_against_sharing_also_closes_the_access_to_everything() {
        let mut own = AppSettings::default();
        own.ui.ai_all_connections = true;
        for (name, value, open) in [
            ("AllowSharing", 0, false),
            ("AllowSharingWithAI", 0, false),
            ("AllowSharingWithAI", 1, true),
        ] {
            let rules = policy(&[(name, Value::Number(value))]);
            let mut used = own.clone();
            rules.apply(&mut used);
            assert_eq!(used.ui.ai_all_connections, open, "{name} {value}");
            assert_eq!(
                rules
                    .dto()
                    .managed
                    .iter()
                    .any(|m| m == "ai_all_connections"),
                !open,
                "{name} {value}"
            );
            rules.keep_own(&mut used, &own);
            assert!(used.ui.ai_all_connections);
        }
    }

    #[test]
    fn a_rule_wins_and_the_choice_of_the_user_comes_back() {
        let rules = policy(&[
            ("AllowSharing", Value::Number(0)),
            ("AllowSharingWithAI", Value::Number(1)),
            ("SessionLogging", Value::Number(1)),
            ("SessionLogRetentionDays", Value::Number(90)),
            ("SessionLogDirectory", Value::Text("/var/log/nook".into())),
        ]);
        let own = AppSettings::default();
        let mut used = own.clone();
        rules.apply(&mut used);
        assert!(!used.ui.sharing_enabled && used.logging.enabled);
        assert_eq!(used.logging.retention_days, 90);
        assert_eq!(
            used.logging.log_directory,
            std::path::Path::new("/var/log/nook")
        );
        // Allowing something leaves it to the user.
        assert_eq!(
            rules.dto().managed,
            [
                "sharing_enabled",
                "ai_all_connections",
                "logging_enabled",
                "logging_directory",
                "logging_retention_days"
            ]
        );
        used.ui.screenshot_preview = true;
        rules.keep_own(&mut used, &own);
        let mut expected = own;
        expected.ui.screenshot_preview = true;
        assert_eq!(used, expected);
    }

    #[test]
    fn a_rule_that_makes_no_sense_allows_nothing() {
        for value in [Value::Number(7), Value::Text("yes".into())] {
            let rules = policy(&[
                ("AllowSavingPasswords", value.clone()),
                ("AllowSessionRecording", value),
            ]);
            assert!(!rules.allows_recording());
            assert!(rules.check_saving(SecretBackendType::Pass).is_err());
        }
        let rules = policy(&[("AllowedVaults", Value::Number(1))]);
        assert!(rules.check_saving(SecretBackendType::Pass).is_err());
    }

    #[test]
    fn only_the_listed_vaults_get_passwords() {
        for list in [
            Value::List(vec!["Bitwarden ".into(), String::new(), "kdbx_file".into()]),
            Value::Text("bitwarden; kdbx_file".into()),
        ] {
            let rules = policy(&[("AllowedVaults", list)]);
            assert!(rules.check_saving(SecretBackendType::Bitwarden).is_ok());
            assert!(rules.check_saving(SecretBackendType::KdbxFile).is_ok());
            assert!(!rules.allows_vault(SecretBackendType::EncryptedFile));
        }
    }

    #[test]
    fn a_directory_can_name_the_user() {
        let user = |name: &str| (name == "USERNAME").then(|| "ann".to_string());
        assert_eq!(
            expand(r"\\srv\logs\%USERNAME%\nook", user),
            r"\\srv\logs\ann\nook"
        );
        assert_eq!(expand("100% %NONE% %USERNAME%", user), "100% %NONE% ann");
    }

    /// Every rule has its entry in the templates, and the templates name no other.
    #[test]
    fn the_templates_offer_every_rule() {
        let admx = include_str!("../../packaging/windows/policies/nook.admx");
        let asked = std::cell::RefCell::new(Vec::new());
        Policy::read(|name| {
            asked.borrow_mut().push(name.to_string());
            None
        });
        let mut offered: Vec<String> = admx
            .split("valueName=\"")
            .skip(1)
            .filter_map(|rest| rest.split('"').next().map(str::to_string))
            .collect();
        offered.sort();
        let mut asked = asked.into_inner();
        asked.sort();
        assert_eq!(asked, offered);

        for adml in [
            include_str!("../../packaging/windows/policies/en-US/nook.adml"),
            include_str!("../../packaging/windows/policies/it-IT/nook.adml"),
        ] {
            for rest in admx.split("$(string.").skip(1) {
                let id = rest.split(')').next().unwrap_or_default();
                assert!(adml.contains(&format!("<string id=\"{id}\">")), "{id}");
            }
            for rest in admx.split("$(presentation.").skip(1) {
                let id = rest.split(')').next().unwrap_or_default();
                assert!(
                    adml.contains(&format!("<presentation id=\"{id}\">")),
                    "{id}"
                );
            }
            for vault in [
                SecretBackendType::LibSecret,
                SecretBackendType::EncryptedFile,
                SecretBackendType::PortableEncryptedFile,
                SecretBackendType::KdbxFile,
                SecretBackendType::Bitwarden,
                SecretBackendType::OnePassword,
                SecretBackendType::Passbolt,
                SecretBackendType::ProtonPass,
            ] {
                assert!(adml.contains(backend_type_to_id(vault)), "{vault:?}");
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn rules_are_read_from_the_registry() {
        let path = format!(r"Software\NookTest{}", std::process::id());
        let root = windows_registry::CURRENT_USER;
        let key = root.create(&path).expect("create");
        key.set_u32("AllowSharing", 0).expect("number");
        key.set_multi_string("AllowedVaults", &["bitwarden", "onepassword"])
            .expect("list");
        key.set_expand_string("SessionLogDirectory", r"D:\logs")
            .expect("text");
        key.set_string("AllowSessionRecording", "maybe")
            .expect("no number");
        let rules = Policy::read(|name| registry_value(&key, name));
        root.remove_tree(&path).expect("remove");
        assert_eq!(rules.sharing, Some(false));
        assert!(rules.allows_vault(SecretBackendType::OnePassword));
        assert!(!rules.allows_vault(SecretBackendType::EncryptedFile));
        assert_eq!(rules.log_directory.as_deref(), Some(r"D:\logs"));
        assert!(!rules.allows_recording());
        assert!(rules.allows_update_check());
    }
}
