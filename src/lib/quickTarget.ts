/** `user@host:port` for Quick Connect, with an IPv6 address in brackets. */
export function quickTarget(host: string, port: number | null, username?: string | null): string {
  const isBareIpv6 = !host.startsWith("[") && host.split(":").length > 2;
  const name = isBareIpv6 ? `[${host}]` : host;
  const hasPort = /^(\[[^\]]*\]|[^:]*):\d+$/.test(name);
  const address = port === null || hasPort ? name : `${name}:${port}`;
  return username ? `${username}@${address}` : address;
}

/** Whether the host, with a user and a port if it has them, is one that can be opened. */
export function isQuickHost(text: string): boolean {
  const host = text.trim().replace(/^.*@/, "");
  const colons = host.split(":").length - 1;
  if (!host.startsWith("[") && colons !== 1) return colons === 0 || /^[0-9a-f:.]+(%\w+)?$/i.test(host);
  const port = /^(?:\[[^\]]+\]|[^:]+)(?::(\d{1,5}))?$/.exec(host);
  if (!port) return false;
  return port[1] === undefined || (Number(port[1]) >= 1 && Number(port[1]) <= 65535);
}
