/** The path of `name` in a folder of a server. */
export function joinRemotePath(dir: string, name: string): string {
  if (dir === "/") return `/${name}`;
  return `${dir.replace(/\/+$/, "")}/${name}`;
}

/** The path of `name` in a folder of this computer, which on Windows has another separator. */
export function joinLocalPath(dir: string, name: string): string {
  if (!/^([A-Za-z]:|\\\\)/.test(dir)) return joinRemotePath(dir, name);
  return `${dir.replace(/[\\/]+$/, "")}\\${name}`;
}
