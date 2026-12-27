//! Kubernetes clusters against a `kubectl` that is a script.

#![allow(clippy::unwrap_used, reason = "tests unwrap expected values directly")]

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use rustconn_core::config::ConfigManager;
use rustconn_core::models::{Connection, PasswordSource, SshAuthMethod};
use uuid::Uuid;

use crate::conn_detail::{LocalVarDto, blank_session, connection_to_detail};
use crate::inventory::{delete_group_with_cm, resolve_pod_launch};
use crate::kubernetes::{
    ClusterDto, PodView, find_target, get_cluster, list_containers, probe_cluster, save_cluster,
};
use crate::ops::refresh_dynamic_folder_with_cm;
use crate::vault::VaultState;

/// Lists what is in the files next to it, and writes down how it was called.
const KUBECTL: &str = r#"#!/bin/sh
cd "$(dirname "$0")"
printf '%s|%s\n' "$PROFILE" "$*" >> calls
case "$*" in
  *get-contexts*) printf 'prod\nstage\n' ;;
  *current-context*) echo stage ;;
  *"get namespaces"*) cat namespaces || exit 1 ;;
  *"get pods"*) cat pods ;;
  *"get pod "*) cat pod.json ;;
esac
"#;

struct Lab {
    dir: PathBuf,
    cm: ConfigManager,
    vault: VaultState,
}

