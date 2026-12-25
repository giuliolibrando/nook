//! Discovery of the Docker containers of a host over SSH.
//!
//! `docker ps` runs on the host with the login of the folder, and every container becomes an SSH
//! connection to the host whose startup command is `docker exec`. The containers of a Compose
//! project go to a sub-folder with its name.
//!
//! A user who may not use Docker reaches it through `sudo`, as in [`crate::proxmox`].

use std::time::{Duration, Instant};

use crate::dynamic_folder::DynamicFolderError;
use crate::models::{
    AutomationConfig, DockerSource, DynamicConnectionEntry, DynamicFolderResult, ProtocolConfig,
    SshConfig, SshKeySource,
};
use crate::proxmox::{NODE_ICON, SshLogin, Sudo, sudo_password_rule};

/// Where `docker` is on systems that leave it out of the `PATH` of a command over SSH.
const SET_PATH: &str =
    "PATH=\"$PATH:/usr/local/bin:/usr/bin:/snap/bin:/opt/homebrew/bin\"; export PATH";

/// Starts each line of the discovery that is no container.
const MISSING_MARKER: &str = "@@missing";
const ERROR_MARKER: &str = "@@error ";
const SUDO_MARKER: &str = "@@sudo ";

/// Icon of a container that is running or not.
const CONTAINER_ICON: &str = "package-x-generic-symbolic";

