//! Discovery of the Docker containers of a host over SSH.
//!
//! `docker ps` runs on the host with the login of the folder, and every container becomes an SSH
//! connection to the host whose startup command is `docker exec`. The containers of a Compose
//! project go to a sub-folder with its name.
//!
//! A user who may not use Docker reaches it through `sudo`, as in [`crate::proxmox`].

use std::fmt::Write as _;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use regex::Regex;

use crate::dynamic_folder::DynamicFolderError;
use crate::models::{
    AutomationConfig, DockerSource, DynamicConnectionEntry, DynamicFolderResult, ProtocolConfig,
    SshConfig, SshKeySource,
};
use crate::proxmox::{NODE_ICON, SshLogin, Sudo, SudoPrompt, sudo_password_rule};

/// Where `docker` is on systems that leave it out of the `PATH` of a command over SSH.
const SET_PATH: &str =
    "PATH=\"$PATH:/usr/local/bin:/usr/bin:/snap/bin:/opt/homebrew/bin\"; export PATH";

/// The one line before the list says how Docker answered. What comes after it is the text of the
/// containers, and is never read as one of these.
const LIST_MARKER: &str = "@@list";
const MISSING_MARKER: &str = "@@missing";
const ERROR_MARKER: &str = "@@error ";
const SUDO_MARKER: &str = "@@sudo ";
const DONE_MARKER: &str = "@@done";

/// Icon of a container that is running or not.
const CONTAINER_ICON: &str = "package-x-generic-symbolic";

/// The `sh` command that runs `script`, for any login shell.
///
/// csh allows no newline between quotes, and fish reads a backslash in them. So the script goes
/// with those characters, and the ones that `sh` would read too early, as octal codes.
pub(crate) fn portable_command(sudo: &str, script: &str) -> String {
    let mut coded = String::with_capacity(script.len() * 2);
    for c in script.chars() {
        if matches!(c, '\n' | '\'' | '"' | '\\' | '$' | '`' | '%' | '!') {
            let _ = write!(coded, "\\{:03o}", u32::from(c));
        } else {
            coded.push(c);
        }
    }
    format!("exec {sudo}sh -c 'eval \"$(printf \"{coded}\")\"'")
}

/// The command that lists the containers, for any login shell.
///
/// Tries without `sudo` first, then with it, which reads the password from the input. Each
/// container is a JSON array on a line of its own, as its labels may hold any text.
#[must_use]
pub fn discovery_command() -> String {
    let list = format!(
        "{SET_PATH}; docker ps -a --format '[{{{{json .Names}}}},{{{{json .Image}}}},{{{{json .Status}}}},{{{{json (.Label \"com.docker.compose.project\")}}}}]'"
    );
    let list = shell_words::quote(&list);
    let script = format!(
        "{SET_PATH}\n\
         s={list}\n\
         command -v docker >/dev/null 2>&1 || {{ echo '{MISSING_MARKER}'; exit 0; }}\n\
         if e=$(docker ps -q 2>&1 >/dev/null); then echo '{LIST_MARKER}'; exec sh -c \"$s\"; fi\n\
         case $e in *'permission denied'*) ;; *) printf '{ERROR_MARKER}%s\\n' \"$(printf '%s' \"$e\" | tr '\\n' ' ')\"; exit 0;; esac\n\
         if sudo -n true 2>/dev/null; then echo '{SUDO_MARKER}nopasswd'; exec sudo -n sh -c \"$s\"; fi\n\
         echo '{SUDO_MARKER}password'; exec sudo -S -p '' sh -c \"$s\""
    );
    portable_command("", &script)
}

/// A container of the host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Container {
    /// Its name, which stays when it is created again
    pub name: String,
    /// The image it runs
    pub image: String,
    /// What Docker says of it, such as `Up 3 hours`
    pub status: String,
    /// The Compose project it belongs to
    pub project: Option<String>,
}

impl Container {
    /// Whether it was running, or paused, when it was listed.
    #[must_use]
    pub fn is_running(&self) -> bool {
        self.status.starts_with("Up")
    }
}

/// What the host answered.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Discovery {
    /// The containers, by name
    pub containers: Vec<Container>,
    /// Whether Docker needs `sudo` there, and how
    pub sudo: Option<Sudo>,
    /// The prompt that `sudo` is given
    pub sudo_prompt: SudoPrompt,
}

/// Whether Docker accepts `name` for a container. Such a name is also safe in a command.
fn is_container_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