impl Lab {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("nook-k8s-{}", Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("cfg")).unwrap();
        let lab = Self {
            cm: ConfigManager::with_config_dir(dir.join("cfg")),
            vault: VaultState::new(),
            dir,
        };
        lab.write("kubectl", KUBECTL);
        let kubectl = lab.dir.join("kubectl");
        std::fs::set_permissions(kubectl, std::fs::Permissions::from_mode(0o755)).unwrap();
        lab.write("namespaces", "default\nempty\nweb\n");
        lab.write(
            "pods",
            "default\tapi-1\tRunning\t\t\nweb\tapp-0\tPending\t\tErrImagePull\nweb\tjob-1\tSucceeded\t\t\n",
        );
        lab
    }

    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.dir.join(name), text).unwrap();
    }

    fn cluster(&self) -> ClusterDto {
        let mut session = connection_to_detail(&blank_session());
        session.local_variables.push(LocalVarDto {
            name: "PROFILE".to_string(),
            value: "blue".to_string(),
            is_secret: false,
            description: None,
        });
        session.log_enabled = true;
        session
            .expect_rules
            .push(crate::conn_detail::ExpectRuleDto::from(
                &rustconn_core::automation::ExpectRule::new("word:", "${password}"),
            ));
        ClusterDto {
            id: None,
            name: "Prod".to_string(),
            icon: None,
            parent_id: None,
            remote: false,
            host: String::new(),
            port: 22,
            username: None,
            auth: "key".to_string(),
            key_path: None,
            jump_host_id: None,
            kubectl: Some(self.dir.join("kubectl").display().to_string()),
            kubeconfig: None,
            context: Some("prod".to_string()),
            run_as: None,
            namespaces: Vec::new(),
            shell: None,
            show_finished: false,
            environment: None,
            timeout_secs: 20,
            retry_interval_secs: None,
            refresh_interval_secs: None,
            session,
        }
    }

    async fn save(&self, input: ClusterDto) -> String {
        save_cluster(&self.vault, &self.cm, input, None)
            .await
            .unwrap()
            .result
            .group_id
    }

    async fn refresh(&self, id: &str) -> Result<(), String> {
        refresh_dynamic_folder_with_cm(&self.cm, &self.vault, id)
            .await
            .map(|_| ())
    }

    fn folders(&self) -> Vec<String> {
        let mut names: Vec<_> = self
            .cm
            .load_groups()
            .unwrap()
            .into_iter()
            .map(|g| g.name)
            .collect();
        names.sort_unstable();
        names
    }

    fn pods(&self) -> Vec<Connection> {
        let mut pods = self.cm.load_connections().unwrap();
        pods.sort_by(|a, b| a.name.cmp(&b.name));
        pods
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[tokio::test]
async fn a_cluster_shows_its_namespaces_and_pods() {
    let lab = Lab::new();
    let id = lab.save(lab.cluster()).await;
    lab.refresh(&id).await.unwrap();

    assert_eq!(lab.folders(), ["Prod", "default", "empty", "web"]);
    let pods = lab.pods();
    let shown: Vec<_> = pods
        .iter()
        .map(|p| (p.name.as_str(), p.description.as_deref().unwrap()))
        .collect();
    assert_eq!(shown, [("api-1", "Running"), ("app-0", "ErrImagePull")]);
    assert!(pods[0].log_config.as_ref().is_some_and(|log| log.enabled));
    assert!(pods[0].local_variables.contains_key("PROFILE"));

    let calls = std::fs::read_to_string(lab.dir.join("calls")).unwrap();
    assert!(calls.lines().all(|c| c.starts_with("blue|--context=prod ")));

    // A namespace that is gone leaves, one that failed to be read does not.
    lab.write("namespaces", "default\n");
    lab.write("pods", "default\tapi-1\tRunning\t\t\n");
    lab.refresh(&id).await.unwrap();
    assert_eq!(lab.folders(), ["Prod", "default"]);
    assert_eq!(lab.pods()[0].id, pods[0].id, "the same pod keeps its id");
    std::fs::remove_file(lab.dir.join("namespaces")).unwrap();
    assert!(lab.refresh(&id).await.is_err());
    assert_eq!(lab.folders(), ["Prod", "default"]);
    let inventory = crate::inventory::load_inventory_with_cm(&lab.cm).unwrap();
    let cluster = inventory.groups.iter().find(|g| g.name == "Prod").unwrap();
    assert!(cluster.dynamic_last_error.is_some());

    delete_group_with_cm(&lab.cm, &id).unwrap();
    assert!(lab.folders().is_empty());
    assert!(lab.pods().is_empty());
}

#[tokio::test]
async fn chosen_namespaces_are_read_one_by_one() {
    let lab = Lab::new();
    std::fs::remove_file(lab.dir.join("namespaces")).unwrap();
    lab.write("pods", "");
    let mut input = lab.cluster();
    input.namespaces = vec!["web".to_string(), "db".to_string()];
    let id = lab.save(input).await;
    lab.refresh(&id).await.unwrap();
    assert_eq!(lab.folders(), ["Prod", "db", "web"]);
    let calls = std::fs::read_to_string(lab.dir.join("calls")).unwrap();
    assert!(calls.contains("--namespace=web") && calls.contains("--namespace=db"));
    assert!(!calls.contains("get namespaces") && !calls.contains("--all-namespaces"));

    let mut bad = lab.cluster();
    bad.namespaces = vec!["--all".to_string()];
    let refused = save_cluster(&lab.vault, &lab.cm, bad, None).await;
    assert!(refused.is_err());
}

#[tokio::test]
async fn a_session_enters_the_chosen_container() {
    let lab = Lab::new();
    lab.write(
        "pod.json",
        r#"{"spec":{"containers":[{"name":"app"},{"name":"proxy"}]},
            "status":{"containerStatuses":[{"name":"app","state":{"running":{}}}]}}"#,
    );
    let id = lab.save(lab.cluster()).await;
    lab.refresh(&id).await.unwrap();
    let pod = lab.pods()[0].id.to_string();
    let containers = list_containers(&lab.cm, &lab.vault, &pod).await.unwrap();
    let seen: Vec<_> = containers
        .iter()
        .map(|c| (c.name.as_str(), c.running))
        .collect();
    assert_eq!(seen, [("app", true), ("proxy", false)]);

    let launch = resolve_pod_launch(&lab.cm, &pod, PodView::Shell(Some("app"))).unwrap();
    assert!(launch.program.ends_with("/kubectl"));
    let line = launch.args.join(" ");
    assert!(
        line.starts_with("--context=prod exec -i -t --namespace=default --container=app api-1 -- "),
        "{line}"
    );
    let logs = resolve_pod_launch(&lab.cm, &pod, PodView::Logs("proxy")).unwrap();
    assert_eq!(
        logs.args.join(" "),
        "--context=prod logs --follow --tail=500 --namespace=default --container=proxy -- api-1"
    );
    assert_eq!(logs.title, "Logs: api-1 · proxy");
    let (conn, _, _) = logs.vault_context.unwrap();
    assert!(conn.automation.expect_rules.is_empty());
    for view in [PodView::Shell(Some("--app")), PodView::Logs("--app")] {
        assert!(resolve_pod_launch(&lab.cm, &pod, view).is_err());
    }

    // The same through a server.
    let mut remote = get_cluster(&lab.cm, &id).unwrap();
    remote.remote = true;
    remote.host = "k8s.lan".to_string();
    remote.port = 2222;
    remote.username = Some("ops".to_string());
    remote.key_path = Some("/keys/id".to_string());
    lab.save(remote).await;
    let launch = resolve_pod_launch(&lab.cm, &pod, PodView::Shell(Some("app"))).unwrap();
    assert_eq!(launch.program, "ssh");
    let line = launch.args.join(" ");
    for part in [
        "2222",
        "/keys/id",
        "ops@k8s.lan",
        "PROFILE='blue'",
        "--container=app api-1",
    ] {
        assert!(line.contains(part), "{part} is not in {line}");
    }
    assert!(
        line.contains(" -t") && !line.contains("exec $SHELL"),
        "{line}"
    );
    assert!(launch.supports_ssh_askpass);
    let logs = resolve_pod_launch(&lab.cm, &pod, PodView::Logs("app")).unwrap();
    let line = logs.args.join(" ");
    assert!(line.contains("PROFILE='blue'") && line.contains(" logs --follow "));
    assert!(line.ends_with("--container=app -- api-1"), "{line}");

    let groups = lab.cm.load_groups().unwrap();
    let login = find_target(id.parse().unwrap(), &[], &groups).unwrap();
    assert_eq!((login.host.as_str(), login.port), ("k8s.lan", 2222));
}

