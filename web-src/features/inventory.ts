import type { InventoryView, SlotItem } from "../../types";
import { $, el, guard } from "../core/dom";
import { api } from "../core/api";
import { loadTile } from "../core/textures";
import { current, state, subscribe } from "../core/store";

const ICON = 32;
const range = (a: number, b: number) => Array.from({ length: b - a + 1 }, (_, k) => a + k);
const isSlot = (i: number) => i >= 5 && i <= 45;
const isHotbar = (i: number) => i >= 36 && i <= 44;

const slots = new Map<number, HTMLButtonElement>();
let active = false;
let wasOnline = false;
let inv: InventoryView | null = null;
let picked: number | null = null;

function makeSlot(index: number, label: string) {
  const b = el("button", "slot");
  b.type = "button";
  b.dataset.slot = String(index);
  b.dataset.label = label;
  slots.set(index, b);
  return b;
}

function build() {
  const armorNames = ["Head", "Chest", "Legs", "Feet"];
  $("inv-armor").append(
    ...range(5, 8).map((i) => makeSlot(i, armorNames[i - 5]!)),
    ...range(0, 3).map(() => el("span")),
    makeSlot(45, "Off hand"),
  );
  $("inv-main").append(...range(9, 35).map((i) => makeSlot(i, "Inventory")));
  $("inv-hotbar").append(...range(36, 44).map((i) => makeSlot(i, `Hotbar ${i - 35}`)));
}

function fill(slot: HTMLButtonElement, item: SlotItem, version: string) {
  const canvas = el("canvas", "item-icon");
  canvas.width = canvas.height = ICON;
  slot.append(canvas);
  void loadTile(version, item.name, ICON, "item").then((tile) => {
    if (slot.dataset.name !== item.name || !canvas.isConnected) return;
    if (tile) canvas.getContext("2d")!.drawImage(tile, 0, 0);
    else canvas.replaceWith(el("span", "abbr", item.name.slice(0, 3)));
  });
  if (item.count > 1) slot.append(el("span", "count", String(item.count)));
  if (item.durability !== undefined && item.durability < 1) {
    const bar = el("div", "dur");
    const fillBar = el("i");
    fillBar.style.width = `${Math.round(item.durability * 100)}%`;
    fillBar.style.background = item.durability > 0.5 ? "#4cff4c" : item.durability > 0.2 ? "#f0b429" : "#ef5350";
    bar.append(fillBar);
    slot.append(bar);
  }
}

function paintBar() {
  const bar = $("inv-bar");
  const item = picked === null ? null : inv?.slots[picked];
  bar.hidden = picked === null;
  if (picked === null) return;
  $("inv-picked").textContent = item ? `${item.label}${item.count > 1 ? ` x${item.count}` : ""}` : "Empty slot";
  $("inv-hold").hidden = !isHotbar(picked);
  const count = item?.count ?? 0;
  $("inv-drop-label").textContent = count > 1 ? "Drop 1" : "Drop";
  $("inv-drop-all").hidden = count < 2;
}

function paint() {
  if (!inv) return;
  for (const [i, slot] of slots) {
    const item = inv.slots[i] ?? null;
    slot.replaceChildren();
    slot.dataset.name = item?.name ?? "";
    slot.title = item ? item.label : slot.dataset.label!;
    slot.classList.toggle("held", i === 36 + inv.selected);
    slot.classList.toggle("picked", i === picked);
    if (item) fill(slot, item, inv.version);
  }
  paintBar();
}

function show(view: InventoryView) {
  inv = view;
  paint();
}

async function refresh() {
  const bot = current();
  const online = bot?.state === "online";
  $("inv").hidden = !online;
  $("inv-offline").hidden = online || !bot;
  if (!bot || !online) {
    inv = null;
    picked = null;
    paintBar();
    return;
  }
  show(await api<InventoryView>(`/bots/${bot.id}/inventory`));
}

function hold(slot: number) {
  if (!state.selected) return;
  void guard(api<InventoryView>(`/bots/${state.selected}/inventory/hold`, "POST", { slot }).then(show));
}

function onSlot(i: number) {
  if (!inv || !state.selected || !isSlot(i)) return;
  if (picked === null) {
    if (inv.slots[i]) picked = i;
    else if (isHotbar(i)) return hold(i - 36); // empty hotbar slot: just hold it
    return paint();
  }
  if (picked === i) {
    picked = null;
    return paint();
  }
  const from = picked;
  picked = null;
  paint();
  void guard(api<InventoryView>(`/bots/${state.selected}/inventory/move`, "POST", { from, to: i }).then(show));
}

export function setInventoryActive(on: boolean) {
  active = on;
  if (on) void guard(refresh());
}

export function inventoryChanged(id: string) {
  if (active && id === state.selected) void guard(refresh());
}

export function initInventory() {
  build();
  $("inv").addEventListener("click", (e) => {
    const i = (e.target as HTMLElement).closest<HTMLButtonElement>("button.slot")?.dataset.slot;
    if (i !== undefined) onSlot(Number(i));
  });
  $("inv-hold").addEventListener("click", () => {
    if (picked === null) return;
    const slot = picked - 36;
    picked = null;
    paint();
    hold(slot);
  });
  const drop = (all: boolean) => {
    if (picked === null || !state.selected) return;
    const slot = picked;
    picked = null;
    paint();
    void guard(api<InventoryView>(`/bots/${state.selected}/inventory/drop`, "POST", { slot, all }).then(show));
  };
  $("inv-drop").addEventListener("click", () => drop(false));
  $("inv-drop-all").addEventListener("click", () => drop(true));
  $("inv-cancel").addEventListener("click", () => {
    picked = null;
    paint();
  });
  subscribe(() => {
    const online = current()?.state === "online";
    const changed = online !== wasOnline;
    wasOnline = online;
    if (active && changed) void guard(refresh());
  });
}