/// Reads the output of [`discovery_command`].
///
/// # Errors
///
/// Says why Docker did not answer on `host`.
pub fn parse_discovery_output(host: &str, output: &str) -> Result<Discovery, String> {
    // Whatever the login shell prints comes before.
    let mut lines = output.lines().map(str::trim);
    let answer = lines.find(|line| line.starts_with("@@")).unwrap_or("");
    let sudo = match answer {
        LIST_MARKER => None,
        MISSING_MARKER => return Err(format!("There is no docker command on {host}")),
        _ => match answer.strip_prefix(SUDO_MARKER) {
            Some("nopasswd") => Some(Sudo::NoPassword),
            Some(_) => Some(Sudo::Password),
            None => {
                let error = answer.strip_prefix(ERROR_MARKER).unwrap_or(answer).trim();
                return Err(format!("Docker does not answer on {host}: {error}"));
            }
        },
    };
    let mut found = Discovery {
        sudo,
        ..Discovery::default()
    };
    for line in lines {
        let Ok([names, image, status, project]) = serde_json::from_str::<[String; 4]>(line) else {
            continue;
        };
        // One with links of the old kind has more names, such as `web/db`.
        let Some(name) = names.split(',').find(|name| is_container_name(name)) else {
            continue;
        };
        found.containers.push(Container {
            name: name.to_string(),
            image,
            status,
            project: Some(project).filter(|project| is_container_name(project)),
        });
    }
    found.containers.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(found)
}

/// The script that looks for a container again, because the list may be old: one that is gone is
/// not taken for another whose ID begins like its name. What follows it finds the ID in `$1`,
/// whether the container is running in `$3`, and whether it is paused in `$4`.
fn find_script(name: &str) -> String {
    format!(
        "{SET_PATH}; c={name}\n\
         i=$(docker container inspect -f '{{{{.Id}}}} {{{{.Name}}}} {{{{.State.Running}}}} {{{{.State.Paused}}}}' \"$c\") || exit 1\n\
         set -- $i\n\
         if [ \"${{2#/}}\" != \"$c\" ]; then echo \"There is no container $c any more. Refresh the folder.\"; exit 1; fi\n"
    )
}

/// The command that opens a shell in a container, through `sudo` with the prompt given.
///
/// One that is stopped or paused can be started, and one without a shell shows its log.
#[must_use]
pub fn shell_command(name: &str, sudo: Option<&SudoPrompt>) -> String {
    let script = format!(
        "{}\
         i=$1; s=; if [ \"$4\" = true ]; then s=paused; d=unpause; elif [ \"$3\" != true ]; then s='not running'; d=start; fi\n\
         if [ -n \"$s\" ]; then printf '%s is %s. Start it? [y/N] ' \"$c\" \"$s\"; read -r a; \
         case $a in [yY]*) docker $d \"$i\" >/dev/null || exit 1;; *) exit 0;; esac; fi\n\
         if docker exec \"$i\" sh -c : >/dev/null 2>&1; then \
         exec docker exec -it \"$i\" sh -c 'if command -v bash >/dev/null 2>&1; then exec bash; fi; exec sh'; fi\n\
         echo \"$c has no shell. Its log follows, until Ctrl+C.\"\n\
         exec docker logs -f --tail 200 \"$i\"",
        find_script(name)
    );
    let sudo = sudo.map(SudoPrompt::command).unwrap_or_default();
    portable_command(&sudo, &script)
}

/// What can be done to a container from its menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContainerAction {
    /// Start it, or let it go on when it is paused
    Start,
    /// Stop it
    Stop,
    /// Stop it, if it is running, and start it
    Restart,
}

/// A container that a connection opens, as its startup command says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenedContainer {
    /// Its name
    pub name: String,
    /// The prompt of the `sudo` that Docker needs there
    pub sudo: Option<SudoPrompt>,
}

/// The container that a command of [`shell_command`] opens.
#[must_use]
pub fn container_of(startup_command: &str) -> Option<OpenedContainer> {
    static SHELL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^exec (?:sudo -p '[^']*' )?sh -c 'eval .*; c=([A-Za-z0-9][A-Za-z0-9_.-]*)\\012i=\\044\(docker container inspect .*docker exec -it ")
            .expect("valid pattern")
    });
    let name = SHELL.captures(startup_command)?[1].to_string();
    let sudo = SudoPrompt::of(startup_command);
    if sudo.is_none() && startup_command.starts_with("exec sudo ") {
        return None;
    }
    Some(OpenedContainer { name, sudo })
}

