import { state } from "./store";

export type Kind = "block" | "item";
type Entry = HTMLCanvasElement | "loading" | "missing";

const tiles = new Map<string, Entry>();
const jobs = new Map<string, Promise<HTMLCanvasElement | null>>();

// vanilla grass, leaves and water are grayscale and tinted by the biome
function tintFor(name: string): string | null {
  if (name === "water" || name === "bubble_column") return "#3f76e4";
  if (name === "spruce_leaves") return "#619961";
  if (name === "birch_leaves") return "#80a755";
  if (/^(oak|jungle|acacia|dark_oak|mangrove)_leaves$/.test(name) || name === "vine") return "#6ea830";
  if (/^(grass_block|short_grass|grass|tall_grass|fern|large_fern)$/.test(name)) return "#79c05a";
  return null;
}

/** Extra drawing for blocks that have no top texture of their own. */
function decorate(name: string, g: CanvasRenderingContext2D, size: number) {
  if (!/^(chest|trapped_chest|ender_chest)$/.test(name)) return;
  const u = size / 16;
  g.strokeStyle = "rgba(0,0,0,0.6)"; // lid outline
  g.lineWidth = u;
  g.strokeRect(u / 2, u / 2, size - u, size - u);
  g.strokeStyle = "rgba(0,0,0,0.25)";
  g.strokeRect(u * 2.5, u * 2.5, size - u * 5, size - u * 5);
  g.fillStyle = name === "ender_chest" ? "#2fbf9b" : "#d6d0c0"; // latch
  g.fillRect(u * 7, u * 6, u * 2, u * 3);
}

async function load(key: string, kind: Kind, version: string, name: string, size: number): Promise<HTMLCanvasElement | null> {
  const img = new Image();
  const route = kind === "item" ? "items" : "textures";
  img.src = `/api/${route}/${version}/${name}?token=${encodeURIComponent(state.token)}`;
  try {
    await img.decode();
  } catch {
    tiles.set(key, "missing");
    setTimeout(() => tiles.delete(key), 60_000); // try again later
    return null;
  }

  const tile = document.createElement("canvas");
  tile.width = tile.height = size;
  const g = tile.getContext("2d")!;
  g.imageSmoothingEnabled = false;
  const w = img.naturalWidth; // animated textures are a vertical strip, use the first frame
  g.drawImage(img, 0, 0, w, w, 0, 0, size, size);

  const tint = tintFor(name);
  if (tint) {
    g.globalCompositeOperation = "multiply";
    g.fillStyle = tint;
    g.fillRect(0, 0, size, size);
    g.globalCompositeOperation = "destination-in"; // keep the original transparency
    g.drawImage(img, 0, 0, w, w, 0, 0, size, size);
  }
  g.globalCompositeOperation = "source-over";
  decorate(name, g, size);
  tiles.set(key, tile);
  return tile;
}

function start(key: string, kind: Kind, version: string, name: string, size: number) {
  let job = jobs.get(key);
  if (!job) {
    job = load(key, kind, version, name, size).finally(() => jobs.delete(key));
    jobs.set(key, job);
  }
  return job;
}

const keyOf = (kind: Kind, size: number, version: string, name: string) => `${kind}/${size}/${version}/${name}`;

/** Ready-to-draw tile, or null while it loads or when there is no texture. */
export function getTile(version: string, name: string, size: number, kind: Kind = "block"): HTMLCanvasElement | null {
  const key = keyOf(kind, size, version, name);
  const hit = tiles.get(key);
  if (hit === undefined) {
    tiles.set(key, "loading");
    void start(key, kind, version, name, size);
    return null;
  }
  return typeof hit === "string" ? null : hit;
}

/** Same as getTile, but waits for the download. Resolves to null when there is no texture. */
export function loadTile(version: string, name: string, size: number, kind: Kind = "block"): Promise<HTMLCanvasElement | null> {
  const key = keyOf(kind, size, version, name);
  const hit = tiles.get(key);
  if (hit instanceof HTMLCanvasElement) return Promise.resolve(hit);
  if (hit === "missing") return Promise.resolve(null);
  return start(key, kind, version, name, size);
}
