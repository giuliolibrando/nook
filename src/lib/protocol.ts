/** The name of a protocol as shown in badges and lists. */
export function protocolLabel(protocol: string): string {
  const name = protocol.toLowerCase();
  // Custom commands are stored as a generic Zero Trust provider.
  return name === "zerotrust" ? "CUSTOM" : name.toUpperCase();
}
