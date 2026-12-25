<script lang="ts">
  import ManagedNote from "../ManagedNote.svelte";
  import { pickDirectory, pickImportFile } from "../../lib/api";
  import { tr } from "../../lib/i18n.svelte";
  import { store } from "../../lib/stores.svelte";
  import type { ConnectionDetailDto } from "../../lib/types";
  import ToggleSwitch from "../settings/ToggleSwitch.svelte";

  let { draft = $bindable() }: { draft: ConnectionDetailDto } = $props();

  async function browse(field: "ca_cert" | "shared_folder"): Promise<void> {
    try {
      const path =
        field === "ca_cert"
          ? await pickImportFile(tr("Choose the CA certificate"), ["pem", "crt", "cer"])
          : await pickDirectory(tr("Choose the folder to share"));
      if (path) draft.spice[field] = path;
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }
</script>

<div class="cm-card">
  <div class="cm-card-title">{tr("Encryption")}</div>

  <div class="cm-row">
    <div class="cm-meta">
      <strong>{tr("Use TLS")}</strong>
      <span>{tr("The port of the connection is then the TLS port of the server")}</span>
    </div>
    <ToggleSwitch bind:checked={draft.spice.tls} ariaLabel={tr("Use TLS")} />
  </div>

  {#if draft.spice.tls}
    <div class="cm-row">
      <div class="cm-meta">
        <strong>{tr("CA Certificate")}</strong>
        <span>{tr("A PEM file. Leave empty to trust the authorities of this computer.")}</span>
      </div>
      <input
        class="cm-input"
        aria-label={tr("CA Certificate")}
        placeholder="~/certs/ca.pem"
        spellcheck="false"
        autocapitalize="off"
        bind:value={draft.spice.ca_cert}
      />
      <button type="button" class="cm-btn-sec" onclick={() => void browse("ca_cert")}>{tr("Browse…")}</button>
    </div>
    <div class="cm-row">
      <div class="cm-meta">
        <strong>{tr("Certificate Subject")}</strong>
        <span>{tr("Only when the certificate is not for the host name, as with Proxmox VE")}</span>
      </div>
      <input
        class="cm-input"
        aria-label={tr("Certificate Subject")}
        placeholder="O=Example,CN=vm.example.com"
        spellcheck="false"
        autocapitalize="off"
        disabled={draft.spice.skip_cert_verify}
        bind:value={draft.spice.host_subject}
      />
    </div>
    <div class="cm-row">
      <div class="cm-meta">
        <strong>{tr("Do Not Check the Subject")}</strong>
        <span>{tr("Less safe. The viewer can still refuse a certificate it does not trust: choose its CA certificate instead.")}</span>
        <ManagedNote when={!store.settings.policy.ignoring_certificates} />
      </div>
      <ToggleSwitch bind:checked={draft.spice.skip_cert_verify} disabled={!store.settings.policy.ignoring_certificates} ariaLabel={tr("Do Not Check the Subject")} />
    </div>
  {/if}
</div>

<div class="cm-card">
  <div class="cm-card-title">{tr("{label} Options", { label: "SPICE" })}</div>

  {#if draft.spice.through_ssh}
    <div class="cm-row">
      <div class="cm-meta">
        <strong>{tr("Go Through an SSH Server")}</strong>
        <span>{tr("Set by an import. Nook cannot do this for SPICE: turn it off to connect directly.")}</span>
      </div>
      <ToggleSwitch bind:checked={draft.spice.through_ssh} ariaLabel={tr("Go Through an SSH Server")} />
    </div>
  {/if}
  <div class="cm-row">
    <div class="cm-meta">
      <strong>{tr("Proxy")}</strong>
      <span>{tr("Address of an HTTP proxy that leads to the server")}</span>
    </div>
    <input
      class="cm-input"
      aria-label={tr("Proxy")}
      placeholder="http://proxy.example.com:3128"
      spellcheck="false"
      autocapitalize="off"
      bind:value={draft.spice.proxy}
    />
  </div>
  <div class="cm-row">
    <div class="cm-meta">
      <strong>{tr("Unix Socket")}</strong>
      <span>{tr("For a virtual machine of this computer, instead of the host and the port")}</span>
    </div>
    <input
      class="cm-input"
      aria-label={tr("Unix Socket")}
      placeholder="/run/libvirt/qemu/vm-spice.sock"
      spellcheck="false"
      autocapitalize="off"
      bind:value={draft.spice.unix_socket}
    />
  </div>
  <div class="cm-row">
    <div class="cm-meta">
      <strong>{tr("Shared Folder")}</strong>
      <span>{tr("The remote computer can read, change and delete the files in it. It needs the SPICE WebDAV service.")}</span>
    </div>
    <input
      class="cm-input"
      aria-label={tr("Shared Folder")}
      placeholder={tr("Folder")}
      spellcheck="false"
      autocapitalize="off"
      bind:value={draft.spice.shared_folder}
    />
    <button type="button" class="cm-btn-sec" onclick={() => void browse("shared_folder")}>{tr("Browse…")}</button>
  </div>
  <div class="cm-row">
    <div class="cm-meta">
      <strong>{tr("Redirect USB Devices")}</strong>
      <span>{tr("Devices plugged in during the session go to the remote computer, except keyboards and mice")}</span>
    </div>
    <ToggleSwitch bind:checked={draft.spice.usb_redirection} ariaLabel={tr("Redirect USB Devices")} />
  </div>
  <div class="cm-row">
    <div class="cm-meta">
      <strong>{tr("Image Compression")}</strong>
      <span>{tr("What the viewer asks the server for")}</span>
    </div>
    <select class="cm-select" aria-label={tr("Image Compression")} bind:value={draft.spice.compression}>
      <option value="auto">{tr("Automatic")}</option>
      <option value="off">{tr("Off")}</option>
      <option value="glz">GLZ</option>
      <option value="lz">LZ</option>
      <option value="quic">QUIC</option>
    </select>
  </div>
  <div class="cm-row">
    <div class="cm-meta">
      <span>{tr("The desktop opens in remote-viewer, a program of the virt-viewer package. It shares the clipboard when the remote computer has the SPICE agent.")}</span>
    </div>
  </div>
</div>