#[tokio::test]
async fn a_test_tells_the_contexts_and_namespaces() {
    let lab = Lab::new();
    let found = probe_cluster(&lab.vault, &lab.cm, &lab.cluster(), None, false)
        .await
        .unwrap();
    assert_eq!(found.contexts, ["prod", "stage"]);
    assert_eq!(found.current_context.as_deref(), Some("stage"));
    assert_eq!(found.namespaces, ["default", "empty", "web"]);
    assert!(lab.folders().is_empty(), "a test saves nothing");

    let mut missing = lab.cluster();
    missing.kubectl = Some("nook-no-such-kubectl".to_string());
    let found = probe_cluster(&lab.vault, &lab.cm, &missing, None, false)
        .await
        .unwrap();
    assert!(found.error.unwrap().starts_with("kubectl was not found"));
}

#[tokio::test]
async fn the_wizard_reads_back_what_it_saved() {
    let lab = Lab::new();
    let mut input = lab.cluster();
    input.remote = true;
    input.host = "k8s.lan".to_string();
    input.auth = "agent".to_string();
    input.run_as = Some("viewer".to_string());
    input.environment = Some("Production".to_string());
    input.retry_interval_secs = Some(10);
    input.refresh_interval_secs = Some(60);
    let id = lab.save(input.clone()).await;
    let read = get_cluster(&lab.cm, &id).unwrap();
    let as_json = |mut c: ClusterDto| {
        c.id = None;
        c.session.id = None;
        serde_json::to_value(c).unwrap()
    };
    assert_eq!(as_json(read), as_json(input.clone()));
    assert_eq!(
        lab.cm.load_groups().unwrap()[0].ssh_auth_method,
        Some(SshAuthMethod::Agent)
    );

    // Without a password there is nothing to log in with.
    input.auth = "password".to_string();
    let refused = save_cluster(&lab.vault, &lab.cm, input, None).await;
    assert!(refused.is_err());
}

#[tokio::test]
async fn the_ssh_password_is_kept_in_the_vault_and_leaves_with_the_cluster() {
    let mut lab = Lab::new();
    let keyring = std::sync::Arc::new(crate::vault_tests::TestKeyring::default());
    lab.vault =
        VaultState::with_test_keyring(std::sync::Arc::clone(&keyring)
            as std::sync::Arc<dyn rustconn_core::secret::SecretBackend>);
    let mut input = lab.cluster();
    input.remote = true;
    input.host = "k8s.lan".to_string();
    input.auth = "password".to_string();
    let password = Some(secrecy::SecretString::from("s3cret"));
    let saved = save_cluster(&lab.vault, &lab.cm, input, password)
        .await
        .unwrap();
    assert_eq!(saved.vault_warning, None);
    let id = saved.result.group_id;

    let groups = lab.cm.load_groups().unwrap();
    assert_eq!(groups[0].password_source, Some(PasswordSource::Vault));
    let toml = std::fs::read_to_string(lab.dir.join("cfg/groups.toml")).unwrap();
    assert!(!toml.contains("s3cret"));
    let settings = lab.cm.load_settings().unwrap();
    let login = find_target(id.parse().unwrap(), &[], &groups).unwrap();
    let password = async || {
        use secrecy::ExposeSecret;
        lab.vault
            .resolve_for_connection(&login, &groups, &settings)
            .await
            .unwrap()
            .and_then(|c| c.password)
            .map(|p| p.expose_secret().to_string())
    };
    assert_eq!(password().await.as_deref(), Some("s3cret"));

    let deleted = crate::vault_move::delete_group(&lab.vault, &lab.cm, &id, false)
        .await
        .unwrap();
    assert_eq!(deleted.vault_warning, None);
    assert_eq!(password().await, None);
}
