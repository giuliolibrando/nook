//! Metrics of a container whose connection goes to its host.
//!
//! A connection to a Proxmox VE or Docker container logs in on the host, and its startup command
//! enters the container. The commands of the monitor have to enter it too, or they tell about the
//! host.
//!
//! Inside a container `/proc` is partly the host's: always in Docker, and with cgroup v2 also the
//! processor time that LXC shows. So the use of the processor, and of the memory in Docker, come
//! from the cgroup of the container, and are put in the output where [`super::MetricsParser`]
//! looks for them. What only the host has, such as the load average, is left out.

use std::fmt::Write as _;
use std::sync::LazyLock;

use regex::Regex;

use super::parser::{METRICS_COMMAND, SYSTEM_INFO_COMMAND};
use crate::docker::{OpenedContainer, container_of, portable_command};

/// Printed by the script inside the container, each before the content of what it names.
///
/// A cgroup that is not the root has a `cgroup.type`. The root is what a container that shares the
/// cgroup namespace of its host sees, and there it has to look for its own.
const FACTS: &str = concat!(
    "d=/sys/fs/cgroup;",
    "if [ ! -e $d/cgroup.type ]; then p=$(grep '^0::/' /proc/self/cgroup 2>/dev/null); ",
    "if [ -n \"${p#0::/}\" ]; then d=$d${p#0::}; else d=/nowhere; fi; fi;",
    "for f in $d/cpu.stat $d/cpu.max $d/memory.current $d/memory.max $d/memory.stat ",
    "/sys/fs/cgroup/cpuacct/cpuacct.usage /sys/fs/cgroup/cpu/cpu.cfs_quota_us ",
    "/sys/fs/cgroup/cpu/cpu.cfs_period_us /sys/fs/cgroup/memory/memory.usage_in_bytes ",
    "/sys/fs/cgroup/memory/memory.limit_in_bytes /sys/fs/cgroup/memory/memory.stat ",
    "/proc/uptime /proc/1/stat; ",
    "do if [ -r $f ]; then echo \"@@$f\"; cat $f 2>/dev/null; echo; fi; done;",
    "echo '@@nproc'; nproc 2>/dev/null || grep -c '^processor' /proc/cpuinfo;",
);

/// Printed on the host once `sudo`, if there is one, has let the command run.
pub(crate) const STARTED: &str = "@@started";

/// Clock ticks in a second, in what `/proc` shows. The same on every system in use.
const TICKS_PER_SEC: f64 = 100.0;

/// What a connection opens on its host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuestKind {
    /// A container of Proxmox VE
    Lxc {
        /// Its number
        vmid: u32,
        /// The node of the cluster it is on, when not the host: its name and its address
        node: Option<(String, Option<String>)>,
    },
    /// A container of Docker
    Docker(OpenedContainer),
    /// The serial console of a virtual machine, where no command can run
    SerialConsole,
}

/// The guest that a connection opens, for the commands of the monitor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Guest {
    /// What it is
    pub kind: GuestKind,
    /// Whether the host lets the user in only through `sudo`
    pub sudo: bool,
}

/// What goes before a command that needs root, without a terminal to ask on.
#[must_use]
pub const fn background_sudo(needed: bool, has_password: bool) -> &'static str {
    match (needed, has_password) {
        (false, _) => "",
        (true, true) => "sudo -S -p '' ",
        (true, false) => "sudo -n ",
    }
}

