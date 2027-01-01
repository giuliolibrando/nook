/** How long a page may take to draw something. The lock and the app are both there well before. */
const EMPTY_MS = 10_000;
const TRIED = "nook:reloaded-empty";

interface Page {
  isEmpty: () => boolean;
  reload: () => void;
  storage: Pick<Storage, "getItem" | "setItem" | "removeItem">;
}

const thisPage: Page = {
  isEmpty: () => !document.getElementById("app")?.childElementCount,
  reload: () => location.reload(),
  storage: sessionStorage,
};

/** Loads a page that drew nothing once more, and only once: what fails twice fails each time. */
export function reloadEmpty(page = thisPage): void {
  if (!page.isEmpty()) {
    page.storage.removeItem(TRIED);
    return;
  }
  if (page.storage.getItem(TRIED)) return;
  page.storage.setItem(TRIED, "1");
  console.error("The page stayed empty and is loaded again");
  page.reload();
}

export function watchEmpty(): void {
  setTimeout(reloadEmpty, EMPTY_MS);
}
