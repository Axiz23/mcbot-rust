import { $, el, guard } from "../core/dom";
import { api, loadBots } from "../core/api";
import { icon } from "../core/icons";
import { navigate } from "../core/router";
import { state, subscribe } from "../core/store";

interface Card {
  li: HTMLLIElement;
  btn: HTMLButtonElement;
  badge: HTMLElement;
  addr: HTMLElement;
}

const cards = new Map<string, Card>();

function createCard(id: string, username: string): Card {
  const name = el("strong", "name");
  name.innerHTML = icon("server");
  name.append(username);
  const badge = el("span", "badge");
  const addr = el("span", "muted");
  const btn = el("button", "card");
  btn.dataset.id = id;
  btn.append(name, badge, addr);
  const li = el("li", "enter");
  li.append(btn);
  li.addEventListener("animationend", () => li.classList.remove("enter"), { once: true });
  return { li, btn, badge, addr };
}

function render() {
  const ids = new Set(state.bots.map((b) => b.id));
  for (const [id, card] of cards) {
    if (ids.has(id)) continue;
    card.li.remove();
    cards.delete(id);
  }

  const list = $("bot-list");
  state.bots.forEach((b, i) => {
    let card = cards.get(b.id);
    if (!card) cards.set(b.id, (card = createCard(b.id, b.username)));
    card.btn.classList.toggle("active", b.id === state.selected);
    card.badge.className = `badge ${b.state}`;
    card.badge.textContent = b.state === "online" ? `${b.players.length} online` : b.state;
    card.addr.textContent = `${b.host}:${b.port}`;
    // only move a card when its position changed, moving restarts its animation
    if (list.children[i] !== card.li) list.insertBefore(card.li, list.children[i] ?? null);
  });

  list.querySelector(".empty")?.remove();
  if (!state.bots.length) list.append(el("li", "muted empty", "No bots yet. Tap Add."));

  const me = state.me;
  const full = !!me && !me.isAdmin && state.bots.length >= me.maxBots;
  $("quota").textContent = me ? (me.isAdmin ? String(state.bots.length) : `${state.bots.length}/${me.maxBots}`) : "";
  $<HTMLButtonElement>("add-btn").disabled = full;
  $("users-btn").hidden = !me?.isAdmin;
}

export function initBots() {
  subscribe(render);

  $("bot-list").addEventListener("click", (e) => {
    const id = (e.target as HTMLElement).closest<HTMLButtonElement>("button[data-id]")?.dataset.id;
    if (id) navigate(`/bots/${encodeURIComponent(id)}`);
  });
  $("users-btn").addEventListener("click", () => navigate("/users"));

  const dialog = $<HTMLDialogElement>("add-dialog");
  $("add-btn").addEventListener("click", () => dialog.showModal());
  $("add-cancel").addEventListener("click", () => dialog.close());
  $("add-form").addEventListener("submit", (e) => {
    e.preventDefault();
    void guard(
      api("/bots", "POST", {
        username: $<HTMLInputElement>("f-username").value,
        server: $<HTMLInputElement>("f-server").value,
        password: $<HTMLInputElement>("f-password").value,
      }).then(async () => {
        ($("add-form") as HTMLFormElement).reset();
        dialog.close();
        await loadBots();
      }),
    );
  });
}
