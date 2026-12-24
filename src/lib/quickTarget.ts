/** `user@host:port` for Quick Connect, with an IPv6 address in brackets. */
export function quickTarget(host: string, port: number | null, username?: string | null): string {
  const isBareIpv6 = !host.startsWith("[") && host.split(":").length > 2;
  const name = isBareIpv6 ? `[${host}]` : host;
  const hasPort = /^(\[[^\]]*\]|[^:]*):\d+$/.test(name);
  const address = port === null || hasPort ? name : `${name}:${port}`;
  return username ? `${username}@${address}` : address;
}