impl Guest {
    /// The guest that a startup command opens, `None` when it opens none.
    #[must_use]
    pub fn of(startup_command: &str) -> Option<Self> {
        static CONSOLE: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(
                r"(?x)^(?:
                    (?:exec\ )?
                  | exec\ ssh\ -t\ (?P<name>[A-Za-z0-9][A-Za-z0-9.-]*)\ 
                  | k=/etc/pve/nodes/(?P<node>[A-Za-z0-9][A-Za-z0-9.-]*)/ssh_known_hosts;\ .*
                    ;\ exec\ ssh\ -t\ -o\ HostKeyAlias=[A-Za-z0-9.-]+\ (?P<address>[0-9A-Fa-f.:]+)\ 
                )(?P<console>pct\ enter|qm\ terminal)\ (?P<vmid>[0-9]+)$",
            )
            .expect("valid pattern")
        });
        let command = startup_command.trim();
        let sudo = command.starts_with("exec sudo ");
        if let Some(container) = container_of(command) {
            return Some(Self {
                kind: GuestKind::Docker(container),
                sudo,
            });
        }
        let inner = if sudo {
            match shell_words::split(command).ok()?.as_slice() {
                [.., sh, option, script] if sh == "sh" && option == "-c" => script.clone(),
                _ => return None,
            }
        } else {
            command.to_string()
        };
        let found = CONSOLE.captures(&inner)?;
        let text = |name: &str| found.name(name).map(|m| m.as_str().to_string());
        let kind = if &found["console"] == "qm terminal" {
            GuestKind::SerialConsole
        } else {
            GuestKind::Lxc {
                vmid: found["vmid"].parse().ok()?,
                node: text("node")
                    .or_else(|| text("name"))
                    .map(|node| (node, text("address"))),
            }
        };
        Some(Self { kind, sudo })
    }

    /// `command` of the monitor, to run on the host for the guest. `None` when it is not one that
    /// a guest answers.
    #[must_use]
    pub fn command(&self, command: &str, has_password: bool) -> Option<String> {
        if command != METRICS_COMMAND && command != SYSTEM_INFO_COMMAND {
            return None;
        }
        let script = format!("{FACTS}{command}");
        let sudo = background_sudo(self.sudo, has_password);
        match &self.kind {
            GuestKind::Docker(container) => Some(container.exec_command(sudo, &script)),
            GuestKind::Lxc { vmid, node } => {
                let exec = format!("pct exec {vmid} -- sh -c {}", shell_words::quote(&script));
                let script = format!("echo '{STARTED}'\n{}", on_node(node.as_ref(), &exec));
                Some(portable_command(sudo, &script))
            }
            GuestKind::SerialConsole => None,
        }
    }

    /// Whether `sudo` did not let the command of [`Self::command`] run, from the error it gave.
    #[must_use]
    pub fn is_refused_by_sudo(&self, error: &str) -> bool {
        self.sudo && error.contains("exit status: 1)") && !error.contains(STARTED)
    }

    /// The output of [`Self::command`] as the host itself would have given it, with the numbers of
    /// the guest.
    ///
    /// # Errors
    ///
    /// Says that the guest does not tell how much it uses.
    pub fn read(&self, command: &str, output: &str) -> Result<String, String> {
        let start = output.find("---RUSTCONN_").unwrap_or(output.len());
        let (facts, answer) = output.split_at(start);
        let facts = Facts(facts);
        let is_docker = matches!(self.kind, GuestKind::Docker(_));
        let mut answer = answer.to_string();
        if command == SYSTEM_INFO_COMMAND {
            if let Some(uptime) = facts.container_uptime().filter(|_| is_docker) {
                replace(
                    &mut answer,
                    "---RUSTCONN_UPTIME---",
                    "---RUSTCONN_HWINFO---",
                    &uptime.to_string(),
                );
            }
            if let Some(processors) = facts.processors() {
                // The first line of a kind is the one that counts.
                let line = format!("CPUTHREADS={processors}\nCPUCORES={processors}\n");
                answer = answer.replacen("CPUTHREADS=", &format!("{line}CPUTHREADS="), 1);
            }
            return Ok(answer);
        }
        let unknown = || "The container does not tell how much it uses".to_string();
        match facts.cpu_line() {
            Some(line) => replace(
                &mut answer,
                "---RUSTCONN_PROC_STAT---",
                "---RUSTCONN_MEMINFO---",
                &line,
            ),
            // With cgroup v1 the one in an LXC container is its own.
            None if is_docker => return Err(unknown()),
            None => {}
        }
        if is_docker {
            let memory = facts.memory_lines(&answer).ok_or_else(unknown)?;
            replace(
                &mut answer,
                "---RUSTCONN_MEMINFO---",
                "---RUSTCONN_LOADAVG---",
                &memory,
            );
            // The disk under the layers of the image is the host's.
            replace(&mut answer, "---RUSTCONN_DF---", "---RUSTCONN_END---", "");
        }
        replace(
            &mut answer,
            "---RUSTCONN_LOADAVG---",
            "---RUSTCONN_NET_DEV---",
            "",
        );
        Ok(answer)
    }
}

/// The script that runs `command` on a node of the cluster, as the console does.
fn on_node(node: Option<&(String, Option<String>)>, command: &str) -> String {
    let ssh = "exec ssh -o BatchMode=yes";
    let there = shell_words::quote(command);
    match node {
        None => format!("exec {command} </dev/null"),
        Some((name, None)) => format!("{ssh} {name} {there} </dev/null"),
        Some((name, Some(address))) => format!(
            "k=/etc/pve/nodes/{name}/ssh_known_hosts; o=\n\
             if [ -r $k ]; then o=\"-o UserKnownHostsFile=$k -o GlobalKnownHostsFile=none -o StrictHostKeyChecking=yes\"; fi\n\
             {ssh} -o HostKeyAlias={name} $o {address} {there} </dev/null"
        ),
    }
}

