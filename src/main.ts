import "@fortawesome/fontawesome-free/css/all.min.css";
import "@xterm/xterm/css/xterm.css";
import "./app.css";
import { reloadEmpty, watchEmpty } from "./lib/emptyPage";
import { skipMissingFonts } from "./lib/fonts";
import { startLanguage } from "./lib/i18n.svelte";

skipMissingFonts();
watchEmpty();

// Some texts are translated as soon as their module is read, so the language comes first.
void startLanguage()
  .catch((err) => console.error("The language could not be read", err))
  .then(() => import("./mount"))
  .catch((err) => {
    console.error("The interface could not be loaded", err);
    reloadEmpty();
  });
