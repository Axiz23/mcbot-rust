import { $, guard, setView, toast } from "./core/dom";
import { loadBots, loadMe, setUnauthorizedHandler } from "./core/api";
import { hydrateIcons } from "./core/icons";
import { initPasswordToggles } from "./core/widgets";
import { connect, disconnect, onEvent } from "./core/socket";
import { state } from "./core/store";
import { initAdmin } from "./features/admin";
import { initAuth, logout, showLogin } from "./features/auth";
import { initBots } from "./features/bots";
import { appendLine, initConsole } from "./features/console";
import { initControl } from "./features/control";
import { initDetail } from "./features/detail";
import { initInventory, inventoryChanged } from "./features/inventory";
import { initLive, showFrame } from "./features/live";
import { initPlayers } from "./features/players";
import { applyRoute, initRoutes } from "./features/routes";
import { initSettings } from "./features/settings";
import { initToken } from "./features/token";

let timer: ReturnType<typeof setInterval> | undefined;

function stop() {
  clearInterval(timer);
  disconnect();
}

async function start() {
  $("login").hidden = true;
  $("app").hidden = false;
  setView("list");
  try {
    await loadMe();
    await loadBots();
  } catch (e) {
    toast((e as Error).message);
    return;
  }
  applyRoute();
  connect();
  clearInterval(timer);
  timer = setInterval(() => void loadBots().catch(() => {}), 5000);
}

function signOut() {
  stop();
  logout();
}

hydrateIcons();
initPasswordToggles();
initToken();
initAuth((token) => {
  state.token = token;
  localStorage.setItem("token", token);
  void start();
});
initAdmin();
initBots();
initDetail();
initLive();
initInventory();
initConsole();
initPlayers();
initControl();
initSettings();
initRoutes();

$("logout-btn").addEventListener("click", signOut);
setUnauthorizedHandler(signOut);

onEvent((e) => {
  if (e.type === "line") appendLine(e.id, e.text);
  else if (e.type === "live") showFrame(e.view);
  else if (e.type === "inventory") inventoryChanged(e.id);
  else void guard(loadBots());
});

if (state.token) void start();
else void showLogin();
