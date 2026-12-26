//! Answers the prompts of a terminal session with the rules saved in its connection.
//!
//! The rules see one line at a time, without colors: the lines that end, and the one the cursor is
//! on, which is where a prompt waits. A line that got its answer is not looked at again, so the
//! echo of the answer cannot trigger the rule once more.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use rustconn_core::automation::{ExpectEngine, ExpectRule, builtin_templates};
use rustconn_core::config::AppSettings;
use rustconn_core::models::{Connection, ConnectionGroup};
use rustconn_core::proxmox::is_old_sudo_rule;
use serde::Serialize;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::conn_detail::ExpectRuleDto;
use crate::inventory::resolve_username;

/// The most of a line without an end that is kept.
const MAX_LINE: usize = 4096;

/// What to type, and how long to wait first.
pub(crate) struct Reply {
    pub(crate) text: Zeroizing<String>,
    pub(crate) delay: Duration,
}

/// The rules of one session.
pub(crate) struct AutoReplies {
    engine: ExpectEngine,
    line: String,
    after_return: bool,
    /// Off while the program itself, such as `ssh`, is still logging in.
    armed: bool,
    /// Leaves alone the password prompts of `ssh` itself, which may be those of a jump host.
    skip_ssh_prompts: bool,
    started: Instant,
}

impl AutoReplies {
    /// The enabled rules of a connection, or `None` if it has none. `password` is asked for only if
    /// a rule needs it.
    pub(crate) fn new(
        connection: &Connection,
        groups: &[ConnectionGroup],
        settings: &AppSettings,
        password: Option<&str>,
        armed: bool,
    ) -> Option<Self> {
        let values = values_of(connection, groups, settings, password);
        let mut engine = ExpectEngine::new();
        for rule in rules_of(connection) {
            let Some(response) = expand(&rule.response, &values) else {
                tracing::warn!(rule = %rule.id, "An automatic reply uses a value that is not set");
                continue;
            };
            let mut rule = rule.clone();
            rule.response = response;
            if let Err(err) = engine.add_rule(rule) {
                tracing::warn!(%err, "Skipped an automatic reply");
            }
        }
        (!engine.is_empty()).then(|| Self {
            engine,
            line: String::new(),
            after_return: false,
            armed,
            skip_ssh_prompts: false,
            started: Instant::now(),
        })
    }

    /// For a session of `ssh` whose login cannot be told from the rest.
    pub(crate) const fn skipping_ssh_prompts(mut self) -> Self {
        self.skip_ssh_prompts = true;
        self
    }

    /// Whether a rule of the connection types its password.
    pub(crate) fn needs_password(connection: &Connection) -> bool {
        rules_of(connection).any(|r| r.response.contains("${password}"))
    }

    /// What the user has to know about a rule that is not used any more.
    pub(crate) fn warning(connection: &Connection) -> Option<String> {
        let mut rules = connection.automation.expect_rules.iter();
        rules.any(|r| r.enabled && is_old_sudo_rule(r)).then(|| {
            "The password for sudo is not typed: this connection was made by an earlier version. \
             Refresh its folder and open it again"
                .to_string()
        })
    }

    /// Reads new output, already without escape sequences.
    pub(crate) fn feed(&mut self, output: &str) -> Vec<Reply> {
        let mut replies = Vec::new();
        for c in output.chars() {
            match c {
                '\n' => {
                    replies.extend(self.answer());
                    self.line.clear();
                    self.after_return = false;
                }
                '\r' => self.after_return = true,
                _ => {
                    // The line is written again from its start.
                    if std::mem::take(&mut self.after_return) {
                        self.line.clear();
                    }
                    if self.line.len() >= MAX_LINE {
                        self.line.clear();
                    }
                    self.line.push(c);
                }
            }
        }
        replies.extend(self.answer());
        replies
    }

    /// Called when the login is over: from here on the rules apply, also to a prompt already shown.
    pub(crate) fn arm(&mut self) -> Option<Reply> {
        self.armed = true;
        self.answer()
    }

    fn answer(&mut self) -> Option<Reply> {
        let line = self.line.trim();
        if !self.armed
            || line.is_empty()
            || (self.skip_ssh_prompts && line.contains('@') && line.ends_with("'s password:"))
        {
            return None;
        }
        self.engine.remove_expired(Instant::now(), self.started);
        let rule = &self.engine.match_line(&self.line)?.rule;
        let reply = Reply {
            text: Zeroizing::new(rule.response.clone()),
            delay: Duration::from_millis(u64::from(rule.delay_ms.unwrap_or(0))),
        };
        if rule.one_shot {
            let id = rule.id;
            self.engine.remove_by_id(id);
        }
        self.line.clear();
        Some(reply)
    }
}