impl OpenedContainer {
    /// The command that shows the end of its log, and what is added to it.
    #[must_use]
    pub fn logs_command(&self) -> String {
        let script = format!(
            "{}exec docker logs -f --tail 500 \"$1\"",
            find_script(&self.name)
        );
        let sudo = self.sudo.as_ref().map(SudoPrompt::command);
        portable_command(&sudo.unwrap_or_default(), &script)
    }

    /// The command that does `action` to it, for [`read_action`]. `sudo` is what goes before it.
    ///
    /// Docker does not start one that is paused, but lets it go on.
    #[must_use]
    pub fn action_command(&self, action: ContainerAction, sudo: &str) -> String {
        let verb = match action {
            ContainerAction::Start => {
                "$(if [ \"$4\" = true ]; then echo unpause; else echo start; fi)"
            }
            ContainerAction::Stop => "stop",
            ContainerAction::Restart => "restart",
        };
        let script = format!(
            "exec </dev/null\n{}\
             if e=$(docker {verb} \"$1\" 2>&1 >/dev/null); then echo '{DONE_MARKER}'; \
             else printf '{ERROR_MARKER}%s\\n' \"$(printf '%s' \"$e\" | tr '\\n' ' ')\"; fi",
            find_script(&self.name)
        );
        portable_command(sudo, &script)
    }

    /// The command that runs `script` in it with `sh`. `sudo` is what goes before it.
    pub(crate) fn exec_command(&self, sudo: &str, script: &str) -> String {
        let script = format!(
            "exec </dev/null; echo '{}'\n{}exec docker exec \"$1\" sh -c {}",
            crate::monitoring::STARTED,
            find_script(&self.name),
            shell_words::quote(script)
        );
        portable_command(sudo, &script)
    }
}

/// Reads the output of [`OpenedContainer::action_command`].
///
/// # Errors
///
/// Says why Docker did not do it.
pub fn read_action(output: &str) -> Result<(), String> {
    let line = output.lines().map(str::trim).rfind(|l| l.starts_with("@@"));
    match line {
        Some(DONE_MARKER) => Ok(()),
        Some(error) => Err(error
            .strip_prefix(ERROR_MARKER)
            .unwrap_or(error)
            .trim()
            .to_string()),
        None => Err(output.trim().to_string()),
    }
}

/// Turns the containers into connections, after one to the host itself.
#[must_use]
pub fn discovery_to_entries(
    discovery: &Discovery,
    source: &DockerSource,
) -> Vec<DynamicConnectionEntry> {
    let entry =
        |name: &str, stable_id: String, startup_command: Option<String>| DynamicConnectionEntry {
            name: name.to_string(),
            host: source.host.clone(),
            port: Some(source.port),
            protocol: "ssh".to_string(),
            username: source.username.clone(),
            group: None,
            tags: vec!["docker".to_string()],
            description: None,
            protocol_config: Some(ProtocolConfig::Ssh(SshConfig {
                key_source: SshKeySource::Inherit,
                startup_command,
                ..SshConfig::default()
            })),
            inherit_credentials: true,
            icon: None,
            group_icon: None,
            offer_as_jump_host: Some(false),
            stable_id: Some(stable_id),
            jump_host: None,
            automation: None,
            standalone: false,
        };
    let host = DynamicConnectionEntry {
        icon: Some(NODE_ICON.to_string()),
        description: Some(format!("Docker host {}", source.host)),
        ..entry(&source.host, "docker-host".to_string(), None)
    };
    let containers = discovery
        .containers
        .iter()
        .filter(|container| source.include_stopped || container.is_running())
        .map(|container| {
            let name = &container.name;
            let command = shell_command(name, discovery.sudo.map(|_| &discovery.sudo_prompt));
            let mut found = entry(name, format!("docker:{name}"), Some(command));
            found.tags.push("container".to_string());
            found.icon = Some(CONTAINER_ICON.to_string());
            found.group.clone_from(&container.project);
            found.description = Some(format!(
                "Container {name}: {} ({})",
                container.image, container.status
            ));
            found.automation =
                sudo_password_rule(discovery.sudo, &discovery.sudo_prompt).map(|rule| {
                    AutomationConfig {
                        expect_rules: vec![rule],
                        ..AutomationConfig::default()
                    }
                });
            found
        });
    std::iter::once(host).chain(containers).collect()
}

