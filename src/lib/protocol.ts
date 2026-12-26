import type { AppTab, DesktopProtocol } from "./types";

const SHORT_LABELS: Record<string, string> = {
  // Custom commands are stored as a generic Zero Trust provider.
  zerotrust: "CUSTOM",
  aws_ssm: "AWS",
  azure_bastion: "AZURE",
  gcp_iap: "GCP",
};

/** The name of a protocol as shown in badges and lists. */
export function protocolLabel(protocol: string): string {
  const name = protocol.toLowerCase();
  return SHORT_LABELS[name] ?? name.toUpperCase();
}

/** Whether the machine is reached through the command line tool of a cloud. */
export function isCloudProtocol(protocol: string): boolean {
  return ["aws_ssm", "azure_bastion", "gcp_iap"].includes(protocol.toLowerCase());
}

/** The host of a connection with its port, which a cloud machine does not have. */
export function addressOf(item: { protocol: string; host: string; port: number }): string {
  return isCloudProtocol(item.protocol) ? item.host : `${item.host}:${item.port}`;
}

export function isDesktopProtocol(protocol: string): protocol is DesktopProtocol {
  return ["rdp", "vnc", "spice"].includes(protocol);
}

/** A tab that only runs a proxy, unlike a terminal that also forwards ports. */
export function isProxyTab(tab: AppTab): boolean {
  return tab.launch?.kind === "tool" && tab.launch.toolKind === "browser_tunnel";
}

/** Whether `text` is a list of ports to knock at, such as `7000, 8000/udp`. */
export function isKnockSequence(text: string): boolean {
  const knocks = text.split(/[\s,]+/).filter(Boolean);
  return (
    knocks.length > 0 &&
    knocks.every((knock) => {
      const port = Number(/^(\d{1,5})(\/(tcp|udp))?$/.exec(knock)?.[1]);
      return port > 0 && port <= 65535;
    })
  );
}
