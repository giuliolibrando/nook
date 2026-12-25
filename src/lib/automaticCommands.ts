import type { AutomaticCommand } from "./cloudSync.svelte";
import { tr } from "./i18n.svelte";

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
    case "reply":
      return tr("Typed as an automatic reply");
  }
}
