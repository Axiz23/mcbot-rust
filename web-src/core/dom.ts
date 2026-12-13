export const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;

export const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls = "", text = "") => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
};

export const fmt = (v?: number | string) => (v === undefined || v === null ? "-" : String(v));

export const setView = (v: "list" | "detail") => (document.body.dataset.view = v);

export function toast(msg: string) {
  const t = $("toast");
  t.textContent = msg;
  t.hidden = false;
  setTimeout(() => (t.hidden = true), 3000);
}

export const guard = (p: Promise<unknown>) => p.catch((e: Error) => toast(e.message));
