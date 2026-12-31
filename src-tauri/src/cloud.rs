//! Machines reached through the command line tool of a cloud: AWS Session Manager, Azure Bastion
//! and Google Cloud IAP.
//!
//! RustConn stores them as Zero Trust connections. Here each is a protocol of its own; the other
//! providers that such a connection can have keep the name `zerotrust`.

use std::collections::HashMap;

use rustconn_core::models::{
    AwsSsmConfig, AzureBastionAuth, AzureBastionConfig, Connection, GcpIapConfig, ProtocolConfig,
    ZeroTrustConfig, ZeroTrustProvider, ZeroTrustProviderConfig as Provider,
};
use rustconn_core::protocol::{Protocol, ZeroTrustProtocol, expired_credentials_login};
use serde::{Deserialize, Serialize};

use crate::inventory::LaunchCommand;

/// The settings of the form. The machine itself is the host of the connection.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct CloudDto {
    // AWS
    pub(crate) region: String,
    pub(crate) profile: String,
    // Azure
    pub(crate) resource_group: String,
    pub(crate) bastion_name: String,
    pub(crate) auth: AzureBastionAuth,
    pub(crate) ssh_key: String,
    // Google Cloud
    pub(crate) zone: String,
    pub(crate) project: String,
}

const fn provider_name(config: &Provider) -> Option<&'static str> {
    match config {
        Provider::AwsSsm(_) => Some("aws_ssm"),
        Provider::AzureBastion(_) => Some("azure_bastion"),
        Provider::GcpIap(_) => Some("gcp_iap"),
        _ => None,
    }
}

/// The protocol of a connection as the interface names it.
pub(crate) fn protocol_name(conn: &Connection) -> &'static str {
    match &conn.protocol_config {
        ProtocolConfig::ZeroTrust(zt) => provider_name(&zt.provider_config),
        _ => None,
    }
    .unwrap_or_else(|| conn.protocol.as_str())
}

/// A new configuration for one of the three protocols, or `None` for another one.
pub(crate) fn new_config(protocol: &str, target: &str) -> Option<ZeroTrustConfig> {
    let provider = match protocol {
        "aws_ssm" => ZeroTrustProvider::AwsSsm,
        "azure_bastion" => ZeroTrustProvider::AzureBastion,
        "gcp_iap" => ZeroTrustProvider::GcpIap,
        _ => return None,
    };
    let mut provider_config = match provider {
        ZeroTrustProvider::AzureBastion => Provider::AzureBastion(AzureBastionConfig::default()),
        ZeroTrustProvider::GcpIap => Provider::GcpIap(GcpIapConfig::default()),
        _ => Provider::AwsSsm(AwsSsmConfig::default()),
    };
    *crate::conn_detail::zero_trust_target(&mut provider_config) = target.trim().to_string();
    Some(ZeroTrustConfig {
        provider,
        provider_config,
        custom_args: Vec::new(),
    })
}

fn optional(value: &str) -> Option<String> {
    Some(value.trim())
        .filter(|v| !v.is_empty())
        .map(str::to_string)
}

impl CloudDto {
    pub(crate) fn of(config: &ProtocolConfig) -> Self {
        let mut dto = Self::default();
        let ProtocolConfig::ZeroTrust(zt) = config else {
            return dto;
        };
        match &zt.provider_config {
            Provider::AwsSsm(aws) => {
                dto.region = aws.region.clone().unwrap_or_default();
                if aws.profile != "default" {
                    dto.profile.clone_from(&aws.profile);
                }
            }
            Provider::AzureBastion(azure) => {
                dto.resource_group.clone_from(&azure.resource_group);
                dto.bastion_name.clone_from(&azure.bastion_name);
                dto.auth = azure.auth;
                dto.ssh_key = azure.ssh_key.clone().unwrap_or_default();
            }
            Provider::GcpIap(gcp) => {
                dto.zone.clone_from(&gcp.zone);
                dto.project = gcp.project.clone().unwrap_or_default();
            }
            _ => {}
        }
        dto
    }

