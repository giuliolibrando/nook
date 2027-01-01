import { tr } from "./i18n.svelte";
import type { DiagnosisFinding } from "./types";

/** What was found, and what to do about it. */
export function explainFinding({ code, subject, value }: DiagnosisFinding): { text: string; advice?: string } {
  switch (code) {
    case "task_not_run":
      return {
        text: tr("This connection runs a command before it connects, which was not run now"),
        advice: tr("If it opens a VPN or a tunnel, open that first and diagnose again."),
      };
    case "no_host":
      return { text: tr("The connection has no address"), advice: tr("Edit the connection and enter its host.") };
    case "cannot_start":
      return { text: tr("The connection cannot be started as it is set up") };
    case "program_found":
      return { text: tr("{subject} is installed", { subject }) };
    case "program_missing":
      return { text: tr("{subject} was not found on this computer", { subject }), advice: tr("Install it, then try again.") };
    case "through_jump_host":
      return { text: tr("It goes through the jump host {subject}", { subject }) };
    case "through_gateway":
      return { text: tr("It goes through the gateway {subject}", { subject }) };
    case "own_route":
      return { text: tr("A command of your SSH configuration reaches the server, so its address was not checked") };
    case "key_found":
      return { text: tr("The key {subject} is there", { subject }) };
    case "key_missing":
      return { text: tr("The key {subject} does not exist", { subject }), advice: tr("Choose another key in the connection or in its group.") };
    case "key_unreadable":
      return { text: tr("The key {subject} cannot be read", { subject }) };
    case "key_open_to_others":
      return {
        text: tr("Other users of this computer can read the key {subject}, so ssh refuses it", { subject }),
        advice: tr("Make it readable only by you: chmod 600 {subject}", { subject }),
      };
    case "agent_keys":
      return { text: tr("Keys in the SSH agent: {value}", { value }) };
    case "agent_empty":
      return { text: tr("The SSH agent has no keys"), advice: tr("Add one in Settings → Secrets & SSH Agent.") };
    case "agent_off":
      return { text: tr("The SSH agent is not running"), advice: tr("Start it in Settings → Secrets & SSH Agent.") };
    case "password_saved":
      return { text: tr("There is a saved password") };
    case "password_asked":
      return { text: tr("No password is saved") };
    case "password_not_found":
      return {
        text: tr("The vault has no password for this connection, or it is locked"),
        advice: tr("Unlock the vault, or edit the connection and enter the password."),
      };
    case "vault_failed":
      return { text: tr("The vault did not answer") };
    case "name_resolved":
      return { text: tr("{subject} is {value}", { subject, value }) };
    case "name_unknown":
      return {
        text: tr("The name {subject} is not known", { subject }),
        advice: tr("Check how it is written, and whether it needs a VPN or another DNS server."),
      };
    case "vault_silent":
      return {
        text: tr("The vault with the password does not answer"),
        advice: tr("Its server may be off, or need a VPN. Unlock the vault, then diagnose again."),
      };
    case "ssh_config_silent":
      return {
        text: tr("ssh does not finish reading its configuration"),
        advice: tr("A command in the SSH configuration may be waiting for something."),
      };
    case "port_open":
      return { text: tr("{subject} answers in {value} ms", { subject, value }) };
    case "port_refused":
      return {
        text: tr("{subject} refuses the connection", { subject }),
        advice: tr("The computer is on, but nothing listens on that port. Check the port, and that the service is running."),
      };
    case "port_silent":
      return {
        text: tr("{subject} does not answer", { subject }),
        advice: tr("The computer may be off, or a firewall or a missing VPN is in the way."),
      };
    case "port_unreachable":
      return { text: tr("{subject} cannot be reached", { subject }), advice: tr("Check the network of this computer, and the VPN if it needs one.") };
    case "host_key_known":
      return { text: tr("The key of {subject} is the known one", { subject }) };
    case "host_key_new":
      return {
        text: tr("The key of {subject} is not accepted yet: {value}", { subject, value }),
        advice: tr("Connect once and accept it, then diagnose again."),
      };
    case "host_key_changed":
      return {
        text: tr("The key of {subject} is not the one you accepted", { subject }),
        advice: tr("The server may have been reinstalled, or something pretends to be it. Ask who runs it before you go on."),
      };
    case "host_key_revoked":
      return { text: tr("The key of {subject} is revoked", { subject }), advice: tr("Do not connect: ask who runs the server.") };
    case "host_key_unverified":
      return { text: tr("The key of {subject} cannot be read without you", { subject }), advice: tr("A jump host may ask for a password. Connect to see what it asks.") };
    case "host_key_unreadable":
      return { text: tr("The key of the server cannot be read") };
    case "server_silent":
      return { text: tr("{subject} does not talk SSH, or closes the connection at once", { subject }), advice: tr("Check that the port is the one of SSH.") };
    case "login_worked":
      return { text: tr("The login works") };
    case "login_wants_typing":
      return { text: tr("The server asks for a password, which you type when you connect") };
    case "login_refused":
      return {
        text: tr("The server refuses the login"),
        advice: tr("Check the username, the password and the key. A key with a passphrase has to be in the SSH agent for this check."),
      };
    case "login_silent":
      return { text: tr("The login does not end"), advice: tr("The server may be overloaded, or wait for something from you.") };
    case "login_failed":
      return { text: tr("The login failed") };
    case "rest_not_checked":
      return { text: tr("Nook checks no more than this for this kind of connection") };
    default:
      return { text: code };
  }
}