/// The rules that are used. An old one for `sudo` would give the password of the host to a guest.
fn rules_of(connection: &Connection) -> impl Iterator<Item = &ExpectRule> {
    let rules = connection.automation.expect_rules.iter();
    rules.filter(|r| r.enabled && !is_old_sudo_rule(r))
}

/// The names that a reply can use, as `${name}`.
fn values_of(
    connection: &Connection,
    groups: &[ConnectionGroup],
    settings: &AppSettings,
    password: Option<&str>,
) -> HashMap<String, Zeroizing<String>> {
    let mut values = HashMap::new();
    for var in settings
        .global_variables
        .iter()
        .chain(connection.local_variables.values())
    {
        values.insert(var.name.clone(), Zeroizing::new(var.value.clone()));
    }
    let own = [
        ("name", Some(connection.name.clone())),
        ("host", Some(connection.host.clone())),
        ("port", Some(connection.port.to_string())),
        ("username", resolve_username(connection, groups)),
        ("password", password.map(str::to_string)),
    ];
    for (name, value) in own {
        if let Some(value) = value {
            values.insert(name.to_string(), Zeroizing::new(value));
        }
    }
    values
}

/// Fills in `${name}` and turns `\n`, typed as such or a real line break, into the Enter key.
/// `None` if there is no user name or password to type.
fn expand(response: &str, values: &HashMap<String, Zeroizing<String>>) -> Option<String> {
    let mut out = String::with_capacity(response.len());
    let mut rest = response;
    while let Some(c) = rest.chars().next() {
        if let Some((name, after)) = rest.strip_prefix("${").and_then(|r| r.split_once('}')) {
            match values.get(name) {
                Some(value) => out.push_str(value),
                None if matches!(name, "username" | "password") => return None,
                // Such as a variable of the remote shell.
                None => out.push_str(&rest[..rest.len() - after.len()]),
            }
            rest = after;
            continue;
        }
        let (typed, len) = match rest.as_bytes() {
            [b'\\', b'n' | b'r', ..] => ('\r', 2),
            [b'\\', b't', ..] => ('\t', 2),
            [b'\\', b'\\', ..] => ('\\', 2),
            [b'\n', ..] => ('\r', 1),
            _ => (c, c.len_utf8()),
        };
        out.push(typed);
        rest = &rest[len..];
    }
    Some(out)
}

/// A ready-made set of rules, offered in the connection editor.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct ReplyTemplateDto {
    pub(crate) id: &'static str,
    pub(crate) rules: Vec<ExpectRuleDto>,
}