    pub(crate) fn apply(&self, config: &mut ZeroTrustConfig) {
        match &mut config.provider_config {
            Provider::AwsSsm(aws) => {
                aws.region = optional(&self.region);
                aws.profile = optional(&self.profile).unwrap_or_else(|| "default".to_string());
            }
            Provider::AzureBastion(azure) => {
                azure.resource_group = self.resource_group.trim().to_string();
                azure.bastion_name = self.bastion_name.trim().to_string();
                azure.auth = self.auth;
                azure.ssh_key =
                    optional(&self.ssh_key).map(|k| crate::expand_home(&k).display().to_string());
            }
            Provider::GcpIap(gcp) => {
                gcp.zone = self.zone.trim().to_string();
                gcp.project = optional(&self.project);
            }
            _ => {}
        }
    }
}

/// Checks that a cloud connection is complete, and that its values can only be read as values.
/// The connection may come from a file.
pub(crate) fn check(conn: &Connection) -> Result<(), String> {
    let ProtocolConfig::ZeroTrust(config) = &conn.protocol_config else {
        return Ok(());
    };
    let none = String::new();
    let key_file;
    let mut fields = match &config.provider_config {
        Provider::AwsSsm(aws) => vec![
            ("Instance", &aws.target, true),
            ("Region", aws.region.as_ref().unwrap_or(&none), false),
            ("Profile", &aws.profile, false),
        ],
        Provider::AzureBastion(azure) => {
            let key = azure.ssh_key.as_ref().unwrap_or(&none);
            vec![
                ("Resource ID", &azure.target_resource_id, true),
                ("Resource Group", &azure.resource_group, true),
                ("Bastion", &azure.bastion_name, true),
                ("SSH Key", key, azure.auth == AzureBastionAuth::SshKey),
            ]
        }
        Provider::GcpIap(gcp) => vec![
            ("Instance", &gcp.instance, true),
            ("Zone", &gcp.zone, true),
            ("Project", gcp.project.as_ref().unwrap_or(&none), false),
        ],
        Provider::AzureSsh(azure) => vec![
            ("Name", &azure.vm_name, true),
            ("Resource Group", &azure.resource_group, true),
        ],
        Provider::OciBastion(oci) => {
            key_file = oci.ssh_public_key_file.display().to_string();
            vec![
                ("Bastion", &oci.bastion_id, true),
                ("Resource ID", &oci.target_resource_id, true),
                ("Address", &oci.target_private_ip, true),
                ("SSH Key", &key_file, false),
            ]
        }
        Provider::CloudflareAccess(cloudflare) => vec![
            ("Host", &cloudflare.hostname, true),
            (
                "Username",
                cloudflare.username.as_ref().unwrap_or(&none),
                false,
            ),
        ],
        Provider::Teleport(teleport) => vec![
            ("Host", &teleport.host, true),
            (
                "Username",
                teleport.username.as_ref().unwrap_or(&none),
                false,
            ),
            ("Cluster", teleport.cluster.as_ref().unwrap_or(&none), false),
        ],
        Provider::TailscaleSsh(tailscale) => vec![
            ("Host", &tailscale.host, true),
            (
                "Username",
                tailscale.username.as_ref().unwrap_or(&none),
                false,
            ),
        ],
        Provider::Boundary(boundary) => vec![
            ("Target", &boundary.target, true),
            ("Address", boundary.addr.as_ref().unwrap_or(&none), false),
        ],
        Provider::HoopDev(hoop) => vec![
            ("Name", &hoop.connection_name, true),
            ("Address", hoop.gateway_url.as_ref().unwrap_or(&none), false),
            ("Address", hoop.grpc_url.as_ref().unwrap_or(&none), false),
        ],
        // A command of the user, which is shown whole before it is imported.
        Provider::Generic(_) => return Ok(()),
    };
    fields.push(("Username", conn.username.as_ref().unwrap_or(&none), false));
    for (name, value, needed) in fields {
        if needed && value.trim().is_empty() {
            return Err(format!("Fill in the field \"{name}\""));
        }
        // The tools are scripts on Windows, where `cmd` gives these characters a meaning.
        let is_odd = |c: char| c.is_control() || "\"&|<>^%!".contains(c);
        if value.trim_start().starts_with('-') || value.contains(is_odd) {
            return Err(format!(
                "The field \"{name}\" has characters that are not allowed"
            ));
        }
    }
    Ok(())
}

