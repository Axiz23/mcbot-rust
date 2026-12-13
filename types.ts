export interface BotRecord {
  id: string;
  username: string;
  host: string;
  port: number;
  /** AES-256-GCM encrypted password, see security/crypto.ts */
  passwordEnc: string;
  ownerId: number;
  automine: boolean;
  direction?: string;
  chat: boolean;
  autoReconnect: boolean;
  /** Run after /login and after a server switch, in order. */
  autoCommands: AutoCommand[];
  /** The bot should be online. Kept in the database so it starts again after a restart of the server. */
  running: boolean;
}

export interface PlayerView {
  name: string;
  /** Missing when the server did not send one (Bedrock players via Geyser). */
  ping?: number;
  bedrock?: boolean;
}

/** Public bot data sent to the web client (no password). */
export interface BotView {
  id: string;
  username: string;
  host: string;
  port: number;
  state: "offline" | "connecting" | "online";
  automine: boolean;
  direction?: string;
  chat: boolean;
  health?: number;
  food?: number;
  position?: string;
  ping?: number;
  players: PlayerView[];
  autoReconnect: boolean;
  autoCommands: AutoCommand[];
  /** Waiting to reconnect. */
  reconnecting: boolean;
  /** What the bot is doing right now. */
  activity: string;
}

export type BotEvent =
  | { type: "line"; id: string; text: string }
  | { type: "changed"; id: string }
  | { type: "live"; view: LiveView }
  | { type: "inventory"; id: string };
export type Emit = (event: BotEvent) => void;

export const CONTROL_KEYS = ["forward", "back", "left", "right", "jump", "sneak"] as const;
export type ControlKey = (typeof CONTROL_KEYS)[number];


export interface LiveEntity {
  kind: "player" | "hostile" | "other";
  name: string;
  /** Offset from the bot in blocks. */
  dx: number;
  dz: number;
}

/** Top-down snapshot around the bot. cells are row-major (z rows, x columns). */
export interface LiveView {
  id: string;
  /** Minecraft version, used to pick textures. */
  version: string;
  x: number;
  y: number;
  z: number;
  /** Position of the bot inside its block, 0..1. */
  fx: number;
  fz: number;
  yaw: number;
  pitch: number;
  radius: number;
  palette: string[];
  /** Per cell: 0 = unknown, otherwise (palette index + 1) * 32 + (height relative to the bot's feet + 10). */
  cells: number[];
  entities: LiveEntity[];
  target?: string;
  held?: string;
  activity: string;
}

export interface SlotItem {
  name: string;
  label: string;
  count: number;
  /** Remaining durability 0..1, only for tools and armor. */
  durability?: number;
}

/** Player inventory window: 5-8 armor, 9-35 main, 36-44 hotbar, 45 off hand. */
export interface InventoryView {
  version: string;
  /** Selected hotbar slot, 0..8. */
  selected: number;
  slots: (SlotItem | null)[];
}

export interface UserView {
  id: number;
  label: string;
  isAdmin: boolean;
  maxBots: number;
  botCount: number;
}

export interface AuthStatus {
  /** True while there is no user yet: the first user becomes the admin. */
  setup: boolean;
  registration: boolean;
}

export interface AdminSettings {
  registration: boolean;
  defaultMaxBots: number;
}

export interface AutoCommand {
  command: string;
  /** Wait this many ms, then send the command. */
  delay: number;
}
