import type { LiveView } from "../../types";
import { $, fmt } from "../core/dom";
import { onOpen, send } from "../core/socket";
import { getTile } from "../core/textures";
import { state } from "../core/store";

const PX = 16;

let active = false;
let watching: string | null = null; // "<bot id>:<radius>"

// phones see 33 x 33 blocks, desktop 65 x 65
const wide = matchMedia("(min-width: 900px)");
const radius = () => (wide.matches ? 32 : 16);

/** Tell the server which bot we want live frames for (only while the Control tab is open). */
function sync() {
  const id = active ? state.selected : null;
  const want = id ? `${id}:${radius()}` : null;
  if (want === watching) return;
  if (send({ type: "watch", id, radius: radius(), prev: watching })) watching = want;
}

export function setLiveActive(on: boolean) {
  active = on;
  sync();
}

export function initLive() {
  wide.addEventListener("change", sync);
  onOpen(() => {
    watching = null;
    sync();
  });
}

// ---------- colors ----------
const COLORS: [RegExp, string][] = [
  [/water|bubble/, "#3b6fd4"],
  [/lava/, "#e0641a"],
  [/ice/, "#9cc7ee"],
  [/snow/, "#eef2f6"],
  [/grass|moss/, "#5a9e3a"],
  [/leaves|azalea|vine/, "#3d7a2a"],
  [/deepslate/, "#4a4d55"],
  [/bedrock/, "#2d2d2d"],
  [/obsidian/, "#1c1430"],
  [/netherrack|nether_brick|crimson/, "#7a2e2e"],
  [/warped/, "#2b7a78"],
  [/sand/, "#d8cb8b"],
  [/gravel/, "#86807b"],
  [/clay|terracotta/, "#a0603c"],
  [/log|wood|planks|stem|bamboo/, "#8a6a3d"],
  [/dirt|mud|podzol|farmland|path/, "#7a5230"],
  [/ore/, "#a79a82"],
  [/stone|andesite|diorite|granite|tuff|basalt|blackstone|cobble|brick/, "#7d8087"],
];
const colorCache = new Map<string, string>();

function colorOf(name: string): string {
  let c = colorCache.get(name);
  if (!c) {
    c = COLORS.find(([re]) => re.test(name))?.[1];
    if (!c) {
      let h = 0;
      for (const ch of name) h = (h * 31 + ch.charCodeAt(0)) % 360;
      c = `hsl(${h} 30% 45%)`;
    }
    colorCache.set(name, c);
  }
  return c;
}

const KIND_COLOR = { player: "#4f8cff", hostile: "#ef5350", other: "#f0b429" } as const;

// ---------- drawing ----------
export function showFrame(v: LiveView) {
  if (v.id !== state.selected) return;
  const size = v.radius * 2 + 1;
  const canvas = $<HTMLCanvasElement>("live-canvas");
  if (canvas.width !== size * PX) canvas.width = canvas.height = size * PX;
  const ctx = canvas.getContext("2d")!;

  ctx.fillStyle = "#0f1115";
  ctx.fillRect(0, 0, canvas.width, canvas.height);

  v.cells.forEach((packed, i) => {
    if (packed === 0) return;
    const x = (i % size) * PX;
    const y = Math.floor(i / size) * PX;
    const name = v.palette[(packed >> 5) - 1]!;
    const tile = getTile(v.version, name, PX);
    if (tile) ctx.drawImage(tile, x, y);
    else {
      // no texture (yet): flat color
      ctx.fillStyle = colorOf(name);
      ctx.fillRect(x, y, PX, PX);
    }
    // flat shading by height: higher is lighter, lower is darker
    const shade = Math.min(1.3, Math.max(0.65, 1 + ((packed & 31) - 10 + 1) * 0.035));
    if (shade !== 1) {
      ctx.fillStyle = shade < 1 ? `rgba(0,0,0,${(1 - shade).toFixed(2)})` : `rgba(255,255,255,${(shade - 1).toFixed(2)})`;
      ctx.fillRect(x, y, PX, PX);
    }
  });

  for (const e of v.entities) {
    ctx.beginPath();
    ctx.arc((v.radius + v.fx + e.dx) * PX, (v.radius + v.fz + e.dz) * PX, PX * 0.35, 0, Math.PI * 2);
    ctx.fillStyle = KIND_COLOR[e.kind];
    ctx.fill();
    ctx.strokeStyle = "#0f1115";
    ctx.lineWidth = 2;
    ctx.stroke();
  }

  // bot arrow, yaw 0 faces north (up), west is +90 degrees
  const cx = (v.radius + v.fx) * PX;
  const cy = (v.radius + v.fz) * PX;
  const fwd = { x: -Math.sin(v.yaw), y: -Math.cos(v.yaw) };
  const side = { x: -fwd.y, y: fwd.x };
  ctx.beginPath();
  // keep the whole arrow inside one block (half a block is PX / 2)
  const tip = PX * 0.4;
  const back = PX * 0.28;
  ctx.moveTo(cx + fwd.x * tip, cy + fwd.y * tip);
  ctx.lineTo(cx - fwd.x * back + side.x * back, cy - fwd.y * back + side.y * back);
  ctx.lineTo(cx - fwd.x * back - side.x * back, cy - fwd.y * back - side.y * back);
  ctx.closePath();
  ctx.fillStyle = "#ffffff";
  ctx.fill();
  ctx.strokeStyle = "#4f8cff";
  ctx.lineWidth = 1.5;
  ctx.stroke();

  const players = v.entities.filter((e) => e.kind === "player").map((e) => e.name);
  $("l-activity").textContent = v.activity;
  $("s-pos").textContent = `${v.x.toFixed(0)}, ${v.y.toFixed(0)}, ${v.z.toFixed(0)}`;
  $("l-target").textContent = fmt(v.target);
  $("l-held").textContent = fmt(v.held);
  $("l-near").textContent = `${v.entities.length} (${players.join(", ") || "no players"})`;
  $("d-activity").textContent = v.activity;
}
