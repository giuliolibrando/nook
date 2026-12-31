export interface TypedAddress {
  host: string;
  port?: number;
  user?: string;
  protocol?: string;
}

const SCHEME = /^(ssh|sftp|mosh|telnet|rdp|vnc|spice):\/\/([^/]+)\/?$/i;

/** The destination and the options of `ssh -p 2222 root@web`, or null when it has other ones. */
function fromCommand(text: string): { place: string; port?: string; user?: string } | null {
  const words = text.split(/\s+/).slice(1);
  let port: string | undefined;
  let user: string | undefined;
  let place = "";
  for (let word = words.shift(); word !== undefined; word = words.shift()) {
    const option = /^-([pl])(.*)$/.exec(word);
    if (option) {
      const value = option[2] || words.shift();
      if (option[1] === "p") port = value;
      else user = value;
    } else if (word.startsWith("-") || place) {
      return null;
    } else {
      place = word;
    }
  }
  return place ? { place, port, user } : null;
}

/**
 * What is typed or pasted as a host, when it says more than that: `root@web:2222`,
 * `ssh://root@web`, `ssh -p 2222 root@web`. Null when it is only a host, or something else.
 */
export function typedAddress(text: string): TypedAddress | null {
  const typed = text.trim();
  const command = /^ssh\s/.test(typed) ? fromCommand(typed) : { place: typed };
  if (!command) return null;
  const url = SCHEME.exec(command.place);
  const place = url ? url[2] : command.place;
  const at = place.lastIndexOf("@");
  const user = at > 0 ? place.slice(0, at) : command.user;
  const address = place.slice(at + 1);
  const isBareIpv6 = !address.startsWith("[") && address.split(":").length > 2;
  const parts = isBareIpv6 ? [address, address] : /^(\[[^\]]+\]|[^:]+)(?::(\d{1,5}))?$/.exec(address);
  if (!parts || /[\s/\\]/.test(address) || /[\s:]/.test(user ?? "")) return null;
  const digits = parts[2] ?? command.port;
  const port = digits === undefined ? undefined : Number(digits);
  if (port !== undefined && !(port >= 1 && port <= 65535)) return null;
  if (typed === address && port === undefined) return null;
  return {
    host: parts[1].replace(/^\[(.*)\]$/, "$1"),
    ...(port !== undefined && { port }),
    ...(user && { user }),
    ...((url || typed !== command.place) && { protocol: (url?.[1] ?? "ssh").toLowerCase() }),
  };
}
