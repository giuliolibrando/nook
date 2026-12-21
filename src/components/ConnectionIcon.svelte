<script lang="ts">
  import { DEFAULT_PROTOCOL_SVG, resolveFaClass } from "../lib/iconCatalog";
  import type { ConnectionDto } from "../lib/types";

  let { conn }: { conn: ConnectionDto } = $props();

  function resolveIcon(c: ConnectionDto): {
    kind: string;
    emoji?: string;
    faClass?: string;
    paths?: string;
  } {
    const rawIcon = c.icon?.trim() ?? "";
    if (rawIcon.length > 0 && /[^\x20-\x7E]/.test(rawIcon)) {
      return { kind: "emoji", emoji: rawIcon };
    }

    // Real Font Awesome icon (e.g. `fa-solid fa-server`, `fa-brands fa-docker`, or `docker`)
    const faClass = resolveFaClass(rawIcon);
    if (faClass) {
      return { kind: "fa", faClass };
    }

    const lowIcon = rawIcon.toLowerCase();
    const tags = c.tags.map((t) => t.toLowerCase());
    const desc = (c.description ?? "").toLowerCase();

    const isVmTag = tags.includes("vm") || tags.includes("qemu");
    const isContainerTag = tags.includes("container") || tags.includes("lxc");
    const isNodeTag = tags.includes("node");

    let resolvedId: string;
    if (
      lowIcon === "vm" ||
      lowIcon === "qemu" ||
      isVmTag ||
      (lowIcon === "computer-symbolic" && c.protocol === "ssh")
    ) {
      resolvedId = "vm";
    } else if (
      lowIcon === "package-x-generic-symbolic" ||
      lowIcon === "container" ||
      lowIcon === "lxc" ||
      isContainerTag
    ) {
      resolvedId = "container";
    } else if (lowIcon === "network-server-symbolic" || lowIcon === "server" || isNodeTag) {
      resolvedId = "server";
    } else if (
      lowIcon === "computer-symbolic" ||
      lowIcon === "video-joined-displays-symbolic" ||
      lowIcon === "preferences-desktop-remote-desktop-symbolic"
    ) {
      resolvedId = "desktop";
    } else if (lowIcon === "web-browser-symbolic") {
      resolvedId = "web";
    } else if (lowIcon === "folder-remote-symbolic") {
      resolvedId = "folder";
    } else if (
      lowIcon === "security-high-symbolic" ||
      lowIcon === "network-vpn-symbolic" ||
      lowIcon === "dialog-password-symbolic"
    ) {
      resolvedId = "shield";
    } else if (lowIcon === "drive-harddisk-symbolic") {
      resolvedId = "disk";
    } else if (lowIcon === "utilities-terminal-symbolic") {
      resolvedId = "terminal";
    } else if (desc.startsWith("virtual machine ")) {
      resolvedId = "vm";
    } else if (desc.startsWith("container ")) {
      resolvedId = "container";
    } else if (c.protocol === "rdp" || c.protocol === "vnc" || c.protocol === "spice") {
      resolvedId = "desktop";
    } else if (c.protocol === "web") {
      resolvedId = "web";
    } else if (c.protocol === "sftp") {
      resolvedId = "folder";
    } else if (c.protocol === "zerotrust") {
      resolvedId = "shield";
    } else if (c.protocol === "kubernetes") {
      resolvedId = "container";
    } else {
      resolvedId = "terminal";
    }

    return {
      kind: resolvedId,
      paths: DEFAULT_PROTOCOL_SVG[resolvedId] ?? DEFAULT_PROTOCOL_SVG.terminal,
    };
  }

  const resolved = $derived(resolveIcon(conn));
</script>

{#if resolved.kind === "emoji"}
  <span class="emoji-icon" data-icon-kind="emoji" aria-hidden="true">{resolved.emoji}</span>
{:else if resolved.kind === "fa" && resolved.faClass}
  <i class={[resolved.faClass, "fa-conn-icon"]} data-icon-kind="fa" aria-hidden="true"></i>
{:else}
  <svg
    viewBox="0 0 16 16"
    width="14"
    height="14"
    fill="none"
    stroke="currentColor"
    stroke-width="1.35"
    data-icon-kind={resolved.kind}
  >
    <!-- eslint-disable-next-line svelte/no-at-html-tags -->
    {@html resolved.paths ?? ""}
  </svg>
{/if}

<style>
  .emoji-icon {
    font-size: 13px;
    line-height: 1;
    width: 14px;
    text-align: center;
    display: inline-block;
  }

  .fa-conn-icon {
    font-size: 12.5px;
    line-height: 1;
    width: 14px;
    text-align: center;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }
</style>