/// The command that lists the containers, for any login shell.
///
/// Tries without `sudo` first, then with it, which reads the password from the input.
#[must_use]
pub fn discovery_command() -> String {
    let list = format!(
        "{SET_PATH}; docker ps -a --format '{{{{.Names}}}}|{{{{.Image}}}}|{{{{.Status}}}}|{{{{.Label \"com.docker.compose.project\"}}}}'"
    );
    let list = shell_words::quote(&list);
    let script = format!(
        "{SET_PATH}\n\
         s={list}\n\
         command -v docker >/dev/null 2>&1 || {{ echo '{MISSING_MARKER}'; exit 0; }}\n\
         if e=$(docker ps -q 2>&1 >/dev/null); then exec sh -c \"$s\"; fi\n\
         case $e in *'permission denied'*) ;; *) printf '{ERROR_MARKER}%s\\n' \"$(printf '%s' \"$e\" | tr '\\n' ' ')\"; exit 0;; esac\n\
         if sudo -n true 2>/dev/null; then echo '{SUDO_MARKER}nopasswd'; exec sudo -n sh -c \"$s\"; fi\n\
         echo '{SUDO_MARKER}password'; exec sudo -S -p '' sh -c \"$s\"\n"
    );
    format!("exec sh -c {}", shell_words::quote(&script))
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
    let mut found = Discovery::default();
    for line in output.lines().map(str::trim) {
        if line == MISSING_MARKER {
            return Err(format!("There is no docker command on {host}"));
        }
        if let Some(error) = line.strip_prefix(ERROR_MARKER) {
            return Err(format!(
                "Docker does not answer on {host}: {}",
                error.trim()
            ));
        }
        if let Some(how) = line.strip_prefix(SUDO_MARKER) {
            found.sudo = Some(if how == "nopasswd" {
                Sudo::NoPassword
            } else {
                Sudo::Password
            });
            continue;
        }
        let mut fields = line.splitn(4, '|');
        let (Some(names), Some(image), Some(status)) =
            (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        // One with links of the old kind has more names, such as `web/db`.
        let Some(name) = names.split(',').find(|name| is_container_name(name)) else {
            continue;
        };
        found.containers.push(Container {
            name: name.to_string(),
            image: image.to_string(),
            status: status.to_string(),
            project: fields
                .next()
                .filter(|project| is_container_name(project))
                .map(str::to_string),
        });
    }
    found.containers.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(found)
}

/// The command that opens a shell in a container.
///
/// It looks at the container again, because the list may be old: one that is not running can be
/// started, and one without a shell shows its log.
#[must_use]
pub fn shell_command(name: &str, sudo: Option<Sudo>) -> String {
    let script = format!(
        "{SET_PATH}; c={name}\n\
         r=$(docker inspect -f '{{{{.State.Running}}}}' \"$c\") || exit 1\n\
         if [ \"$r\" != true ]; then printf '%s is not running. Start it? [y/N] ' \"$c\"; read -r a; \
         case $a in [yY]*) docker start \"$c\" >/dev/null || exit 1;; *) exit 0;; esac; fi\n\
         if docker exec \"$c\" sh -c : >/dev/null 2>&1; then \
         exec docker exec -it \"$c\" sh -c 'if command -v bash >/dev/null 2>&1; then exec bash; fi; exec sh'; fi\n\
         echo \"$c has no shell. Its log follows, until Ctrl+C.\"\n\
         exec docker logs -f --tail 200 \"$c\""
    );
    let sudo = if sudo.is_some() { "sudo " } else { "" };
    format!("exec {sudo}sh -c {}", shell_words::quote(&script))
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
            let command = shell_command(name, discovery.sudo);
            let mut found = entry(name, format!("docker:{name}"), Some(command));
            found.tags.push("container".to_string());
            found.icon = Some(CONTAINER_ICON.to_string());
            found.group.clone_from(&container.project);
            found.description = Some(format!(
                "Container {name}: {} ({})",
                container.image, container.status
            ));
            found.automation = sudo_password_rule(discovery.sudo).map(|rule| AutomationConfig {
                expect_rules: vec![rule],
                ..AutomationConfig::default()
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
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LISTED: &str = "web|nginx:1|Up 3 hours|shop\n\
                          old|alpine|Exited (0) 2 days ago|\n\
                          a/b,db|postgres:17|Up 2 minutes (healthy)|shop\n\
                          $(id)|evil|Up 1 second|\n";

    #[test]
    fn the_containers_are_listed_by_name_and_odd_names_left_out() {
        let found = parse_discovery_output("h", LISTED).expect("list");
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
        assert!(all[1].inherit_credentials && all[1].automation.is_some());
        let Some(ProtocolConfig::Ssh(ssh)) = &all[1].protocol_config else {
            panic!("ssh");
        };
        let command = ssh.startup_command.as_deref().expect("command");
        assert!(command.starts_with("exec sudo sh -c "), "{command}");

        source.include_stopped = false;
        assert_eq!(discovery_to_entries(&found, &source).len(), 3);
    }

    #[cfg(unix)]
    #[test]
    fn the_commands_run_in_a_shell() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("dir");
        let docker = dir.path().join("docker");
        // Knows one running container and one without a shell.
        let fake = "#!/bin/sh\ncase \"$1 $2\" in\n\
            'ps -q') exit 0;;\n'ps -a') echo 'web|nginx|Up 1 hour|shop';;\n\
            inspect*) echo true;;\n'exec bare') exit 126;;\n'exec web') exit 0;;\n\
            *) echo \"ran $*\";;\nesac\n";
        std::fs::write(&docker, fake).expect("fake");
        std::fs::set_permissions(&docker, std::fs::Permissions::from_mode(0o755)).expect("mode");
        let run = |command: &str| {
            let out = std::process::Command::new("/bin/sh")
                .args(["-c", command])
                .env("PATH", format!("{}:/usr/bin:/bin", dir.path().display()))
                .output()
                .expect("sh");
            String::from_utf8_lossy(&out.stdout).into_owned()
        };
        let found = parse_discovery_output("h", &run(&discovery_command())).expect("list");
        assert_eq!(found.containers[0].name, "web");
        assert!(run(&shell_command("web", None)).starts_with("ran exec -it web sh -c"));
        assert!(run(&shell_command("bare", None)).contains("ran logs -f --tail 200 bare"));
    }
}