/// The command of a cloud connection or of a custom command.
pub(crate) fn command(conn: &Connection, user: Option<String>) -> Result<Vec<String>, String> {
    let mut conn = conn.clone();
    conn.username = user;
    check(&conn)?;
    let mut command = ZeroTrustProtocol::new()
        .build_command(&conn)
        .ok_or_else(|| "Failed to build the custom command".to_string())?;
    if let Some(tool) = command
        .first_mut()
        .filter(|_| protocol_name(&conn) != "zerotrust")
    {
        *tool = program(tool);
    }
    Ok(command)
}

/// The program of a tool. On Windows the ones of Azure and Google are scripts, which have beside
/// them one without extension that Windows cannot run.
fn program(tool: &str) -> String {
    if cfg!(windows) && matches!(tool, "az" | "gcloud") {
        format!("{tool}.cmd")
    } else {
        tool.to_string()
    }
}

/// The `command` of a connection as this system runs it, and what it needs in its environment.
pub(crate) fn for_this_system(
    conn: &Connection,
    command: Vec<String>,
) -> (Vec<String>, HashMap<String, String>) {
    if protocol_name(conn) != "zerotrust" {
        (command, tool_path())
    } else if cfg!(windows) {
        // After `sh -c`, for the other systems. It has the arguments that follow it too.
        let typed = command.get(2).map_or("", String::as_str);
        windows_shell(typed, |name| std::env::var(name).ok())
    } else {
        (command, HashMap::new())
    }
}

/// Carries a command to the `cmd` that runs it.
const WINDOWS_COMMAND: &str = "NOOK_COMMAND";

/// How Windows runs `command`, as typed in a connection: the program with its arguments, and what
/// it finds in its environment.
///
/// `cmd` does not read the escaped quotes that a terminal writes around an argument. It puts in the
/// value of a variable before it reads the line, so the command goes there. It does that only once:
/// the variables in the command itself are put in here, with their value from `var`.
pub(crate) fn windows_shell(
    command: &str,
    var: impl Fn(&str) -> Option<String>,
) -> (Vec<String>, HashMap<String, String>) {
    let mut line = String::with_capacity(command.len());
    let mut rest = command;
    while let Some((before, after)) = rest.split_once('%') {
        line.push_str(before);
        let value = after
            .split_once('%')
            .and_then(|(name, tail)| Some((var(name).filter(|_| !name.is_empty())?, tail)));
        if let Some((value, tail)) = value {
            line.push_str(&value);
            rest = tail;
        } else {
            line.push('%');
            rest = after;
        }
    }
    line.push_str(rest);
    let shell = format!("%{WINDOWS_COMMAND}%");
    (
        ["cmd", "/D", "/C", &shell].map(String::from).into(),
        HashMap::from([(WINDOWS_COMMAND.to_string(), line)]),
    )
}

/// The arguments of [`windows_shell`] with the command in its place, to show them.
pub(crate) fn readable_args(args: &str, env: &HashMap<String, String>) -> String {
    env.get(WINDOWS_COMMAND).map_or_else(
        || args.to_string(),
        |line| args.replace(&format!("%{WINDOWS_COMMAND}%"), line),
    )
}

