import { $, el, guard } from "../core/dom";
import { api } from "../core/api";
import { state } from "../core/store";

const MAX = 200;
const logs = new Map<string, string[]>();

const lineEl = (t: string) => el("div", t.startsWith("> ") ? "status" : "", t);

function paint() {
  const log = $("log");
  log.replaceChildren(...(logs.get(state.selected ?? "") ?? []).map(lineEl));
  log.scrollTop = log.scrollHeight;
}

export async function loadLog(id: string) {
  logs.set(id, await api<string[]>(`/bots/${id}/log`));
  if (state.selected === id) paint();
}

export function appendLine(id: string, text: string) {
  const arr = logs.get(id);
  if (!arr) return;
  arr.push(text);
  if (arr.length > MAX) arr.shift();
  if (state.selected !== id) return;
  const log = $("log");
  const near = log.scrollHeight - log.scrollTop - log.clientHeight < 80;
  log.append(lineEl(text));
  if (log.childElementCount > MAX) log.firstElementChild?.remove();
  if (near) log.scrollTop = log.scrollHeight;
}

export function initConsole() {
  $("say-form").addEventListener("submit", (e) => {
    e.preventDefault();
    const input = $<HTMLInputElement>("say-input");
    const text = input.value.trim();
    if (!text || !state.selected) return;
    input.value = "";
    void guard(api(`/bots/${state.selected}/say`, "POST", { text }));
  });
}
