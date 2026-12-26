import type { AutomaticCommand } from "./cloudSync.svelte";
import { tr } from "./i18n.svelte";
import type { ImportedCommands } from "./types";
import { visibleText } from "./visibleText";

/** When and where a command that nobody types runs. */
export function whenText(when: AutomaticCommand["when"]): string {
  switch (when) {
    case "before_connect":
      return tr("On this computer, before connecting");
    case "after_disconnect":
      return tr("On this computer, after disconnecting");
    case "password":
      return tr("On this computer, to get the password");
    case "folder":
      return tr("On this computer, to fill the folder");
    case "connect":
      return tr("On this computer, as part of the connection");
    case "share":
      return tr("Parts of this computer opened to the server");
    case "login":
      return tr("On the server, after login");
    case "variables":
      return tr("Variables of the commands above");
    case "log":
      return tr("Where the log of its sessions is written");
    case "host":
      return tr("Where its saved password will be sent");
    case "script":
      return tr("The new content of the script");
    case "terminal":
      return tr("On this computer, when a local terminal opens");
    case "vault":
      return tr("The server of this password vault");
    case "reply":
      return tr("Typed as an automatic reply");
  }
}

/** The commands of several connections, as text for a question to the user. */
export function commandsText(items: ImportedCommands[]): string {
  const lines = items.map((item) =>
    [visibleText(item.name), ...item.commands.map((c) => `  ${whenText(c.when)}:\n    ${visibleText(c.command)}`)].join("\n"),
  );
  return lines.join("\n\n");
}
