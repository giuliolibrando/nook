//! The environment label of a connection or group: production, staging, development or one of
//! the user's own. Nook asks before risky actions in those that are protected.
//!
//! It is stored as one string, and only when it is set.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use uuid::Uuid;

use super::ConnectionGroup;

/// Longest custom label kept, in characters.
pub const MAX_ENVIRONMENT_LABEL_CHARS: usize = 24;

/// The environment a connection or group belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub enum Environment {
    /// Not set here: the nearest parent group decides.
    #[default]
    Inherit,
    /// A production system. Guardrails apply.
    Production,
    /// A staging or pre-production system.
    Staging,
    /// A development or test system.
    Development,
    /// Any other user-chosen label, for example `"Lab"`.
    Other(String),
}

impl Environment {
    /// Builds a value from its stored text. Known names and their aliases
    /// (`prod`, `prd`, `live`, `stage`, `dev`; any case) map to their variant,
    /// so the badge and the Production guardrail always agree. The match is
    /// on the whole label only, an empty text or `inherit` to [`Environment::Inherit`],
    /// anything else becomes a sanitised [`Environment::Other`].
    #[must_use]
    pub fn from_label(text: &str) -> Self {
        let label = sanitize_label(text);
        match label.to_lowercase().as_str() {
            "" | "inherit" => Self::Inherit,
            "production" | "prod" | "prd" | "live" => Self::Production,
            "staging" | "stage" => Self::Staging,
            "development" | "dev" => Self::Development,
            _ => Self::Other(label),
        }
    }

    /// The text written to the configuration. Empty for `Inherit`.
    #[must_use]
    pub fn as_stored(&self) -> &str {
        match self {
            Self::Inherit => "",
            Self::Production => "production",
            Self::Staging => "staging",
            Self::Development => "development",
            Self::Other(label) => label,
        }
    }

    /// True when the value is not set here.
    #[must_use]
    pub const fn is_inherit(&self) -> bool {
        matches!(self, Self::Inherit)
    }
}

impl Serialize for Environment {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_stored())
    }
}

impl<'de> Deserialize<'de> for Environment {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Ok(Self::from_label(&text))
    }
}

/// Trims, drops control and format characters (bidi overrides, zero-width
/// marks: Unicode category Cf) and limits the length of a custom label.
fn sanitize_label(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() && !is_format_char(*c))
        .collect::<String>()
        .trim()
        .chars()
        .take(MAX_ENVIRONMENT_LABEL_CHARS)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// True for the Unicode format characters (category Cf) that can reorder or
/// hide text in a label: bidi controls, zero-width marks, tag characters.
const fn is_format_char(c: char) -> bool {
    matches!(
        c as u32,
        0x00AD
            | 0x0600..=0x0605
            | 0x061C
            | 0x06DD
            | 0x070F
            | 0x08E2
            | 0x180E
            | 0x200B..=0x200F
            | 0x202A..=0x202E
            | 0x2060..=0x2064
            | 0x2066..=0x206F
            | 0xFEFF
            | 0xFFF9..=0xFFFB
            | 0x110BD
            | 0x1D173..=0x1D17A
            | 0xE0001
            | 0xE0020..=0xE007F
    )
}

/// The environment a group gives to what is in it: its own, or that of the nearest group above.
#[must_use]
pub fn effective_group_environment(group_id: Uuid, groups: &[ConnectionGroup]) -> Environment {
    let mut current = Some(group_id);
    // As many steps as there are groups, which also ends a circle in a damaged tree.
    for _ in groups {
        let Some(group) = current.and_then(|id| groups.iter().find(|g| g.id == id)) else {
            break;
        };
        if !group.environment.is_inherit() {
            return group.environment.clone();
        }
        current = group.parent_id;
    }
    Environment::Inherit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_has_the_environment_of_the_nearest_one_above() {
        let mut root = ConnectionGroup::new("root".into());
        let mut mid = ConnectionGroup::with_parent("mid".into(), root.id);
        let leaf = ConnectionGroup::with_parent("leaf".into(), mid.id);
        root.environment = Environment::Production;
        let of_leaf = |groups: &[ConnectionGroup]| effective_group_environment(leaf.id, groups);
        let groups = [root.clone(), mid.clone(), leaf.clone()];
        assert_eq!(of_leaf(&groups), Environment::Production);
        mid.environment = Environment::Development;
        let groups = [root, mid.clone(), leaf.clone()];
        assert_eq!(of_leaf(&groups), Environment::Development);
        mid.environment = Environment::Inherit;
        mid.parent_id = Some(leaf.id);
        assert_eq!(of_leaf(&[mid, leaf.clone()]), Environment::Inherit);
    }

    #[test]
    fn known_names_are_recognised_and_labels_cleaned() {
        for (text, stored) in [
            ("prod", "production"),
            (" PRD ", "production"),
            ("Live", "production"),
            ("pr\u{200B}od", "production"),
            ("stage", "staging"),
            ("DEV", "development"),
            ("prod-eu", "prod-eu"),
            ("La\u{202E}b\n", "Lab"),
            ("Тест", "Тест"),
            ("inherit", ""),
            ("\u{202E}\u{2066}", ""),
        ] {
            assert_eq!(Environment::from_label(text).as_stored(), stored, "{text}");
        }
        let long = Environment::from_label(&"x".repeat(100));
        assert_eq!(long.as_stored().len(), MAX_ENVIRONMENT_LABEL_CHARS);
    }

    #[test]
    fn a_group_without_environment_is_stored_without_the_key() {
        let mut group = ConnectionGroup::new("g".into());
        assert!(!toml::to_string(&group).unwrap().contains("environment"));
        group.environment = Environment::Production;
        let text = toml::to_string(&group).unwrap();
        assert!(text.contains("environment = \"production\""));
        let read: ConnectionGroup = toml::from_str(&text).unwrap();
        assert_eq!(read.environment, Environment::Production);
    }
}