/// Puts `body` between two marks of `text`, when both are there.
fn replace(text: &mut String, start: &str, end: &str, body: &str) {
    let Some(from) = text.find(start).map(|at| at + start.len()) else {
        return;
    };
    let Some(to) = text[from..].find(end).map(|at| at + from) else {
        return;
    };
    text.replace_range(from..to, &format!("\n{body}\n"));
}

/// What [`FACTS`] printed.
struct Facts<'a>(&'a str);

impl<'a> Facts<'a> {
    /// The content of a file.
    fn of(&self, name: &str) -> Option<&'a str> {
        let mut rest = self.0;
        while let Some(at) = rest.find("@@") {
            rest = &rest[at + 2..];
            let (file, content) = rest.split_once('\n')?;
            if file.trim().ends_with(name) {
                return Some(content.split("@@").next().unwrap_or("").trim());
            }
        }
        None
    }

    fn number(&self, name: &str) -> Option<f64> {
        let first = self.of(name)?.split_whitespace().next()?;
        first.parse().ok().filter(|n: &f64| n.is_finite())
    }

    /// The number after `key` in a file of such pairs.
    fn field(&self, name: &str, key: &str) -> Option<f64> {
        self.of(name)?
            .lines()
            .find_map(|line| line.trim().strip_prefix(key)?.strip_prefix(' '))
            .and_then(|value| value.trim().parse().ok())
    }

    fn processors(&self) -> Option<u32> {
        self.of("nproc")?.parse().ok().filter(|n| *n > 0)
    }

    /// How many processors it may keep busy, which can be less than one.
    fn cpu_limit(&self) -> Option<f64> {
        let there = f64::from(self.processors()?);
        let quota = self.of("/cpu.max").and_then(|max| {
            let (quota, period) = max.split_once(' ')?;
            Some((
                quota.parse::<f64>().ok()?,
                period.trim().parse::<f64>().ok()?,
            ))
        });
        let quota = quota.or_else(|| {
            Some((
                self.number("/cpu.cfs_quota_us")?,
                self.number("/cpu.cfs_period_us")?,
            ))
        });
        Some(match quota {
            Some((quota, period)) if quota > 0.0 && period > 0.0 => (quota / period).min(there),
            _ => there,
        })
    }

    /// The line of `/proc/stat`, in microseconds.
    fn cpu_line(&self) -> Option<String> {
        let used = self
            .field("/cpu.stat", "usage_usec")
            .or_else(|| self.number("/cpuacct.usage").map(|nanos| nanos / 1000.0))?;
        let available = self.number("/proc/uptime")? * 1e6 * self.cpu_limit()?;
        let idle = (available - used).max(0.0);
        Some(format!("cpu {used:.0} 0 0 {idle:.0} 0 0 0 0"))
    }

    /// The lines of `/proc/meminfo`. `answer` has those of the host.
    fn memory_lines(&self, answer: &str) -> Option<String> {
        let host = answer.lines().find_map(|l| l.strip_prefix("MemTotal:"))?;
        let host: f64 = host.split_whitespace().next()?.parse().ok()?;
        let in_use = self
            .number("/memory.current")
            .or_else(|| self.number("/memory.usage_in_bytes"))?;
        // Files that were read and can be forgotten, as `docker stats` counts them.
        let cache = self
            .field("/memory.stat", "total_inactive_file")
            .or_else(|| self.field("/memory.stat", "inactive_file"))
            .unwrap_or(0.0);
        let limit = self
            .number("/memory.max")
            .or_else(|| self.number("/memory.limit_in_bytes"))
            .map_or(host, |bytes| (bytes / 1024.0).min(host));
        let free = (limit - (in_use - cache).max(0.0) / 1024.0).max(0.0);
        let mut lines = String::new();
        let _ = write!(
            lines,
            "MemTotal: {limit:.0} kB\nMemAvailable: {free:.0} kB\nSwapTotal: 0 kB\nSwapFree: 0 kB"
        );
        Some(lines)
    }

    /// Seconds since its first process started.
    fn container_uptime(&self) -> Option<f64> {
        let (_, fields) = self.of("/proc/1/stat")?.rsplit_once(')')?;
        let started: f64 = fields.split_whitespace().nth(19)?.parse().ok()?;
        Some((self.number("/proc/uptime")? - started / TICKS_PER_SEC).max(0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::docker::shell_command;
    use crate::monitoring::MetricsParser;
    use crate::proxmox::SudoPrompt;

    const HOP: &str = "k=/etc/pve/nodes/pve2/ssh_known_hosts; [ -r $k ] && exec ssh -t -o HostKeyAlias=pve2 -o UserKnownHostsFile=$k -o GlobalKnownHostsFile=none -o StrictHostKeyChecking=yes 10.0.0.2 pct enter 102; exec ssh -t -o HostKeyAlias=pve2 10.0.0.2 pct enter 102";

    fn lxc(vmid: u32, node: Option<(&str, Option<&str>)>) -> GuestKind {
        GuestKind::Lxc {
            vmid,
            node: node.map(|(name, at)| (name.to_string(), at.map(str::to_string))),
        }
    }

    #[test]
    fn the_guest_is_read_from_the_console_command() {
        let kind = |command: &str| Guest::of(command).map(|guest| guest.kind);
        assert_eq!(kind("exec pct enter 101"), Some(lxc(101, None)));
        assert_eq!(
            kind("exec ssh -t pve2 pct enter 102"),
            Some(lxc(102, Some(("pve2", None))))
        );
        assert_eq!(kind(HOP), Some(lxc(102, Some(("pve2", Some("10.0.0.2"))))));
        assert_eq!(kind("exec qm terminal 9"), Some(GuestKind::SerialConsole));
        for other in [
            "exec sudo ssh other 'pct enter 101'",
            "",
            "htop",
            "exec pct enter 101; id",
            "pct enter $(id)",
        ] {
            assert_eq!(kind(other), None, "{other}");
        }
        for sudo in ["sudo ".to_string(), SudoPrompt::default().command()] {
            let command = format!("exec {sudo}sh -c {}", shell_words::quote(HOP));
            let guest = Guest::of(&command).expect("guest");
            assert!(guest.sudo);
            assert_eq!(guest.kind, lxc(102, Some(("pve2", Some("10.0.0.2")))));
        }
        let docker = Guest::of(&shell_command("web", None)).expect("guest");
        assert!(matches!(docker.kind, GuestKind::Docker(c) if c.name == "web"));
    }

    #[test]
    fn only_the_commands_of_the_monitor_enter_the_guest() {
        let guest = Guest::of("exec pct enter 101").expect("guest");
        assert!(guest.command(METRICS_COMMAND, false).is_some());
        assert!(guest.command("reboot", false).is_none());
        let sudo = Guest {
            sudo: true,
            ..guest
        };
        let with = |password| sudo.command(METRICS_COMMAND, password).expect("command");
        assert!(with(true).starts_with("exec sudo -S -p '' sh -c "));
        assert!(with(false).starts_with("exec sudo -n sh -c "));
        let failed = "SSH command failed (exit status: 1): Sorry, try again.";
        assert!(sudo.is_refused_by_sudo(failed));
        assert!(!sudo.is_refused_by_sudo(&format!("{failed} {STARTED}")));
        assert!(!sudo.is_refused_by_sudo("SSH command failed (exit status: 255): refused"));
    }

    /// The host has 8 GiB, a load, and its own counters.
    fn answer(facts: &str) -> String {
        format!(
            "{facts}---RUSTCONN_PROC_STAT---\ncpu 9 9 9 9 9 9 9 9 0 0\n---RUSTCONN_MEMINFO---\n\
             MemTotal: 8388608 kB\nMemAvailable: 1048576 kB\nSwapTotal: 0 kB\nSwapFree: 0 kB\n\
             ---RUSTCONN_LOADAVG---\n9.0 9.0 9.0 1/900 77\n---RUSTCONN_NET_DEV---\n\
             lo: 5 0 0 0 0 0 0 0 5 0\neth0: 100 0 0 0 0 0 0 0 200 0\n---RUSTCONN_DF---\n\
             overlay 1000 500 500 50% /\n---RUSTCONN_END---\n"
        )
    }

    const DOCKER_FACTS: &str = "@@/sys/fs/cgroup/cpu.stat\nusage_usec 30000000\nuser_usec 1\n\n\
        @@/sys/fs/cgroup/cpu.max\n50000 100000\n\n@@/sys/fs/cgroup/memory.current\n209715200\n\n\
        @@/sys/fs/cgroup/memory.max\n536870912\n\n\
        @@/sys/fs/cgroup/memory.stat\nanon 5\ninactive_file 104857600\n\n\
        @@/proc/uptime\n1000.00 5000.00\n\n@@/proc/1/stat\n\
        1 (a) b) S 0 1 1 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 94000 0 0\n\n@@nproc\n4\n";

    #[test]
    fn a_docker_container_shows_its_own_use_and_limits() {
        let guest = Guest::of(&shell_command("web", None)).expect("guest");
        let output = guest
            .read(METRICS_COMMAND, &answer(DOCKER_FACTS))
            .expect("read");
        let parsed = MetricsParser::parse(&output).expect("parsed");
        // Half a processor for 1000 seconds, of which 30 were used.
        assert_eq!(parsed.cpu.user, 30_000_000);
        assert_eq!(parsed.cpu.idle, 470_000_000);
        assert_eq!(parsed.memory.total_kib, 512 * 1024);
        assert_eq!(parsed.memory.used_kib, 100 * 1024);
        assert_eq!(parsed.load_average.total_procs, 0);
        assert!(parsed.disks.is_empty());
        assert_eq!(parsed.network.rx_bytes, 100);

        let info = format!(
            "{DOCKER_FACTS}---RUSTCONN_UNAME---\n6.1\n---RUSTCONN_OSRELEASE---\n\
             ---RUSTCONN_UPTIME---\n1000.00 1\n---RUSTCONN_HWINFO---\nCPUTHREADS=64\nCPUCORES=32\n\
             ARCH=x86_64\n---RUSTCONN_NETWORK_ID---\nweb\n---RUSTCONN_IPS---\n\n\
             ---RUSTCONN_SYSINFO_END---\n"
        );
        let output = guest.read(SYSTEM_INFO_COMMAND, &info).expect("read");
        let info = MetricsParser::parse_system_info(&output).expect("parsed");
        assert_eq!((info.uptime_secs, info.cpu_cores), (60, 4));
        // Nothing of the host is shown for the container.
        assert!(guest.read(METRICS_COMMAND, &answer("")).is_err());
    }

    #[test]
    fn an_lxc_container_keeps_the_memory_and_disk_it_shows() {
        let guest = Guest::of("exec pct enter 101").expect("guest");
        let output = guest
            .read(METRICS_COMMAND, &answer(DOCKER_FACTS))
            .expect("read");
        let parsed = MetricsParser::parse(&output).expect("parsed");
        assert_eq!(parsed.cpu.user, 30_000_000);
        assert_eq!(parsed.memory.total_kib, 8_388_608);
        assert_eq!(parsed.disks.len(), 1);
        assert_eq!(parsed.load_average.total_procs, 0);
        // With cgroup v1 the processor time in `/proc` is its own.
        let old = guest.read(METRICS_COMMAND, &answer("")).expect("read");
        assert_eq!(MetricsParser::parse(&old).expect("parsed").cpu.user, 9);
    }

    #[cfg(unix)]
    #[test]
    fn the_command_reaches_the_container_through_a_node() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("dir");
        // `ssh` hands its last argument to a shell, and `pct` runs what comes after `--`.
        let fakes = [
            (
                "ssh",
                "#!/bin/sh\nfor last; do :; done\necho \"to $*\" | head -c 60\necho\nexec sh -c \"$last\"\n",
            ),
            (
                "pct",
                "#!/bin/sh\necho \"pct $1 $2 $3\"\nshift 3\nexec \"$@\"\n",
            ),
        ];
        for (name, script) in fakes {
            let path = dir.path().join(name);
            std::fs::write(&path, script).expect("fake");
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("mode");
        }
        for (console, hop) in [
            ("exec pct enter 102", false),
            ("exec ssh -t pve2 pct enter 102", true),
            (HOP, true),
        ] {
            let guest = Guest::of(console).expect("guest");
            let command = guest.command(METRICS_COMMAND, false).expect("command");
            for shell in ["/bin/sh", "/bin/tcsh"]
                .into_iter()
                .filter(|s| std::path::Path::new(s).exists())
            {
                let out = std::process::Command::new(shell)
                    .args(["-c", &command])
                    .env("PATH", format!("{}:/usr/bin:/bin", dir.path().display()))
                    .env("HOME", dir.path())
                    .output()
                    .expect("shell");
                let text = String::from_utf8_lossy(&out.stdout);
                assert_eq!(
                    text.starts_with("@@started\nto -o BatchMode=yes"),
                    hop,
                    "{text}"
                );
                assert!(text.contains("pct exec 102 --\n"), "{text}");
                assert!(text.contains("@@nproc\n"), "{text}");
                assert!(text.contains("---RUSTCONN_END---"), "{text}");
            }
        }
    }
}
