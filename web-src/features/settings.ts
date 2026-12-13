import type { AutoCommand, BotView } from "../../types";
import { $, el, guard } from "../core/dom";
import { api, loadBots } from "../core/api";
import { navigate } from "../core/router";
import { current, state, subscribe, upsert } from "../core/store";
import { iconButton } from "../core/widgets";

let shownBot: string | null = null;
let draft: AutoCommand[] = []; // the list being edited
let dirty = false; // unsaved edits in the list

const clampDelay = (v: string) => Math.min(600000, Math.max(100, Math.round(Number(v) || 0)));

function row(item: AutoCommand, i: number) {
  const command = el("input");
  command.value = item.command;
  command.placeholder = "/command";
  command.maxLength = 256;
  command.setAttribute("aria-label", "Command");
  command.addEventListener("input", () => {
    item.command = command.value;
    dirty = true;
  });

  const delay = el("input");
  delay.type = "number";
  delay.min = "100";
  delay.max = "600000";
  delay.step = "100";
  delay.inputMode = "numeric";
  delay.value = String(item.delay);
  delay.placeholder = "ms";
  delay.setAttribute("aria-label", "Wait (ms)");
  delay.addEventListener("input", () => {
    item.delay = clampDelay(delay.value);
    dirty = true;
  });

  const li = el("li", "ac-item");
  li.append(
    command,
    delay,
    iconButton("trash", "Remove", () => {
      draft.splice(i, 1);
      dirty = true;
      renderList();
    }),
  );
  return li;
}

function renderList() {
  $("ac-list").replaceChildren(...draft.map(row));
}

function render() {
  const bot = current();
  if (!bot) return;
  $<HTMLInputElement>("automine").checked = bot.automine;
  $<HTMLInputElement>("chat").checked = bot.chat;
  $<HTMLInputElement>("reconnect").checked = bot.autoReconnect;
  $<HTMLSelectElement>("direction").value = bot.direction ?? "";
  $("ac-count").textContent = bot.autoCommands.length ? `(${bot.autoCommands.length})` : "";

  // a refresh must not overwrite what the user is editing
  const same = JSON.stringify(draft) === JSON.stringify(bot.autoCommands);
  if (shownBot !== bot.id || (!dirty && !same)) {
    draft = structuredClone(bot.autoCommands);
    renderList();
    shownBot = bot.id;
    dirty = false;
  }
}

function patchSettings() {
  if (!state.selected) return;
  void guard(
    api<BotView>(`/bots/${state.selected}`, "PATCH", {
      automine: $<HTMLInputElement>("automine").checked,
      direction: $<HTMLSelectElement>("direction").value || undefined,
      chat: $<HTMLInputElement>("chat").checked,
      autoReconnect: $<HTMLInputElement>("reconnect").checked,
    }).then(upsert),
  );
}

export function initSettings() {
  subscribe(render);
  ["automine", "direction", "chat", "reconnect"].forEach((id) => $(id).addEventListener("change", patchSettings));

  $("ac-add").addEventListener("click", () => {
    draft.push({ command: "", delay: 2000 });
    dirty = true;
    renderList();
    $("ac-list").querySelector<HTMLInputElement>("li:last-child input")?.focus();
  });
  $("ac-save").addEventListener("click", () => {
    if (!state.selected) return;
    const items = draft.filter((i) => i.command.trim()).map((i) => ({ command: i.command.trim(), delay: i.delay }));
    void guard(
      api<BotView>(`/bots/${state.selected}`, "PATCH", { autoCommands: items }).then((view) => {
        dirty = false;
        upsert(view);
      }),
    );
  });

  $("delete-btn").addEventListener("click", () => {
    if (!state.selected || !confirm("Delete this bot?")) return;
    const id = state.selected;
    void guard(
      api(`/bots/${id}`, "DELETE").then(async () => {
        navigate("/");
        await loadBots();
      }),
    );
  });
}
