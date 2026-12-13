import type { BotEvent } from "../../types";
import { state } from "./store";

const handlers = new Set<(e: BotEvent) => void>();
export const onEvent = (fn: (e: BotEvent) => void) => void handlers.add(fn);

const openHandlers = new Set<() => void>();
export const onOpen = (fn: () => void) => void openHandlers.add(fn);

let ws: WebSocket | undefined;

export function connect() {
  ws?.close();
  const proto = location.protocol === "https:" ? "wss" : "ws";
  const sock = new WebSocket(`${proto}://${location.host}/ws?token=${encodeURIComponent(state.token)}`);
  ws = sock;
  sock.onopen = () => openHandlers.forEach((fn) => fn());
  sock.onmessage = (ev) => {
    const event = JSON.parse(ev.data) as BotEvent;
    handlers.forEach((fn) => fn(event));
  };
  sock.onclose = () => {
    if (ws === sock) setTimeout(connect, 2000);
  };
}

export function disconnect() {
  const sock = ws;
  ws = undefined;
  sock?.close();
}

export function send(data: unknown): boolean {
  if (ws?.readyState !== WebSocket.OPEN) return false;
  ws.send(JSON.stringify(data));
  return true;
}
