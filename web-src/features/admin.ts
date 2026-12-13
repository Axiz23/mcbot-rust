import type { AdminSettings, UserView } from "../../types";
import { $, el, guard } from "../core/dom";
import { api } from "../core/api";
import { navigate, parse } from "../core/router";
import { iconButton } from "../core/widgets";
import { revealToken } from "./token";

const dialog = () => $<HTMLDialogElement>("admin-dialog");
const toInt = (v: string) => Math.min(1000, Math.max(0, Math.round(Number(v) || 0)));

async function load() {
  const [users, settings] = await Promise.all([api<UserView[]>("/admin/users"), api<AdminSettings>("/admin/settings")]);
  $<HTMLInputElement>("a-registration").checked = settings.registration;
  $<HTMLInputElement>("a-default").value = String(settings.defaultMaxBots);
  $("a-users").replaceChildren(...users.map(row));
}

function row(u: UserView) {
  const li = el("li", "user");
  const head = el("div", "row");
  head.append(el("strong", "", u.isAdmin ? `${u.label} (admin)` : u.label), el("span", "muted", u.isAdmin ? `${u.botCount} bots` : `${u.botCount}/${u.maxBots} bots`));
  li.append(head);
  if (u.isAdmin) return li;

  const limit = el("input");
  limit.type = "number";
  limit.min = "0";
  limit.max = "1000";
  limit.value = String(u.maxBots);
  limit.setAttribute("aria-label", "Bot limit");
  limit.addEventListener("change", () => void guard(api(`/admin/users/${u.id}`, "PATCH", { maxBots: toInt(limit.value) }).then(load)));

  const actions = el("div", "row");
  actions.append(
    limit,
    iconButton("refresh", "New token", () =>
      void guard(
        (async () => {
          if (!confirm("Create a new token? The old one stops working.")) return;
          const { token } = await api<{ token: string }>(`/admin/users/${u.id}/token`, "POST");
          await revealToken(token);
        })(),
      ),
    ),
    iconButton("trash", "Delete user", () => {
      if (confirm(`Delete ${u.label} and their bots?`)) void guard(api(`/admin/users/${u.id}`, "DELETE").then(load));
    }, "danger"),
  );
  li.append(actions);
  return li;
}

export async function openAdmin() {
  if (dialog().open) return;
  await load();
  dialog().showModal();
}

export function closeAdmin() {
  if (dialog().open) dialog().close();
}

export function initAdmin() {
  // closing the dialog (button or Escape) leaves the /users address
  dialog().addEventListener("close", () => {
    if (parse().page === "users") navigate("/");
  });
  $("admin-close").addEventListener("click", () => dialog().close());

  $("a-registration").addEventListener("change", (e) =>
    void guard(api("/admin/settings", "PATCH", { registration: (e.target as HTMLInputElement).checked })),
  );
  $("a-default").addEventListener("change", (e) =>
    void guard(api("/admin/settings", "PATCH", { defaultMaxBots: toInt((e.target as HTMLInputElement).value) })),
  );

  $("a-form").addEventListener("submit", (e) => {
    e.preventDefault();
    void guard(
      (async () => {
        const { token } = await api<{ token: string }>("/admin/users", "POST", {
          label: $<HTMLInputElement>("a-label").value,
          maxBots: toInt($<HTMLInputElement>("a-max").value),
        });
        ($("a-form") as HTMLFormElement).reset();
        await load();
        await revealToken(token);
      })(),
    );
  });
}