/// The `PATH` that finds the tools of the clouds when Nook was not started from a shell.
pub(crate) fn tool_path() -> HashMap<String, String> {
    let path = rustconn_core::cli_download::get_extended_path();
    HashMap::from([("PATH".to_string(), path)])
}

/// How to sign in again to the cloud of a connection.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct CloudLoginDto {
    pub(crate) provider: String,
    pub(crate) command: String,
}

fn login_of(conn: &Connection, output: &str) -> Option<rustconn_core::protocol::CloudLogin> {
    let ProtocolConfig::ZeroTrust(zt) = &conn.protocol_config else {
        return None;
    };
    provider_name(&zt.provider_config)?;
    check(conn).ok()?;
    expired_credentials_login(zt, output)
}

/// The sign-in that `output`, the last lines of the terminal, asks for.
pub(crate) fn sign_in_needed(conn: &Connection, output: &str) -> Option<CloudLoginDto> {
    login_of(conn, output).map(|login| CloudLoginDto {
        provider: login.provider_name().to_string(),
        command: login.command_line(),
    })
}

/// Runs the sign-in of [`sign_in_needed`].
pub(crate) fn sign_in_launch(conn: &Connection, output: &str) -> Result<LaunchCommand, String> {
    let login = login_of(conn, output).ok_or("This connection does not ask to sign in")?;
    Ok(LaunchCommand {
        title: login.command_line(),
        program: program(login.program()),
        args: login.args().to_vec(),
        env: tool_path(),
        history_entry: None,
        supports_ssh_askpass: false,
        vault_context: None,
        jump_context: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conn_detail::{get_connection_detail_with_cm, save_connection_detail_with_cm};
    use crate::e2e_crud_tests::TempConfigDir;
    use crate::inventory::resolve_connection_launch_with_cm;
    use serde_json::json;

    #[test]
    fn a_command_reaches_the_shell_of_windows_as_it_was_typed() {
        let var = |name: &str| name.eq_ignore_ascii_case("user").then(|| "ada".to_string());
        for (typed, line) in [
            ("cmd /c echo ciao", "cmd /c echo ciao"),
            (
                r#""C:\My Tools\x.exe" "a  b" | more"#,
                r#""C:\My Tools\x.exe" "a  b" | more"#,
            ),
            ("echo %USER%@%user%", "echo ada@ada"),
            ("echo 50% of %GONE% %USER%", "echo 50% of %GONE% ada"),
            ("echo 100%% %", "echo 100%% %"),
        ] {
            let (tokens, env) = windows_shell(typed, var);
            assert_eq!(tokens, ["cmd", "/D", "/C", "%NOOK_COMMAND%"]);
            assert_eq!(env["NOOK_COMMAND"], line);
            let shown = readable_args(&tokens[1..].join(" "), &env);
            assert_eq!(shown, format!("/D /C {line}"));
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_runs_a_command_with_quotes_and_pipes() {
        let typed = r#"echo "one  two" | findstr one && "%ComSpec%" /D /C echo %OS%"#;
        let (tokens, env) = windows_shell(typed, |name| std::env::var(name).ok());
        let out = std::process::Command::new(&tokens[0])
            .args(&tokens[1..])
            .envs(env)
            .output()
            .expect("cmd");
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(
            text.contains("one  two") && text.contains("Windows_NT"),
            "{text}"
        );
    }

    fn saved(protocol: &str, target: &str, cloud: CloudDto) -> Result<Vec<String>, String> {
        let tmp = TempConfigDir::new("cloud");
        let config = new_config(protocol, target).expect("cloud");
        let blank = ProtocolConfig::ZeroTrust(config);
        let mut conn = Connection::new("C".into(), target.into(), 0, blank);
        conn.username = Some("ada".into());
        tmp.cm.save_connections(&[conn.clone()]).expect("save");
        let id = conn.id.to_string();
        let mut detail = get_connection_detail_with_cm(&tmp.cm, &id)?;
        assert_eq!(detail.protocol, protocol);
        detail.cloud = cloud.clone();
        save_connection_detail_with_cm(&tmp.cm, detail)?;
        let again = get_connection_detail_with_cm(&tmp.cm, &id)?;
        assert_eq!(again.cloud, cloud);
        let launch = resolve_connection_launch_with_cm(&tmp.cm, &id)?;
        Ok(std::iter::once(launch.program).chain(launch.args).collect())
    }

    #[test]
    fn each_cloud_runs_its_tool() {
        let aws = CloudDto {
            region: "eu-south-1".into(),
            profile: "work".into(),
            ..CloudDto::default()
        };
        assert_eq!(
            saved("aws_ssm", "i-0abc", aws).expect("aws").join(" "),
            "aws ssm start-session --target i-0abc --profile work --region eu-south-1"
        );
        let gcp = CloudDto {
            zone: "europe-west8-a".into(),
            ..CloudDto::default()
        };
        assert_eq!(
            saved("gcp_iap", "vm", gcp).expect("gcp").join(" "),
            format!(
                "{} compute ssh ada@vm --zone europe-west8-a --tunnel-through-iap",
                program("gcloud")
            )
        );
        let azure = CloudDto {
            resource_group: "rg".into(),
            bastion_name: "b".into(),
            auth: AzureBastionAuth::SshKey,
            ssh_key: "/k".into(),
            ..CloudDto::default()
        };
        assert_eq!(
            saved("azure_bastion", "/subscriptions/x", azure)
                .expect("azure")
                .join(" "),
            format!(
                "{} network bastion ssh --name b --resource-group rg --target-resource-id \
                 /subscriptions/x --auth-type ssh-key --username ada --ssh-key /k",
                program("az")
            )
        );
    }

    #[test]
    fn a_missing_or_odd_value_is_refused() {
        let missing = saved("gcp_iap", "vm", CloudDto::default()).expect_err("zone");
        assert!(missing.contains("Zone"));
        for bad in ["--ssh-flag=x", "a & calc", "a\nb"] {
            let cloud = CloudDto {
                zone: bad.into(),
                ..CloudDto::default()
            };
            assert!(saved("gcp_iap", "vm", cloud).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_fields_of_every_provider_are_checked() {
        let providers = [
            json!({"provider_type": "azure_ssh", "vm_name": "vm", "resource_group": "rg"}),
            json!({"provider_type": "oci_bastion", "bastion_id": "b", "target_resource_id": "t",
                "target_private_ip": "192.0.2.1", "ssh_public_key_file": "/k.pub"}),
            json!({"provider_type": "cloudflare_access", "hostname": "h", "username": "ada"}),
            json!({"provider_type": "teleport", "host": "h", "username": "ada", "cluster": "c"}),
            json!({"provider_type": "tailscale_ssh", "host": "h", "username": "ada"}),
            json!({"provider_type": "boundary", "target": "t", "addr": "https://b.example.com"}),
            json!({"provider_type": "hoop_dev", "connection_name": "c",
                "gateway_url": "https://h.example.com", "grpc_url": "h.example.com:8443"}),
        ];
        let open = |provider: &serde_json::Value| {
            let config = ZeroTrustConfig {
                provider_config: serde_json::from_value(provider.clone()).expect("provider"),
                ..ZeroTrustConfig::default()
            };
            let config = ProtocolConfig::ZeroTrust(config);
            command(&Connection::new("C".into(), "h".into(), 0, config), None)
        };
        for provider in providers {
            open(&provider).expect("valid");
            for name in provider.as_object().expect("fields").keys() {
                if name == "provider_type" {
                    continue;
                }
                for bad in ["--config=x", "a & calc", "a\nb"] {
                    let mut odd = provider.clone();
                    odd[name] = json!(bad);
                    assert!(open(&odd).is_err(), "{provider} {name} {bad}");
                }
            }
        }
    }

    #[test]
    fn a_user_that_a_script_would_run_is_refused() {
        let mut config = new_config("gcp_iap", "vm").expect("gcp");
        let cloud = CloudDto {
            zone: "z".into(),
            ..CloudDto::default()
        };
        cloud.apply(&mut config);
        let config = ProtocolConfig::ZeroTrust(config);
        let conn = Connection::new("C".into(), "vm".into(), 0, config);
        assert!(command(&conn, Some("ada".into())).is_ok());
        assert!(command(&conn, Some("x&calc".into())).is_err());
        assert!(command(&conn, Some("--flag".into())).is_err());
    }

    #[test]
    fn the_target_follows_a_change_of_protocol_and_an_invalid_one_can_be_corrected() {
        let tmp = TempConfigDir::new("cloud-change");
        let mut conn = Connection::new_ssh("C".into(), "h1".into(), 22);
        tmp.cm.save_connections(&[conn.clone()]).expect("save");
        let id = conn.id.to_string();
        let mut detail = get_connection_detail_with_cm(&tmp.cm, &id).expect("detail");
        detail.protocol = "aws_ssm".into();
        detail.host = "i-9".into();
        save_connection_detail_with_cm(&tmp.cm, detail).expect("change");
        let changed = tmp.cm.load_connections().expect("load").remove(0);
        assert_eq!(changed.host, "i-9");

        conn = changed;
        if let ProtocolConfig::ZeroTrust(zt) = &mut conn.protocol_config {
            *crate::conn_detail::zero_trust_target(&mut zt.provider_config) = "bad|x".into();
        }
        tmp.cm.save_connections(&[conn]).expect("save");
        let mut detail = get_connection_detail_with_cm(&tmp.cm, &id).expect("detail");
        assert!(save_connection_detail_with_cm(&tmp.cm, detail.clone()).is_err());
        detail.host = "i-fixed".into();
        save_connection_detail_with_cm(&tmp.cm, detail).expect("corrected");
    }

    #[test]
    fn a_range_of_copies_opens_each_machine() {
        use crate::inventory::duplicate_connection_range_with_cm;
        let tmp = TempConfigDir::new("cloud-range");
        let config = ProtocolConfig::ZeroTrust(new_config("aws_ssm", "i-0").expect("aws"));
        let conn = Connection::new("C".into(), "i-0".into(), 0, config);
        tmp.cm
            .save_connections(std::slice::from_ref(&conn))
            .expect("save");
        let id = conn.id.to_string();
        duplicate_connection_range_with_cm(&tmp.cm, &id, "n-{n}", "i-{n}", 1, 2).expect("copies");
        for copy in tmp.cm.load_connections().expect("load").iter().skip(1) {
            let line = command(copy, None).expect("command").join(" ");
            assert!(line.contains(&format!("--target {}", copy.host)), "{line}");
        }
        let odd = duplicate_connection_range_with_cm(&tmp.cm, &id, "n-{n}", "i&{n}", 1, 2);
        assert!(odd.is_err());
    }

    #[test]
    fn an_expired_sign_in_can_be_done_again() {
        let mut config = new_config("aws_ssm", "i-0abc").expect("aws");
        let cloud = CloudDto {
            profile: "work".into(),
            ..CloudDto::default()
        };
        cloud.apply(&mut config);
        let conn = Connection::new(
            "C".into(),
            "i-0abc".into(),
            0,
            ProtocolConfig::ZeroTrust(config),
        );
        let output = "The SSO session has expired. Run aws sso login";
        let launch = sign_in_launch(&conn, output).expect("launch");
        assert_eq!(launch.program, "aws");
        assert_eq!(launch.args, ["sso", "login", "--profile", "work"]);
        assert!(sign_in_needed(&conn, "logout").is_none());
    }
}
