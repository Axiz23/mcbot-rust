import type { BotView, UserView } from "../../types";

export const state = {
  token: localStorage.getItem("token") ?? "",
  bots: [] as BotView[],
  me: null as UserView | null,
  selected: null as string | null,
};

const listeners = new Set<() => void>();
export const subscribe = (fn: () => void) => void listeners.add(fn);
export const notify = () => listeners.forEach((fn) => fn());

export const current = () => state.bots.find((b) => b.id === state.selected);

export function setBots(bots: BotView[]) {
  state.bots = bots;
  notify();
}

export function upsert(view: BotView) {
  const i = state.bots.findIndex((b) => b.id === view.id);
  if (i === -1) state.bots.push(view);
  else state.bots[i] = view;
  notify();
}
