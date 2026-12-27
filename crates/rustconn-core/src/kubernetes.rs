//! Namespaces, pods and containers of a Kubernetes cluster, read with `kubectl`.
//!
//! `kubectl` runs on this computer or, over SSH, on a server that has it. This module builds the
//! commands and reads their output; it runs nothing itself.

use serde_json::Value;

use crate::models::{DynamicConnectionEntry, KubernetesConfig, KubernetesSource, ProtocolConfig};
use crate::ssh_tunnel::{shell_single_quote, shell_word};

/// Where servers have `kubectl` besides the short `PATH` of a command run over SSH.
const REMOTE_DIRS: &str =
    "/usr/local/bin:/snap/bin:/opt/homebrew/bin:/opt/bin:/var/lib/rancher/rke2/bin";

/// One pod per line: namespace, name, phase, deletion time and why its containers wait.
const PODS_JSONPATH: &str = concat!(
    r#"jsonpath={range .items[*]}{.metadata.namespace}{"\t"}{.metadata.name}{"\t"}"#,
    r#"{.status.phase}{"\t"}{.metadata.deletionTimestamp}{"\t"}"#,
    r#"{.status.containerStatuses[*].state.waiting.reason}{"\n"}{end}"#
);

const NAMES_JSONPATH: &str = r#"jsonpath={range .items[*]}{.metadata.name}{"\n"}{end}"#;

/// Starts bash where the image has it.
const AUTO_SHELL: &str = "command -v bash >/dev/null 2>&1 && exec bash; exec sh";

/// The annotation that names the container `kubectl exec` uses by itself.
const DEFAULT_CONTAINER: &str = "kubectl.kubernetes.io/default-container";

/// A pod as the folder shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pod {
    /// Its namespace
    pub namespace: String,
    /// Its name
    pub name: String,
    /// What `kubectl get pods` calls the status, such as `Running` or `CrashLoopBackOff`
    pub status: String,
    /// Whether it has run to its end
    pub finished: bool,
}

/// A container a session can be opened in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Container {
    /// Its name
    pub name: String,
    /// Its image
    pub image: String,
    /// Whether it is running now
    pub running: bool,
    /// Why it is not running, as Kubernetes says it
    pub state: String,
}

/// The arguments that list all namespaces.
#[must_use]
pub fn namespaces_args() -> Vec<String> {
    words(&["get", "namespaces", "-o", NAMES_JSONPATH])
}

/// The arguments that list the pods of `namespace`, or of all of them.
#[must_use]
pub fn pods_args(namespace: Option<&str>) -> Vec<String> {
    let scope = namespace.map_or_else(
        || "--all-namespaces".to_string(),
        |name| format!("--namespace={name}"),
    );
    let mut args = words(&["get", "pods"]);
    args.extend([scope, "-o".to_string(), PODS_JSONPATH.to_string()]);
    args
}

/// The arguments that read one pod.
#[must_use]
pub fn pod_args(namespace: &str, pod: &str) -> Vec<String> {
    vec![
        "get".to_string(),
        "pod".to_string(),
        format!("--namespace={namespace}"),
        "-o".to_string(),
        "json".to_string(),
        "--".to_string(),
        pod.to_string(),
    ]
}

/// The arguments that open a shell in a container.
#[must_use]
pub fn exec_args(
    source: &KubernetesSource,
    namespace: &str,
    pod: &str,
    container: Option<&str>,
) -> Vec<String> {
    let mut args = words(&["exec", "-i", "-t"]);
    args.push(format!("--namespace={namespace}"));
    if let Some(container) = container {
        args.push(format!("--container={container}"));
    }
    args.extend([pod.to_string(), "--".to_string()]);
    match set(source.shell.as_deref()) {
        Some(shell) => args.extend(shell.split_whitespace().map(str::to_string)),
        None => args.extend(words(&["sh", "-c", AUTO_SHELL])),
    }
    args
}