/// Lists the containers of the host of `source`.
///
/// # Errors
///
/// Returns why the host could not be reached, or why Docker did not answer there.
pub async fn discover(
    source: &DockerSource,
    login: &SshLogin,
    timeout: Duration,
) -> Result<DynamicFolderResult, DynamicFolderError> {
    let start = Instant::now();
    source
        .validate()
        .map_err(|e| DynamicFolderError::Proxmox(e.to_string()))?;
    let target = crate::monitoring::ExecTarget {
        host: source.host.clone(),
        port: source.port,
        username: source.username.clone(),
        identity_file: login.identity_file.clone(),
        jump_host: login.jump_host.clone(),
        agent_socket: login.agent_socket.clone(),
    };
    let output = crate::monitoring::ssh_exec_once(
        &target,
        login.password.as_ref(),
        &discovery_command(),
        timeout,
        // For `sudo -S`, when Docker needs it.
        login.password.as_ref(),
    )
    .await
    .map_err(|e| {
        DynamicFolderError::Proxmox(crate::proxmox::explain_ssh_failure(&source.host, &e))
    })?;
    let discovery =
        parse_discovery_output(&source.host, &output).map_err(DynamicFolderError::Proxmox)?;
    Ok(DynamicFolderResult {
        entries: discovery_to_entries(&discovery, source),
        warnings: Vec::new(),
        duration: start.elapsed(),
        keep_unlisted_standalone: false,
        folders: Vec::new(),
        devices: std::collections::BTreeMap::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LISTED: &str = "[\"web\",\"nginx:1\",\"Up 3 hours\",\"shop\"]\n\
                          [\"old\",\"alpine\",\"Exited (0) 2 days ago\",\"\"]\n\
                          [\"a/b,db\",\"postgres:17\",\"Up 2 minutes (healthy)\",\"shop\"]\n\
                          [\"$(id)\",\"evil\",\"Up 1 second\",\"\"]\n";

    #[test]
    fn the_containers_are_listed_by_name_and_odd_names_left_out() {
        let output = format!("Welcome to h\n@@list\n{LISTED}");
        let found = parse_discovery_output("h", &output).expect("list");
        let names: Vec<_> = found.containers.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["db", "old", "web"]);
        assert_eq!(found.containers[0].project.as_deref(), Some("shop"));
        assert!(!found.containers[1].is_running());
        assert_eq!(found.sudo, None);
    }

    #[test]
    fn what_docker_says_is_the_error() {
        let missing = parse_discovery_output("h", "@@missing\n").expect_err("missing");
        assert!(missing.contains("no docker command on h"));
        let down = parse_discovery_output("h", "@@error Cannot connect\n").expect_err("down");
        assert!(down.ends_with("Cannot connect"));
        assert!(parse_discovery_output("h", "").is_err());
    }

    #[test]
    fn the_text_of_a_container_does_not_change_how_docker_is_reached() {
        for line in ["@@sudo password", "@@error x", "@@missing"] {
            let output = format!("@@list\n{line}\n{LISTED}{line}\n");
            let found = parse_discovery_output("h", &output).expect("list");
            assert_eq!((found.sudo, found.containers.len()), (None, 3));
        }
    }

    #[test]
    fn a_container_is_a_shell_on_the_host_in_the_folder_of_its_project() {
        let output = format!("@@sudo password\n{LISTED}");
        let found = parse_discovery_output("h", &output).expect("list");
        let mut source = DockerSource::new("h", 22, None);
        let all = discovery_to_entries(&found, &source);
        assert_eq!(all.len(), 4);
        assert_eq!(all[0].name, "h");
        assert_eq!(all[1].group.as_deref(), Some("shop"));
        assert!(all[1].inherit_credentials);
        let Some(ProtocolConfig::Ssh(ssh)) = &all[1].protocol_config else {
            panic!("ssh");
        };
        let command = ssh.startup_command.as_deref().expect("command");
        assert!(command.starts_with("exec sudo -p "), "{command}");
        // The rule answers the prompt of this command, and no other.
        let rule = &all[1].automation.as_ref().expect("rule").expect_rules[0];
        assert!(crate::proxmox::is_sudo_rule(rule));
        let own = crate::automation::ExpectRule::new(r"\[sudo\] password", &rule.response);
        assert!(!crate::proxmox::is_sudo_rule(&own));
        let pattern = regex::Regex::new(&rule.pattern).expect("pattern");
        let prompt = shell_words::split(command).expect("words")[3].clone();
        assert!(pattern.is_match(&prompt));
        assert!(!pattern.is_match("[sudo] password for ada: "));
        let other = parse_discovery_output("h", &output).expect("list");
        assert_ne!(other.sudo_prompt, found.sudo_prompt);

        source.include_stopped = false;
        assert_eq!(discovery_to_entries(&found, &source).len(), 3);
    }

    #[test]
    fn a_container_is_known_by_the_command_that_opens_it() {
        let plain = container_of(&shell_command("web-1.x", None)).expect("container");
        assert_eq!((plain.name.as_str(), &plain.sudo), ("web-1.x", &None));
        let prompt = SudoPrompt::default();
        let found = container_of(&shell_command("web", Some(&prompt))).expect("container");
        assert_eq!(found.sudo.as_ref(), Some(&prompt));
        // The automatic reply of the connection answers the `sudo` of the log too.
        assert!(
            found
                .logs_command()
                .starts_with(&format!("exec {}", prompt.command()))
        );
        for other in [
            "",
            "exec pct enter 101",
            "docker exec -it web sh",
            &discovery_command(),
        ] {
            assert_eq!(container_of(other), None, "{other}");
        }
    }

    #[test]
    fn the_answer_to_an_action_is_read() {
        assert_eq!(read_action("Welcome\n@@done\n"), Ok(()));
        assert_eq!(
            read_action("@@error No space left \n"),
            Err("No space left".to_string())
        );
        assert!(read_action("").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn the_commands_run_in_every_shell() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("dir");
        let docker = dir.path().join("docker");
        // Knows `web`, `bare`, which has no shell, and `db`, which is another by its ID.
        let fake = "#!/bin/sh\ncase \"$1 $2\" in\n\
            'ps -q') exit 0;;\n'ps -a') printf '%s\\n' '[\"web\",\"nginx\",\"Up 1 hour\",\"a\\n@@sudo password\"]';;\n\
            'container inspect') case $5 in db) echo 'db01 /other true false';; \
            paused) echo 'id-paused /paused true true';; *) echo \"id-$5 /$5 true false\";; esac;;\n\
            'restart id-bare') echo 'no luck' >&2; exit 1;;\n'restart id-web') echo web;;\n\
            'start '*|'stop '*|'unpause '*) echo \"got $*\" >&2; exit 1;;\n\
            'exec id-bare') exit 126;;\n'exec id-web') exit 0;;\n\
            *) echo \"ran $*\";;\nesac\n";
        std::fs::write(&docker, fake).expect("fake");
        std::fs::set_permissions(&docker, std::fs::Permissions::from_mode(0o755)).expect("mode");
        let shells = [
            "/bin/sh",
            "/bin/bash",
            "/bin/zsh",
            "/bin/dash",
            "/bin/csh",
            "/bin/tcsh",
        ];
        for shell in shells
            .into_iter()
            .filter(|s| std::path::Path::new(s).exists())
        {
            let run = |command: &str| {
                let out = std::process::Command::new(shell)
                    .args(["-c", command])
                    .env("PATH", format!("{}:/usr/bin:/bin", dir.path().display()))
                    .env("HOME", dir.path())
                    .stdin(std::process::Stdio::null())
                    .output()
                    .expect("shell");
                String::from_utf8_lossy(&out.stdout).into_owned()
            };
            let found = parse_discovery_output("h", &run(&discovery_command())).expect(shell);
            assert_eq!(found.containers[0].name, "web", "{shell}");
            assert_eq!((found.sudo, &found.containers[0].project), (None, &None));
            let web = run(&shell_command("web", None));
            assert!(
                web.starts_with("ran exec -it id-web sh -c"),
                "{shell}: {web}"
            );
            let bare = run(&shell_command("bare", None));
            assert!(bare.contains("ran logs -f --tail 200 id-bare"), "{shell}");
            let gone = run(&shell_command("db", None));
            assert!(gone.contains("no container db any more") && !gone.contains("ran"));
            let named = |name: &str| OpenedContainer {
                name: name.to_string(),
                sudo: None,
            };
            let logs = run(&named("web").logs_command());
            assert_eq!(logs, "ran logs -f --tail 500 id-web\n", "{shell}");
            assert_eq!(
                read_action(&run(
                    &named("web").action_command(ContainerAction::Restart, "")
                )),
                Ok(())
            );
            assert_eq!(
                read_action(&run(
                    &named("bare").action_command(ContainerAction::Restart, "")
                )),
                Err("no luck".to_string()),
                "{shell}"
            );
            for (name, action, runs) in [
                ("web", ContainerAction::Start, "start id-web"),
                ("web", ContainerAction::Stop, "stop id-web"),
                ("paused", ContainerAction::Start, "unpause id-paused"),
            ] {
                // The stand-in fails with the arguments that it got.
                let said = read_action(&run(&named(name).action_command(action, "")));
                assert_eq!(said, Err(format!("got {runs}")), "{shell}");
            }
            assert!(run(&shell_command("paused", None)).contains("paused is paused. Start it?"));
        }
    }
}
