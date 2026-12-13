export const TABS = ["console", "players", "control", "inventory", "settings"] as const;

export type Route =
  | { page: "login" }
  | { page: "list" }
  | { page: "users" }
  | { page: "bot"; id: string; tab: string };

const listeners = new Set<() => void>();
export const onRoute = (fn: () => void) => void listeners.add(fn);
const emit = () => listeners.forEach((fn) => fn());

/** /  /users  /login  /bots/:id  /bots/:id/:tab */
export function parse(path = location.pathname): Route {
  const parts = path.split("/").filter(Boolean).map(decodeURIComponent);
  if (parts[0] === "bots" && parts[1]) {
    const tab = TABS.includes(parts[2] as (typeof TABS)[number]) ? parts[2]! : "console";
    return { page: "bot", id: parts[1], tab };
  }
  if (parts[0] === "users") return { page: "users" };
  if (parts[0] === "login") return { page: "login" };
  return { page: "list" };
}

export function navigate(path: string, replace = false) {
  if (path !== location.pathname) history[replace ? "replaceState" : "pushState"](null, "", path);
  emit();
}

window.addEventListener("popstate", emit);
