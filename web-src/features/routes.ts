import { $, guard, setView } from "../core/dom";
import { navigate, onRoute, parse } from "../core/router";
import { notify, state } from "../core/store";
import { closeAdmin, openAdmin } from "./admin";
import { loadLog } from "./console";
import { releaseAll } from "./control";
import { setTab } from "./detail";
import { setInventoryActive } from "./inventory";
import { setLiveActive } from "./live";

/** Makes the screen match the address. Called after login and on every navigation. */
export function applyRoute() {
  if ($("app").hidden) return; // not logged in
  const route = parse();

  if (route.page === "login") return navigate("/", true);

  if (route.page === "bot") {
    if (!state.bots.some((b) => b.id === route.id)) return navigate("/", true);
    if (state.selected !== route.id) {
      state.selected = route.id;
      notify();
      void guard(loadLog(route.id));
    }
    closeAdmin();
    setView("detail");
    setTab(route.tab);
    return;
  }

  if (state.selected !== null) {
    state.selected = null;
    notify();
  }
  setView("list");
  setLiveActive(false);
  setInventoryActive(false);
  releaseAll();

  if (route.page === "users") {
    if (!state.me?.isAdmin) return navigate("/", true);
    void guard(openAdmin());
  } else {
    closeAdmin();
  }
}

export function initRoutes() {
  onRoute(applyRoute);
}
