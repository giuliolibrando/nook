<script lang="ts">
  import { NOT_ON_WINDOWS } from "../lib/protocols";
  import { searchable } from "../lib/searchText";
  import { tr } from "../lib/i18n.svelte";
  import { store } from "../lib/stores.svelte";
  import { modalFocus } from "../lib/modalFocus";

  interface ProtocolCard {
    id: string;
    label: string;
    subtitle: string;
    defaultPort: number;
    keywords: string;
  }

  interface ProtocolSection {
    id: string;
    title: string;
    cols: 2 | 3 | 4;
    items: ProtocolCard[];
  }

  const SECTIONS: ProtocolSection[] = [
    {
      id: "secure-shell",
      get title() { return tr("SECURE SHELL"); },
      cols: 3,
      items: [
        {
          id: "ssh",
          label: "SSH",
          get subtitle() { return tr("Secure remote shell"); },
          defaultPort: 22,
          keywords: "ssh secure shell linux unix terminal",
        },
        {
          id: "sftp",
          label: "SFTP",
          get subtitle() { return tr("File transfer"); },
          defaultPort: 22,
          keywords: "sftp file transfer browser upload download",
        },
        {
          id: "mosh",
          label: "MOSH",
          get subtitle() { return tr("Mobile shell"); },
          defaultPort: 22,
          keywords: "mosh mobile shell roaming udp",
        },
      ],
    },
    {
      id: "remote-desktop",
      get title() { return tr("REMOTE DESKTOP & WEB"); },
      cols: 4,
      items: [
        {
          id: "rdp",
          label: "RDP",
          get subtitle() { return tr("Windows desktop"); },
          defaultPort: 3389,
          keywords: "rdp windows remote desktop ironrdp freerdp",
        },
        {
          id: "vnc",
          label: "VNC",
          get subtitle() { return tr("Screen sharing"); },
          defaultPort: 5900,
          keywords: "vnc screen sharing rfb remote desktop",
        },
        {
          id: "spice",
          label: "SPICE",
          get subtitle() { return tr("Virtual machine"); },
          defaultPort: 5900,
          keywords: "spice virtual machine vm qemu kvm libvirt virt-viewer remote desktop",
        },
        {
          id: "web",
          get label() { return tr("Web"); },
          get subtitle() { return tr("Browser URL"); },
          defaultPort: 443,
          keywords: "web browser url http https bookmark ui dashboard",
        },
      ],
    },
    {
      id: "terminal-shell",
      get title() { return tr("TERMINAL & SHELL"); },
      cols: 4,
      items: [
        {
          id: "telnet",
          label: "Telnet",
          get subtitle() { return tr("Unencrypted"); },
          defaultPort: 23,
          keywords: "telnet legacy switch router network",
        },
        {
          id: "winrm",
          label: "WinRM",
          get subtitle() { return tr("Windows PowerShell"); },
          defaultPort: 5985,
          keywords: "winrm windows powershell remote",
        },
        {
          id: "serial",
          get label() { return tr("Serial"); },
          get subtitle() { return tr("Console port"); },
          defaultPort: 0,
          keywords: "serial console port tty usb uart com",
        },
        {
          id: "zerotrust",
          get label() { return tr("Custom Command"); },
          get subtitle() { return tr("Run any CLI tool"); },
          defaultPort: 22,
          keywords: "custom command cli script exec generic",
        },
      ],
    },
    {
      id: "infrastructure",
      get title() { return tr("INFRASTRUCTURE"); },
      cols: 3,
      items: [
        {
          id: "kubernetes",
          label: "Kubernetes",
          get subtitle() { return tr("Cluster & pods"); },
          defaultPort: 6443,
          keywords: "kubernetes k8s kubectl pod container cluster",
        },
        {
          id: "proxmox",
          label: "Proxmox VE",
          get subtitle() { return tr("VMs and containers"); },
          defaultPort: 22,
          keywords: "proxmox pve vm lxc container hypervisor dynamic folder",
        },
        {
          id: "docker",
          label: "Docker",
          get subtitle() { return tr("Containers of a host"); },
          defaultPort: 22,
          keywords: "docker container compose dynamic folder",
        },
        {
          id: "mesh",
          get label() { return tr("Private Network"); },
          subtitle: "Tailscale, NetBird",
          defaultPort: 22,
          keywords: "tailscale headscale netbird vpn mesh wireguard private network devices dynamic folder",
        },
        {
          id: "script",
          get label() { return tr("Dynamic Script"); },
          get subtitle() { return tr("From a command"); },
          defaultPort: 0,
          keywords: "dynamic script folder inventory json command discovery ansible",
        },
      ],
    },
    {
      id: "cloud",
      get title() { return tr("CLOUD"); },
      cols: 3,
      items: [
        {
          id: "aws_ssm",
          label: "AWS Session Manager",
          get subtitle() { return tr("Through the AWS CLI"); },
          defaultPort: 0,
          keywords: "aws amazon ssm systems manager session manager ec2 cloud",
        },
        {
          id: "azure_bastion",
          label: "Azure Bastion",
          get subtitle() { return tr("Through the Azure CLI"); },
          defaultPort: 0,
          keywords: "azure microsoft bastion az vm cloud",
        },
        {
          id: "gcp_iap",
          label: "Google Cloud IAP",
          get subtitle() { return tr("Through the gcloud CLI"); },
          defaultPort: 0,
          keywords: "gcp google cloud iap gcloud compute vm",
        },
      ],
    },
  ];

  let query = $state("");
  let selectedIdx = $state(0);
  let inputEl = $state<HTMLInputElement | null>(null);

  const visibleSections = $derived.by(() => {
    const q = searchable(query.trim());
    const usable = (id: string): boolean => store.platform !== "windows" || !NOT_ON_WINDOWS.includes(id);
    return SECTIONS.map((sec) => ({
      ...sec,
      items: sec.items.filter((item) => usable(item.id)).filter(
        (item) =>
          !q ||
          searchable(item.label).includes(q) ||
          searchable(item.subtitle).includes(q) ||
          item.keywords.includes(q),
      ),
    })).filter((sec) => sec.items.length > 0);
  });

  const flatVisible = $derived(visibleSections.flatMap((s) => s.items));

  const selectedCardId = $derived(flatVisible[selectedIdx]?.id ?? null);

  $effect(() => {
    if (store.newConnectionPickerOpen) {
      query = "";
      selectedIdx = 0;
      requestAnimationFrame(() => inputEl?.focus());
    }
  });

  $effect(() => {
    if (selectedIdx >= flatVisible.length) {
      selectedIdx = Math.max(0, flatVisible.length - 1);
    }
  });

  function close(): void {
    store.newConnectionPickerOpen = false;
  }

  function chooseCard(card: ProtocolCard): void {
    close();
    if (card.id === "proxmox" || card.id === "docker" || card.id === "mesh" || card.id === "script") {
      store.openFolderForm(card.id);
      return;
    }
    store.openConnectionFormWithProtocol(card.id, card.defaultPort);
  }

  function openAdvanced(): void {
    close();
    store.openConnectionFormWithProtocol("ssh", 22);
  }

  function handleKeydown(e: KeyboardEvent): void {
    if (!store.newConnectionPickerOpen) return;
    if (e.key === "Escape") {
      e.preventDefault();
      close();
      return;
    }
    if (flatVisible.length === 0) return;
    // Enter on a button presses that button.
    if (e.key === "Enter" && e.target instanceof HTMLButtonElement) return;

    if (e.key === "ArrowRight" || e.key === "ArrowDown") {
      e.preventDefault();
      selectedIdx = (selectedIdx + 1) % flatVisible.length;
    } else if (e.key === "ArrowLeft" || e.key === "ArrowUp") {
      e.preventDefault();
      selectedIdx = (selectedIdx - 1 + flatVisible.length) % flatVisible.length;
    } else if (e.key === "Enter") {
      e.preventDefault();
      const target = flatVisible[selectedIdx];
      if (target) chooseCard(target);
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

{#if store.newConnectionPickerOpen}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="picker-backdrop" {@attach modalFocus} onclick={close}>
    <div class="picker-modal" onclick={(e) => e.stopPropagation()}>
      <header class="picker-header">
        <div>
          <h2>{tr("New Connection")}</h2>
          <p>{tr("Choose a protocol or integration to get started")}</p>
        </div>
        <button type="button" class="close-btn" aria-label={tr("Close")} onclick={close}>
          <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.6">
            <path d="M4 4l8 8M12 4l-8 8" stroke-linecap="round" />
          </svg>
        </button>
      </header>

      <div class="filter-wrap">
        <svg class="filter-ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.45">
          <circle cx="7.2" cy="7.2" r="4.6" />
          <path d="m10.7 10.7 3 3" stroke-linecap="round" />
        </svg>
        <input
          bind:this={inputEl}
          type="text"
          placeholder={tr("Filter protocols...")}
          bind:value={query}
          aria-label={tr("Filter protocols")}
        />
        {#if query}
          <button
            type="button"
            class="clear-btn"
            aria-label={tr("Clear filter")}
            onclick={() => {
              query = "";
              inputEl?.focus();
            }}
          >
            ×
          </button>
        {/if}
      </div>

      <div class="picker-body">
        {#if visibleSections.length === 0}
          <div class="no-match">{tr("No protocols match \"{query}\"", { query })}</div>
        {:else}
          {#each visibleSections as section (section.id)}
            <div class="proto-section">
              <div class="section-label">{section.title}</div>
              <div class={["card-grid", section.cols === 2 ? "cols-2" : section.cols === 3 ? "cols-3" : "cols-4"]}>
                {#each section.items as card (card.id)}
                  <button
                    type="button"
                    class={["proto-card", selectedCardId === card.id && "selected"]}
                    onmousemove={() => {
                      const idx = flatVisible.findIndex((c) => c.id === card.id);
                      if (idx !== -1) selectedIdx = idx;
                    }}
                    onclick={() => chooseCard(card)}
                  >
                    <span class="card-ico" aria-hidden="true">
                      {#if card.id === "ssh"}
                        <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.4">
                          <rect x="2.2" y="3" width="13.6" height="12" rx="2" />
                          <path d="m5.5 7.2 2.4 2-2.4 2M9.2 11.2h3.2" stroke-linecap="round" stroke-linejoin="round" />
                        </svg>
                      {:else if card.id === "sftp"}
                        <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.4">
                          <path d="M2.5 5.2A1.5 1.5 0 0 1 4 3.7h3.2l1.5 1.7H14a1.5 1.5 0 0 1 1.5 1.5v6.2a1.5 1.5 0 0 1-1.5 1.5H4a1.5 1.5 0 0 1-1.5-1.5V5.2Z" />
                          <path d="M6.8 9.8h4.4M9.5 8.2l1.7 1.6-1.7 1.6" stroke-linecap="round" stroke-linejoin="round" />
                        </svg>
                      {:else if card.id === "mosh"}
                        <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.5">
                          <path d="M4.2 13.5v-2.2M7.4 13.5V9.2M10.6 13.5V6.8M13.8 13.5V4.5" stroke-linecap="round" />
                        </svg>
                      {:else if card.id === "rdp"}
                        <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.4">
                          <rect x="2.2" y="3" width="13.6" height="9.4" rx="1.6" />
                          <path d="M6.2 15h5.6M9 12.4V15" stroke-linecap="round" />
                        </svg>
                      {:else if card.id === "vnc"}
                        <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.4">
                          <rect x="2.2" y="3" width="13.6" height="9.4" rx="1.6" />
                          <rect x="5" y="5.5" width="4.2" height="3.2" rx="0.6" />
                          <path d="M11 7.8h2.2M6.2 15h5.6M9 12.4V15" stroke-linecap="round" />
                        </svg>
                      {:else if card.id === "spice"}
                        <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.4">
                          <rect x="2.2" y="3" width="13.6" height="9.4" rx="1.6" />
                          <path d="m9 5.2 2.4 1.3v2.4L9 10.2 6.6 8.9V6.5L9 5.2Z" stroke-linejoin="round" />
                          <path d="M6.2 15h5.6M9 12.4V15" stroke-linecap="round" />
                        </svg>
                      {:else if card.id === "telnet"}
                        <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.4">
                          <rect x="7" y="2.6" width="4" height="3.2" rx="0.7" />
                          <rect x="2.6" y="12.2" width="4" height="3.2" rx="0.7" />
                          <rect x="11.4" y="12.2" width="4" height="3.2" rx="0.7" />
                          <path d="M9 5.8v3.2M4.6 12.2V9h8.8v3.2" stroke-linecap="round" />
                        </svg>
                      {:else if card.id === "winrm"}
                        <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.4">
                          <rect x="2.2" y="3" width="13.6" height="12" rx="2" />
                          <path d="m5.5 7.4 2.5 1.8-2.5 1.8M9.3 11.2h3.1" stroke-linecap="round" stroke-linejoin="round" />
                        </svg>
                      {:else if card.id === "serial"}
                        <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.4">
                          <rect x="5" y="3.2" width="8" height="11.6" rx="1.6" />
                          <path d="M7.5 6.8h3M7.5 9.6h3M9 14.8v1.2M9 2v1.2" stroke-linecap="round" />
                        </svg>
                      {:else if card.id === "zerotrust"}
                        <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.4">
                          <circle cx="7.2" cy="7.4" r="2.2" />
                          <path d="M7.2 3.8v1.1M7.2 9.9V11M3.6 7.4h1.1M9.7 7.4h1.1" stroke-linecap="round" />
                          <circle cx="12.4" cy="11.8" r="1.9" />
                          <path d="M12.4 8.9v.9M12.4 13.8v.9M9.6 11.8h.9M14.3 11.8h.9" stroke-linecap="round" />
                        </svg>
                      {:else if card.id === "kubernetes"}
                        <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.4">
                          <polygon points="9,2.2 14.8,5.5 14.8,12.5 9,15.8 3.2,12.5 3.2,5.5" stroke-linejoin="round" />
                          <circle cx="9" cy="9" r="2.1" />
                          <path d="M9 2.2v4.7M14.8 5.5l-4 2.3M14.8 12.5l-4-2.3M9 15.8v-4.7M3.2 12.5l4-2.3M3.2 5.5l4 2.3" />
                        </svg>
                      {:else if card.id === "web"}
                        <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.4">
                          <circle cx="9" cy="9" r="6.2" />
                          <path d="M2.8 9h12.4M9 2.8a9 9 0 0 1 0 12.4M9 2.8a9 9 0 0 0 0 12.4" />
                        </svg>
                      {:else if card.id === "docker"}
                        <i class="fa-brands fa-docker"></i>
                      {:else if card.id === "mesh"}
                        <i class="fa-solid fa-network-wired"></i>
                      {:else if card.id === "aws_ssm"}
                        <i class="fa-brands fa-aws"></i>
                      {:else if card.id === "azure_bastion"}
                        <i class="fa-brands fa-microsoft"></i>
                      {:else if card.id === "gcp_iap"}
                        <i class="fa-brands fa-google"></i>
                      {:else if card.id === "script"}
                        <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round">
                          <path d="M4.2 2.8h6.6l3 3v9.4H4.2V2.8Z" />
                          <path d="M7.6 8 6 9.8l1.6 1.8M10.4 8l1.6 1.8-1.6 1.8" />
                        </svg>
                      {:else}
                        <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.5">
                          <path d="M4.2 5.2 9 9l4.8-3.8M4.2 12.8 9 9l4.8 3.8" stroke-linecap="round" stroke-linejoin="round" />
                        </svg>
                      {/if}
                    </span>

                    <strong class="card-title">{card.label}</strong>
                    <span class="card-sub">{card.subtitle}</span>
                  </button>
                {/each}
              </div>
            </div>
          {/each}
        {/if}
      </div>

      <footer class="picker-footer">
        <button type="button" class="adv-btn" onclick={openAdvanced}>
          <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.4">
            <path d="M2.5 5h11M2.5 11h11" stroke-linecap="round" />
            <circle cx="6" cy="5" r="1.5" fill="var(--bg-surface)" />
            <circle cx="10.5" cy="11" r="1.5" fill="var(--bg-surface)" />
          </svg>
          {tr("Advanced…")}
        </button>

        <span class="footer-hint">{tr("↑↓ navigate · ↵ select · Esc to close")}</span>
      </footer>
    </div>
  </div>
{/if}

<style>
  .picker-backdrop {
    position: fixed;
    inset: 0;
    z-index: 120;
    background: rgba(0, 0, 0, 0.62);
    backdrop-filter: blur(4px);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 20px;
  }

  .picker-modal {
    width: 100%;
    max-width: 672px;
    max-height: min(90vh, 720px);
    border-radius: 13px;
    background: var(--bg-sidebar);
    border: 1px solid var(--border-strong);
    box-shadow:
      0 26px 70px rgba(0, 0, 0, 0.7),
      0 2px 10px rgba(0, 0, 0, 0.4);
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .picker-header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
    padding: 18px 20px 12px;
  }

  .picker-header h2 {
    margin: 0;
    font-size: 17px;
    font-weight: 600;
    letter-spacing: -0.015em;
    color: var(--text-primary);
  }

  .picker-header p {
    margin: 3px 0 0;
    font-size: 12.5px;
    color: var(--text-muted);
  }

  .close-btn {
    width: 28px;
    height: 28px;
    border-radius: 50%;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
    transition: background-color 120ms ease, color 120ms ease;
    flex-shrink: 0;
  }

  .close-btn:hover {
    background: var(--bg-active-row);
    color: var(--text-primary);
  }

  .filter-wrap {
    position: relative;
    margin: 0 20px 14px;
    display: flex;
    align-items: center;
  }

  .filter-ico {
    position: absolute;
    left: 11px;
    width: 14px;
    height: 14px;
    color: var(--text-muted);
    pointer-events: none;
  }

  .filter-wrap input {
    width: 100%;
    height: 34px;
    padding: 0 30px 0 33px;
    border-radius: 8px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 13px;
    outline: none;
    transition: border-color 120ms ease;
  }

  .filter-wrap input::placeholder {
    color: var(--text-muted);
  }

  .filter-wrap input:focus {
    border-color: var(--accent-blue);
  }

  .clear-btn {
    position: absolute;
    right: 8px;
    width: 18px;
    height: 18px;
    border-radius: 4px;
    color: var(--text-muted);
    font-size: 14px;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .clear-btn:hover {
    color: var(--text-primary);
    background: var(--bg-hover);
  }

  .picker-body {
    flex: 1;
    overflow-y: auto;
    padding: 6px 20px 16px;
    border-top: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .proto-section {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .section-label {
    font-size: 10.5px;
    font-weight: 600;
    letter-spacing: 0.06em;
    color: var(--text-muted);
  }

  .card-grid {
    display: grid;
    gap: 9px;
  }

  .card-grid.cols-2 {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }

  .card-grid.cols-3 {
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }

  .card-grid.cols-4 {
    grid-template-columns: repeat(4, minmax(0, 1fr));
  }

  .proto-card {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    text-align: left;
    padding: 12px 13px;
    border-radius: 9px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    transition:
      background-color 120ms ease,
      border-color 120ms ease,
      box-shadow 120ms ease;
    min-width: 0;
  }

  .proto-card:hover,
  .proto-card.selected {
    background: var(--bg-elevated);
    border-color: rgba(130, 152, 240, 0.65);
    box-shadow: 0 0 0 1px rgba(47, 109, 246, 0.25);
  }

  .card-ico {
    width: 18px;
    height: 18px;
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
    margin-bottom: 10px;
  }

  .proto-card.selected .card-ico,
  .proto-card:hover .card-ico {
    color: var(--text-primary);
  }

  .card-ico i {
    font-size: 17px;
  }

  .card-ico svg {
    width: 18px;
    height: 18px;
  }

  .card-title {
    display: block;
    font-size: 13px;
    font-weight: 600;
    color: var(--text-primary);
    line-height: 1.25;
    width: 100%;
    overflow-wrap: anywhere;
    hyphens: auto;
  }

  .card-sub {
    display: block;
    font-size: 11.5px;
    color: var(--text-muted);
    margin-top: 2px;
    width: 100%;
    line-height: 1.3;
    overflow-wrap: anywhere;
    hyphens: auto;
  }

  .no-match {
    padding: 36px 16px;
    text-align: center;
    font-size: 13px;
    color: var(--text-muted);
  }

  .picker-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 11px 20px;
    border-top: 1px solid var(--border-subtle);
    background: var(--bg-chrome);
  }

  .adv-btn {
    height: 30px;
    padding: 0 12px;
    border-radius: 7px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 7px;
    transition: background-color 120ms ease;
  }

  .adv-btn:hover {
    background: var(--bg-elevated);
  }

  .footer-hint {
    font-size: 11.5px;
    color: var(--text-muted);
  }
</style>