/// The arguments that show the end of the log of a container, and what is added to it.
#[must_use]
pub fn logs_args(namespace: &str, pod: &str, container: &str) -> Vec<String> {
    let mut args = words(&["logs", "--follow", "--tail=500"]);
    args.push(format!("--namespace={namespace}"));
    args.push(format!("--container={container}"));
    args.extend(["--".to_string(), pod.to_string()]);
    args
}

fn words(list: &[&str]) -> Vec<String> {
    list.iter().map(|word| (*word).to_string()).collect()
}

fn set(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

/// The program and the options that come before every `kubectl` command.
fn program(source: &KubernetesSource) -> (String, Vec<String>) {
    let mut command = set(source.kubectl.as_deref())
        .unwrap_or("kubectl")
        .split_whitespace()
        .map(str::to_string);
    (
        command.next().unwrap_or_else(|| "kubectl".to_string()),
        command.collect(),
    )
}

fn target_options(source: &KubernetesSource) -> impl Iterator<Item = String> + '_ {
    let option = |name: &str, value: &Option<String>| {
        set(value.as_deref()).map(|value| format!("--{name}={value}"))
    };
    option("context", &source.context)
        .into_iter()
        .chain(option("as", &source.run_as))
}

/// `args` as a command of this computer: the program and its arguments.
#[must_use]
pub fn local_command(source: &KubernetesSource, args: &[String]) -> (String, Vec<String>) {
    let (program, mut all) = program(source);
    if let Some(path) = set(source.kubeconfig.as_deref()) {
        let home = path.strip_prefix("~/").zip(dirs::home_dir());
        let path = home.map_or_else(
            || path.to_string(),
            |(rest, home)| home.join(rest).display().to_string(),
        );
        all.push(format!("--kubeconfig={path}"));
    }
    all.extend(target_options(source));
    all.extend_from_slice(args);
    (program, all)
}

/// `args` as one line for the shell of the server, with `variables` in the environment.
#[must_use]
pub fn remote_command<'a>(
    source: &KubernetesSource,
    args: &[String],
    variables: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> String {
    let (program, prefix) = program(source);
    let mut line = vec!["env".to_string(), format!("PATH=\"$PATH\":{REMOTE_DIRS}")];
    let mut variables: Vec<_> = variables
        .into_iter()
        .filter(|(name, _)| is_variable_name(name))
        .map(|(name, value)| format!("{name}={}", shell_single_quote(value)))
        .collect();
    variables.sort_unstable();
    line.extend(variables);
    line.push(shell_word(&program));
    line.extend(prefix.iter().map(|word| shell_word(word)));
    if let Some(path) = set(source.kubeconfig.as_deref()) {
        line.push(path.strip_prefix("~/").map_or_else(
            || shell_word(&format!("--kubeconfig={path}")),
            // The shell of the server expands it, for the user that logs in.
            |rest| format!("--kubeconfig=\"$HOME\"/{}", shell_word(rest)),
        ));
    }
    line.extend(target_options(source).map(|option| shell_word(&option)));
    line.extend(args.iter().map(|arg| shell_word(arg)));
    line.join(" ")
}

/// Whether `name` can be an environment variable, and nothing else, in a command line.
#[must_use]
pub fn is_variable_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Whether `name` can be the name of a namespace, a pod or a container.
#[must_use]
pub fn is_resource_name(name: &str) -> bool {
    let is_edge = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
    name.starts_with(is_edge)
        && name.ends_with(is_edge)
        && name.chars().all(|c| is_edge(c) || matches!(c, '-' | '.'))
}

/// Reads the output of [`namespaces_args`].
#[must_use]
pub fn parse_names(output: &str) -> Vec<String> {
    let mut names: Vec<String> = output
        .lines()
        .map(str::trim)
        .filter(|name| is_resource_name(name))
        .map(str::to_string)
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}