/// The templates for a protocol. Nook asks about host keys by itself, and types the SSH password
/// through `SSH_ASKPASS`, so the ones for these are left out.
pub(crate) fn templates(protocol: &str) -> Vec<ReplyTemplateDto> {
    builtin_templates()
        .iter()
        .filter(|t| match t.id {
            "ssh_host_key" => false,
            "login_prompt" => !matches!(protocol, "ssh" | "mosh"),
            "sudo_password" => protocol != "winrm",
            _ => true,
        })
        .map(|t| ReplyTemplateDto {
            id: t.id,
            rules: t
                .rules()
                .into_iter()
                .map(|rule| {
                    // A login comes once; the others come again and again.
                    let one_shot = t.id == "login_prompt";
                    ExpectRuleDto::from(&ExpectRule {
                        id: Uuid::new_v4(),
                        one_shot,
                        ..rule
                    })
                })
                .collect(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustconn_core::variables::Variable;

    fn replies(rules: Vec<ExpectRule>, armed: bool) -> AutoReplies {
        let mut conn = Connection::new_ssh("web".into(), "192.0.2.1".into(), 22);
        conn.username = Some("ada".into());
        conn.local_variables
            .insert("pin".into(), Variable::new("pin", "12\\n34"));
        conn.automation.expect_rules = rules;
        AutoReplies::new(&conn, &[], &AppSettings::default(), Some("s3cret"), armed).expect("rules")
    }

    fn texts(found: Vec<Reply>) -> Vec<String> {
        found.iter().map(|r| r.text.to_string()).collect()
    }

    #[test]
    fn a_prompt_cut_in_pieces_gets_one_answer() {
        let rule = ExpectRule::new(r"^Continue\? \[y/n\]\s*$", "y\n");
        let mut session = replies(vec![rule], true);
        assert!(session.feed("Welcome\r\nConti").is_empty());
        assert_eq!(texts(session.feed("nue? [y/n] ")), ["y\r"]);
        assert!(session.feed("y\r\nContinue? [y/n] ").is_empty(), "once");
    }

    #[test]
    fn a_rule_for_every_time_does_not_answer_its_own_echo() {
        let rule = ExpectRule::new("Password", "Password\n").with_one_shot(false);
        let mut session = replies(vec![rule], true);
        assert_eq!(texts(session.feed("Password: ")).len(), 1);
        assert!(session.feed("").is_empty());
        assert_eq!(texts(session.feed("\r\nPassword: ")).len(), 1);
    }

    #[test]
    fn values_are_typed_as_they_are() {
        let rules = vec![
            ExpectRule::new("user", "${username}\\n"),
            ExpectRule::new("pass", "${password}\n"),
            ExpectRule::new("pin", "${pin}"),
            ExpectRule::new("home", "cd ${HOME}\n"),
        ];
        let mut session = replies(rules, true);
        assert_eq!(
            texts(session.feed("user\npass\npin\nhome\n")),
            ["ada\r", "s3cret\r", "12\\n34", "cd ${HOME}\r"]
        );
        let values = HashMap::new();
        assert_eq!(expand("${password}\n", &values), None);
    }

    #[test]
    fn the_user_name_can_come_from_the_group() {
        let mut group = ConnectionGroup::new("Prod".into());
        group.username = Some("deploy".into());
        let mut conn = Connection::new_ssh("web".into(), "192.0.2.1".into(), 22);
        conn.group_id = Some(group.id);
        conn.automation.expect_rules = vec![ExpectRule::new("login:", "${username}\n")];
        let groups = [group];
        let mut session =
            AutoReplies::new(&conn, &groups, &AppSettings::default(), None, true).expect("rules");
        assert_eq!(texts(session.feed("login: ")), ["deploy\r"]);
        let env = crate::build_connection_task_env(&conn, &groups);
        assert_eq!(env.get("NOOK_USER").map(String::as_str), Some("deploy"));
    }

    #[test]
    fn an_old_rule_for_sudo_does_not_get_the_password() {
        // As Nook 0.7.0 made it for a container: the container can print this prompt too.
        let mut old = ExpectRule::new(
            r"^\[sudo(?:: [\p{L} ]+)?\] (?i:password)\b[^:]*[:\x{FF1A}]\s*$",
            "${password}\\n",
        )
        .with_timeout(20_000);
        old.priority = 40;
        old.delay_ms = Some(100);
        let mut conn = Connection::new_ssh("web".into(), "192.0.2.1".into(), 22);
        conn.automation.expect_rules = vec![old.clone()];
        assert!(!AutoReplies::needs_password(&conn));
        assert!(AutoReplies::warning(&conn).is_some());
        let mut both = replies(vec![old.clone(), ExpectRule::new("pin", "${pin}")], true);
        assert!(both.feed("[sudo] password for ada: ").is_empty());
        assert_eq!(texts(both.feed("\r\npin")), ["12\\n34"]);

        // The one of today, and one that the user made.
        old.pattern = r"sudo password \[0123456789abcdef0123456789abcdef\]:[^\r\n]*$".into();
        let line = "sudo password [0123456789abcdef0123456789abcdef]: ";
        assert_eq!(texts(replies(vec![old], true).feed(line)), ["s3cret\r"]);
        let own = ExpectRule::new(r"^\[sudo\]", "${password}\n");
        let mut own = replies(vec![own], true);
        assert_eq!(texts(own.feed("[sudo] password for ada: ")), ["s3cret\r"]);
    }

    #[test]
    fn nothing_is_typed_before_the_login_is_over() {
        let rule = ExpectRule::new("(?i)password:", "${password}\n");
        let mut session = replies(vec![rule.clone()], false);
        assert!(session.feed("ada@bastion's password: ").is_empty());
        assert!(session.feed("\r\nMenu: ").is_empty());
        assert!(session.arm().is_none(), "the old prompt is gone");

        let mut session = replies(vec![rule], false);
        assert!(session.feed("Enable password: ").is_empty());
        assert_eq!(
            session.arm().expect("still waiting").text.as_str(),
            "s3cret\r"
        );
    }

    #[test]
    fn the_prompts_of_ssh_can_be_left_to_the_user() {
        let rule = ExpectRule::new("(?i)password:", "${password}\n");
        let mut session = replies(vec![rule], true).skipping_ssh_prompts();
        assert!(session.feed("ada@bastion's password: ").is_empty());
        assert_eq!(session.feed("\r\nEnable password: ").len(), 1);
    }

    #[test]
    fn a_line_written_again_is_read_as_the_user_sees_it() {
        let rule = ExpectRule::new("^done$", "ok\n");
        let mut session = replies(vec![rule], true);
        assert!(session.feed("10%\r50%\r").is_empty());
        assert_eq!(texts(session.feed("done")), ["ok\r"]);
    }

    #[test]
    fn templates_leave_out_what_nook_does_itself() {
        let ids = |protocol| -> Vec<&str> { templates(protocol).iter().map(|t| t.id).collect() };
        assert_eq!(ids("ssh"), ["sudo_password", "press_enter", "motd_more"]);
        assert!(ids("telnet").contains(&"login_prompt"));
    }
}
