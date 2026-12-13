import type { BotView } from "../../types";
import { $, guard } from "../core/dom";
import { api } from "../core/api";
import { navigate } from "../core/router";
import { current, state, subscribe, upsert } from "../core/store";
import { releaseAll } from "./control";
import { setInventoryActive } from "./inventory";
import { setLiveActive } from "./live";

export function setTab(name: string) {
  document.querySelectorAll<HTMLButtonElement>("[data-tab]").forEach((b) => b.classList.toggle("active", b.dataset.tab === name));
  document.querySelectorAll<HTMLElement>(".panel").forEach((p) => (p.hidden = p.id !== `tab-${name}`));
  document.querySelector(`[data-tab="${name}"]`)?.scrollIntoView({ inline: "center", block: "nearest" });
  setLiveActive(name === "control");
  setInventoryActive(name === "inventory");
  if (name !== "control") releaseAll();
}

function render() {
  const bot = current();
  $("detail").hidden = !bot;
  $("empty").hidden = !!bot;
  if (!bot) {
    // the bot of the address no longer exists
    if (state.selected && location.pathname.startsWith("/bots/")) navigate("/", true);
    return;
  }
  $("d-name").textContent = bot.username;
  $("d-server").textContent = `${bot.host}:${bot.port}`;
  $("d-activity").textContent = bot.activity;
  $("d-state").textContent = bot.state;
  $("d-state").className = `badge ${bot.state}`;
  document.querySelector<HTMLButtonElement>('[data-act="join"]')!.disabled = bot.state !== "offline";
  document.querySelector<HTMLButtonElement>('[data-act="quit"]')!.disabled = bot.state === "offline" && !bot.reconnecting;
}

export function initDetail() {
  subscribe(render);
  $("back-btn").addEventListener("click", () => navigate("/"));
  document.querySelectorAll<HTMLButtonElement>("[data-tab]").forEach((b) =>
    b.addEventListener("click", () => {
      if (state.selected) navigate(`/bots/${encodeURIComponent(state.selected)}/${b.dataset.tab}`);
    }),
  );
  document.querySelectorAll<HTMLButtonElement>("[data-act]").forEach((b) =>
    b.addEventListener("click", () => {
      if (state.selected) void guard(api<BotView>(`/bots/${state.selected}/${b.dataset.act}`, "POST").then(upsert));
    }),
  );
}