/// Reads the output of [`pods_args`].
#[must_use]
pub fn parse_pods(output: &str) -> Vec<Pod> {
    let mut pods: Vec<Pod> = output
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\t').map(str::trim);
            let namespace = fields.next().filter(|name| is_resource_name(name))?;
            let name = fields.next().filter(|name| is_resource_name(name))?;
            let phase = fields.next().unwrap_or_default();
            let is_deleted = !fields.next().unwrap_or_default().is_empty();
            let waits = fields.next().unwrap_or_default().split_whitespace().next();
            let status = match (is_deleted, waits) {
                (true, _) => "Terminating",
                (false, Some(reason)) => reason,
                (false, None) if phase.is_empty() => "Unknown",
                (false, None) => phase,
            };
            Some(Pod {
                namespace: namespace.to_string(),
                name: name.to_string(),
                status: status.to_string(),
                finished: matches!(phase, "Succeeded" | "Failed"),
            })
        })
        .collect();
    pods.sort_by(|a, b| (&a.namespace, &a.name).cmp(&(&b.namespace, &b.name)));
    pods
}

/// Reads the containers from the output of [`pod_args`], the default one first.
///
/// Init containers are left out, unless they keep running next to the others.
///
/// # Errors
///
/// Returns a message when the output is not a pod.
pub fn parse_containers(output: &str) -> Result<Vec<Container>, String> {
    let pod: Value = serde_json::from_str(output)
        .map_err(|e| format!("kubectl did not describe the pod: {e}"))?;
    let list = |path: &str| pod.pointer(path).and_then(Value::as_array);
    let text = |value: &Value, key: &str| {
        value
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let sidecars = list("/spec/initContainers")
        .into_iter()
        .flatten()
        .filter(|c| text(c, "restartPolicy") == "Always");
    let debug = list("/spec/ephemeralContainers").into_iter().flatten();
    let statuses: Vec<&Value> = [
        "/status/containerStatuses",
        "/status/initContainerStatuses",
        "/status/ephemeralContainerStatuses",
    ]
    .into_iter()
    .filter_map(list)
    .flatten()
    .collect();
    let mut containers: Vec<Container> = list("/spec/containers")
        .ok_or_else(|| "kubectl did not describe the pod".to_string())?
        .iter()
        .chain(sidecars)
        .chain(debug)
        .map(|container| {
            let name = text(container, "name");
            let state = statuses
                .iter()
                .find(|status| text(status, "name") == name)
                .and_then(|status| status.get("state")?.as_object()?.iter().next());
            Container {
                running: state.is_some_and(|(kind, _)| kind == "running"),
                state: state.map_or_else(
                    || "waiting".to_string(),
                    |(kind, detail)| {
                        let reason = text(detail, "reason");
                        if reason.is_empty() {
                            kind.clone()
                        } else {
                            reason
                        }
                    },
                ),
                image: text(container, "image"),
                name,
            }
        })
        .collect();
    let default = pod
        .pointer("/metadata/annotations")
        .and_then(|annotations| annotations.get(DEFAULT_CONTAINER)?.as_str());
    containers.sort_by_key(|c| default != Some(c.name.as_str()));
    Ok(containers)
}

/// The connections of a folder that shows `pods`, one sub-folder per namespace.
#[must_use]
pub fn pods_to_entries(source: &KubernetesSource, pods: &[Pod]) -> Vec<DynamicConnectionEntry> {
    pods.iter()
        .filter(|pod| source.show_finished || !pod.finished)
        .map(|pod| DynamicConnectionEntry {
            name: pod.name.clone(),
            host: pod.name.clone(),
            port: Some(0),
            protocol: "kubernetes".to_string(),
            username: None,
            group: Some(pod.namespace.clone()),
            tags: Vec::new(),
            description: Some(pod.status.clone()),
            protocol_config: Some(ProtocolConfig::Kubernetes(KubernetesConfig {
                namespace: Some(pod.namespace.clone()),
                pod: Some(pod.name.clone()),
                ..KubernetesConfig::default()
            })),
            inherit_credentials: source.host.is_some(),
            icon: None,
            group_icon: None,
            offer_as_jump_host: Some(false),
            stable_id: Some(format!("pod/{}/{}", pod.namespace, pod.name)),
            jump_host: None,
            automation: None,
            standalone: false,
        })
        .collect()
}

/// Turns an error of `kubectl` or `ssh` into a sentence that says what to do, with the message.
#[must_use]
pub fn explain_failure(source: &KubernetesSource, error: &str) -> String {
    let place = source.host.as_deref().unwrap_or("this computer");
    let has = |parts: &[&str]| parts.iter().any(|part| error.contains(part));
    let hint = if has(&["Host key verification failed"]) {
        format!("The host key of {place} is not known yet")
    } else if has(&["REMOTE HOST IDENTIFICATION HAS CHANGED"]) {
        format!("The host key of {place} has changed")
    } else if has(&["Permission denied (", "Permission denied, please"]) {
        format!("{place} refused the SSH login")
    } else if has(&["not found", "No such file or directory", "os error 2"])
        && has(&["127", "os error 2", "env:"])
    {
        format!("kubectl was not found on {place}. Set its command in the Protocol section")
    } else if has(&["orbidden"]) {
        "The cluster does not allow this. Choose the namespaces you have access to".to_string()
    } else if has(&["Unauthorized", "must be logged in"]) {
        "The cluster refused the credentials of the kubeconfig".to_string()
    } else if has(&["context was not found", "does not exist in the kubeconfig"]) {
        "The kubeconfig has no such context".to_string()
    } else if has(&[
        "localhost:8080",
        "no configuration has been provided",
        "stat ",
    ]) {
        format!("No usable kubeconfig was found on {place}")
    } else if has(&["timed out", "Unable to connect to the server"]) {
        "The cluster does not answer".to_string()
    } else {
        "kubectl failed".to_string()
    };
    // The first line that says something; kubectl repeats itself on several.
    let detail = error
        .strip_prefix("SSH command failed (")
        .and_then(|rest| rest.split_once("): "))
        .map_or(error, |(_, message)| message)
        .lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty())
        .unwrap_or_default();
    if detail.is_empty() {
        hint
    } else {
        format!("{hint} ({detail})")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source() -> KubernetesSource {
        KubernetesSource {
            host: Some("k8s.lan".to_string()),
            kubeconfig: Some("~/.kube/it's mine".to_string()),
            context: Some("prod; reboot".to_string()),
            ..KubernetesSource::default()
        }
    }

    #[test]
    fn a_remote_command_quotes_what_the_user_typed() {
        let args = exec_args(&source(), "web", "app-0", Some("nginx"));
        let line = remote_command(
            &source(),
            &args,
            [("AWS_PROFILE", "a b"), ("BAD; rm", "x"), ("A", "$(id)")],
        );
        assert_eq!(
            line,
            format!(
                "env PATH=\"$PATH\":{REMOTE_DIRS} A='$(id)' AWS_PROFILE='a b' kubectl \
                 --kubeconfig=\"$HOME\"/{} '--context=prod; reboot' exec -i -t --namespace=web \
                 --container=nginx app-0 -- sh -c '{AUTO_SHELL}'",
                r".kube/it's mine"
                    .replace('\'', r"'\''")
                    .replacen(".kube", "'.kube", 1)
                    + "'"
            )
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_shell_of_the_server_gives_kubectl_the_same_words() {
        let mut source = source();
        source.kubectl = Some("printf %s\\n".to_string());
        let line = remote_command(&source, &pods_args(None), []);
        let output = std::process::Command::new("sh")
            .args(["-c", &line])
            .env("HOME", "/home/me")
            .output()
            .expect("sh");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            format!(
                "--kubeconfig=/home/me/.kube/it's mine\n--context=prod; reboot\nget\npods\n\
                 --all-namespaces\n-o\n{PODS_JSONPATH}\n"
            )
        );
    }

    #[test]
    fn a_local_command_uses_the_kubectl_and_the_shell_of_the_user() {
        let source = KubernetesSource {
            kubectl: Some("k3s kubectl".to_string()),
            shell: Some("/bin/ash -l".to_string()),
            ..KubernetesSource::default()
        };
        let (program, args) = local_command(&source, &exec_args(&source, "a", "b", None));
        assert_eq!(program, "k3s");
        assert_eq!(
            args.join(" "),
            "kubectl exec -i -t --namespace=a b -- /bin/ash -l"
        );
    }

    #[test]
    fn pods_get_the_status_kubectl_shows() {
        let pods = parse_pods(
            "web\tweb-1\tRunning\t\t\nweb\tweb-0\tRunning\t\tCrashLoopBackOff\n\
             a\tjob\tSucceeded\t\t\na\told\tRunning\t2026-01-01T00:00:00Z\t\n\
             a\t--evil\tRunning\t\t\nnoise\n",
        );
        let seen: Vec<_> = pods
            .iter()
            .map(|p| format!("{}/{} {}", p.namespace, p.name, p.status))
            .collect();
        assert_eq!(
            seen,
            [
                "a/job Succeeded",
                "a/old Terminating",
                "web/web-0 CrashLoopBackOff",
                "web/web-1 Running"
            ]
        );
        let entries = pods_to_entries(&source(), &pods);
        assert_eq!(entries.len(), 3, "a finished pod is left out");
        assert!(entries.iter().all(|e| e.inherit_credentials));
    }

    #[test]
    fn containers_come_with_their_state_and_the_default_first() {
        let pod = r#"{"metadata":{"annotations":{"kubectl.kubernetes.io/default-container":"app"}},
            "spec":{"initContainers":[{"name":"setup"},{"name":"proxy","restartPolicy":"Always"}],
                    "containers":[{"name":"log","image":"l:1"},{"name":"app","image":"a:1"}]},
            "status":{"containerStatuses":[
                {"name":"app","state":{"running":{"startedAt":"x"}}},
                {"name":"log","state":{"waiting":{"reason":"ImagePullBackOff"}}}],
              "initContainerStatuses":[{"name":"proxy","state":{"running":{}}}]}}"#;
        let containers = parse_containers(pod).expect("pod");
        let seen: Vec<_> = containers
            .iter()
            .map(|c| (c.name.as_str(), c.running, c.state.as_str()))
            .collect();
        assert_eq!(
            seen,
            [
                ("app", true, "running"),
                ("log", false, "ImagePullBackOff"),
                ("proxy", true, "running")
            ]
        );
        assert!(parse_containers("Error").is_err());
    }

    #[test]
    fn failures_say_what_to_do() {
        let explain = |error: &str| explain_failure(&source(), error);
        assert!(
            explain(
                "SSH command failed (exit status: 127): env: 'kubectl': No such file or directory "
            )
            .starts_with("kubectl was not found on k8s.lan")
        );
        assert!(
            explain("SSH command failed (exit status: 255): u@h: Permission denied (publickey). ")
                .starts_with("k8s.lan refused the SSH login")
        );
        assert!(
            explain("Error from server (Forbidden): namespaces is forbidden")
                .contains("Choose the")
        );
    }

    #[test]
    fn a_source_survives_the_config_file() {
        let mut folder = crate::models::DynamicFolderConfig::new(String::new());
        folder.kubernetes = Some(KubernetesSource {
            namespaces: vec!["web".to_string()],
            session: Some(Box::new(crate::models::Connection::new_ssh(
                "k".to_string(),
                "h".to_string(),
                22,
            ))),
            ..source()
        });
        let text = toml::to_string(&folder).expect("write");
        assert_eq!(
            toml::from_str::<crate::models::DynamicFolderConfig>(&text).expect("read"),
            folder
        );
    }
}
