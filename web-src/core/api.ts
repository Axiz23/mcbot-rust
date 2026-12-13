import type { BotView, UserView } from "../../types";
import { notify, setBots, state } from "./store";

let onUnauthorized = () => {};
export const setUnauthorizedHandler = (fn: () => void) => (onUnauthorized = fn);

async function request<T>(url: string, method: string, body: unknown, authed: boolean): Promise<T> {
  const headers: Record<string, string> = { "Content-Type": "application/json" };
  if (authed) headers.Authorization = `Bearer ${state.token}`;
  const res = await fetch(url, { method, headers, body: body === undefined ? undefined : JSON.stringify(body) });
  if (res.status === 401 && authed) {
    onUnauthorized();
    throw new Error("Invalid token");
  }
  let data: { error?: string } = {};
  try {
    data = JSON.parse(await res.text());
  } catch {
    // empty or not JSON
  }
  if (!res.ok) throw new Error(data.error ?? "Request failed");
  return data as T;
}

/** Authenticated call to the API. */
export const api = <T = unknown>(path: string, method = "GET", body?: unknown) => request<T>(`/api${path}`, method, body, true);

/** Public call (setup and registration), no token needed. */
export const pub = <T = unknown>(path: string, method = "GET", body?: unknown) => request<T>(`/auth${path}`, method, body, false);

export async function loadBots() {
  setBots(await api<BotView[]>("/bots"));
}

export async function loadMe() {
  state.me = await api<UserView>("/me");
  notify();
}
