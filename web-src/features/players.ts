import type { PlayerView } from "../../types";
import { $, el } from "../core/dom";
import { icon } from "../core/icons";
import { current, state, subscribe } from "../core/store";

interface Row {
  li: HTMLLIElement;
  ping: HTMLElement;
}

const rows = new Map<string, Row>();
let lastBot: string | null = null;

const token = () => encodeURIComponent(state.token);

function fallback() {
  const f = el("span", "head fallback");
  f.innerHTML = icon("user");
  return f;
}

function javaHead(name: string) {
  const img = el("img", "head");
  img.width = img.height = 32;
  img.alt = "";
  img.loading = "lazy";
  img.src = `/api/heads/${encodeURIComponent(name)}?token=${token()}`;
  img.onerror = () => img.replaceWith(fallback());
  return img;
}

/** Bedrock skins come as a full skin image, the face and hat layer are cut out of it. */
function bedrockHead(name: string) {
  const canvas = el("canvas", "head");
  canvas.width = canvas.height = 32;
  const img = new Image();
  img.onload = () => {
    const g = canvas.getContext("2d")!;
    g.imageSmoothingEnabled = false;
    const s = img.width / 64; // HD skins are larger
    g.drawImage(img, 8 * s, 8 * s, 8 * s, 8 * s, 0, 0, 32, 32); // face
    g.drawImage(img, 40 * s, 8 * s, 8 * s, 8 * s, 0, 0, 32, 32); // hat layer
  };
  img.onerror = () => canvas.replaceWith(fallback());
  img.src = `/api/skins/bedrock/${encodeURIComponent(name)}?token=${token()}`;
  return canvas;
}

// Bedrock players have no real ping on the server (it reports 0), and some entries have none at all
const pingText = (p: PlayerView) => (p.ping === undefined || (p.bedrock && p.ping === 0) ? "-" : `${p.ping} ms`);

function createRow(p: PlayerView): Row {
  const ping = el("span", "muted");
  const li = el("li");
  li.append(p.bedrock ? bedrockHead(p.name) : javaHead(p.name), el("span", "pname", p.name), ping);
  return { li, ping };
}

function render() {
  const bot = current();
  if (!bot) return;
  if (lastBot !== bot.id) {
    rows.clear();
    $("players").replaceChildren();
    lastBot = bot.id;
  }
  $("players-count").textContent = `${bot.players.length} players online`;

  const names = new Set(bot.players.map((p) => p.name));
  for (const [name, row] of rows) {
    if (names.has(name)) continue;
    row.li.remove();
    rows.delete(name);
  }
  for (const p of bot.players) {
    let row = rows.get(p.name);
    if (!row) rows.set(p.name, (row = createRow(p)));
    row.ping.textContent = pingText(p);
  }
  // moving existing nodes keeps images loaded
  $("players").append(...bot.players.map((p) => rows.get(p.name)!.li));
}

export function initPlayers() {
  subscribe(render);
}
