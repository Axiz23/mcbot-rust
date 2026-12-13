import type { ControlKey } from "../../types";
import { $, fmt } from "../core/dom";
import { send } from "../core/socket";
import { current, state, subscribe } from "../core/store";

const held = new Set<ControlKey>();
let beat: ReturnType<typeof setInterval> | undefined;

const KEYBOARD: Record<string, ControlKey> = {
  w: "forward",
  a: "left",
  s: "back",
  d: "right",
  " ": "jump",
  Shift: "sneak",
};

const buttons = () => document.querySelectorAll<HTMLButtonElement>("#pad button");
const mark = (key: ControlKey, on: boolean) =>
  buttons().forEach((b) => b.dataset.key === key && b.classList.toggle("active", on));
const emit = (key: ControlKey, on: boolean) => send({ type: "control", id: state.selected, key, state: on });

function press(key: ControlKey) {
  if (held.has(key) || !state.selected) return;
  held.add(key);
  mark(key, true);
  emit(key, true);
  // keep refreshing while held; the server releases a key after 1.5 s without a refresh
  beat ??= setInterval(() => held.forEach((k) => emit(k, true)), 400);
}

function release(key: ControlKey) {
  if (!held.delete(key)) return;
  mark(key, false);
  emit(key, false);
  if (!held.size) {
    clearInterval(beat);
    beat = undefined;
  }
}

export function releaseAll() {
  [...held].forEach(release);
}

function render() {
  const bot = current();
  if (!bot) return;
  $("s-health").textContent = fmt(bot.health?.toFixed(1));
  $("s-food").textContent = fmt(bot.food);
  $("s-ping").textContent = bot.ping === undefined ? "-" : `${bot.ping} ms`;
  $("s-pos").textContent = fmt(bot.position);
  const online = bot.state === "online";
  buttons().forEach((b) => (b.disabled = !online));
  if (!online) releaseAll();
}

export function initControl() {
  subscribe(render);

  buttons().forEach((b) => {
    const key = b.dataset.key as ControlKey;
    b.addEventListener("pointerdown", (e) => {
      e.preventDefault();
      b.setPointerCapture(e.pointerId);
      press(key);
    });
    for (const type of ["pointerup", "pointercancel", "lostpointercapture"]) b.addEventListener(type, () => release(key));
    b.addEventListener("contextmenu", (e) => e.preventDefault());
  });

  const typing = (e: KeyboardEvent) => ["INPUT", "SELECT", "TEXTAREA"].includes((e.target as HTMLElement).tagName);
  const active = () => !$("tab-control").hidden && !$("app").hidden;

  window.addEventListener("keydown", (e) => {
    const key = KEYBOARD[e.key.length === 1 ? e.key.toLowerCase() : e.key];
    if (!key || e.repeat || typing(e) || !active()) return;
    e.preventDefault();
    press(key);
  });
  window.addEventListener("keyup", (e) => {
    const key = KEYBOARD[e.key.length === 1 ? e.key.toLowerCase() : e.key];
    if (key) release(key);
  });
  window.addEventListener("blur", releaseAll);
  document.addEventListener("visibilitychange", releaseAll);
}
