import type { AppTab, DesktopProtocol } from "./types";

/** The name of a protocol as shown in badges and lists. */
export function protocolLabel(protocol: string): string {
  const name = protocol.toLowerCase();
  // Custom commands are stored as a generic Zero Trust provider.
  return name === "zerotrust" ? "CUSTOM" : name.toUpperCase();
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
