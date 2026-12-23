// The messages the PC sends, mirrored from crates/doreenos-core/src/protocol.rs and view.rs.
// src/fixtures/pages.json is generated from the Rust side (crates/doreenos-core/tests/pages.rs).
// In `npm run dev`, open /?fixture=flight (or any name in that file) to draw one without a PC.

/** Protocol version this page speaks. The PC sends its own in `hello`. */
export const PROTOCOL_VERSION = 10;

export type Page =
  | "offline"
  | "not_in_game"
  | "downed"
  | "on_foot"
  | "eva"
  | "quantum"
  | "turret"
  | "combat"
  | "missiles"
  | "mining"
  | "salvage"
  | "scanning"
  | "refuel"
  | "landed"
  | "approach"
  | "flight"
  | "crew";

export type Game = "connected" | "not_connected";

export type Severity = "normal" | "warning" | "danger" | "critical" | "off" | "no_data" | "good";
export type Size = "s" | "m" | "l" | "xl";

export interface Ship {
  name: string;
  maker: string;
  role: string;
  mode: string;
  spooled: boolean;
}

export interface Annunciator {
  id: string;
  label: string;
  severity: Severity;
  flashing: boolean;
}

/** Low fuel, hull, oxygen or health, whatever the page shows. */
export interface Alert {
  id: string;
  /** "18 %". */
  text: string;
  severity: Severity;
  /** How long it lasts at the current rate, such as "6:10". */
  left?: string;
}

/** Oxygen or fuel so low that it takes over the screen for a moment. */
export interface Critical {
  id: "oxygen" | "h2_fuel" | "qt_fuel";
  /** When it warned (Unix ms): tells a new warning from one already shown. */
  at: number;
  /** The value in %, such as "10". */
  text: string;
  /** "TURN BACK", "~9 min left"; what is known. */
  notes?: string[];
}

export interface Bar {
  value: number;
  min: number;
  max: number;
}

export interface Readout {
  id: string;
  label: string;
  text: string;
  unit?: string;
  severity: Severity;
  size: Size;
  bar?: Bar;
  /** A clock value (such as the quantum arrival time) as Unix ms; shown in this device's time. */
  at?: number;
  /** A running timer (EVA time, downed for): when it started, as Unix ms; the device counts on. */
  since?: number;
}

export interface Toggle {
  id: string;
  label: string;
  button: string;
  text: string;
  on: boolean | null;
  available: boolean;
  severity: Severity;
  /** A tap fires the game action now (the game allows it and the link is up). */
  pressable: boolean;
  /** Needs two taps within 3 s. */
  arm: boolean;
  /** No state behind it (such as Request landing): a tap fires and there is nothing to wait for. */
  momentary?: boolean;
}

/** The contract the player tracks. */
export interface Contract {
  title: string;
  giver?: string;
  objective?: string;
  done: number;
  total: number;
  /** When it times out (ms since 1970, UTC); the device counts down itself. */
  ends_at_unix_ms?: number;
}

export type RowState = "done" | "open" | "check" | "no_data";

export interface Row {
  id: string;
  text: string;
  state: RowState;
  value?: string;
  /** A button elsewhere on the page (toggle id) that fixes this row; shown in the row while open. */
  press?: string;
}

/** All guns of one kind (the game can't tell guns with the same name apart). */
export interface Gun {
  name: string;
  ready: number;
  fitted: number;
  /** How many have no power. */
  unpowered: number;
  /** In the active preset; also true when the game marks no gun at all. */
  in_preset: boolean;
}

export type LogKind = "departed" | "landed" | "jump" | "contract" | "boarded" | "left_ship" | "downed" | "revived";

/** One event of the session log, kept on the PC. */
export interface LogEntry {
  /** When, as Unix ms; shown in this device's time. */
  at: number;
  kind: LogKind;
  title: string;
  detail: string;
}

export type Panel =
  | { kind: "readouts"; id: string; title: string; items: Readout[] }
  | { kind: "toggles"; id: string; title: string; items: Toggle[] }
  | { kind: "procedure"; id: string; title: string; code: string; rows: Row[] }
  | { kind: "phases"; id: string; title: string; steps: string[]; current: number | null }
  | { kind: "guns"; id: string; title: string; items: Gun[] }
  | { kind: "log"; id: string; title: string; entries: LogEntry[] };

export interface View {
  rev: number;
  page: Page;
  pinned: boolean;
  /** The page pinned on this device, also while Downed or Offline covers it. */
  pin?: Page;
  /** The page the PC would pick by itself; differs from `page` only while pinned. */
  auto: Page;
  game: Game;
  /** The player's handle, for the header when not in a vehicle. */
  player?: string;
  ship?: Ship;
  annunciators: Annunciator[];
  alerts?: Alert[];
  panels: Panel[];
  contract?: Contract;
  /** Header buttons on every page (ATC: request landing). */
  header?: Toggle[];
  /** This session (or the last one) in short, for Offline and Not in game. */
  summary?: Summary;
  /** The quantum drive is traveling, whatever page is shown. */
  traveling?: boolean;
  /** When the missile warning under way began (Unix ms); absent without one. */
  missile?: number;
  /** What takes over the screen, the most important first; absent while nothing may cover the page. */
  critical?: Critical[];
  /** When the volatile cargo timer was started (Unix ms), one for all devices; absent while stopped. */
  volatile?: number;
}

/** A session in short, worked out on the PC from its journal. */
export interface Summary {
  /** Unix ms. */
  started: number;
  /** When the game was last seen, Unix ms to the minute. */
  ended: number;
  /** Still going (the game was seen less than 15 min ago). */
  live: boolean;
  /** "2:48" (h:mm). */
  play: string;
  flights: number;
  jumps: number;
  distance: string;
  distance_unit: string;
  /** Wallet change, "+18,400"; absent without wallet data. */
  uec?: string;
  uec_severity: Severity;
  /** Best touchdown grade; absent before the first landing. */
  best_landing?: string;
  /** The ship of the first boarding, for "Session start". */
  first_ship?: string;
  /** The last events, newest first. */
  log: LogEntry[];
}

/** What happened to a press: only "sent" reached the game. */
export type PressOutcome =
  | "sent"
  | "not_allowed"
  | "stale_page"
  | "game_offline"
  | "too_fast"
  | "blocked"
  | "game_error";

/** What the Settings page asks the PC. Settings are never game actions. */
export type SettingsAsk =
  | { do: "read" }
  | { do: "set_log_days"; days: number }
  | { do: "set_safe_return"; percent: number }
  | { do: "clear_log" };

/** The PC's settings a device may change. The game link and pairing stay on the PC. */
export interface PcSettings {
  log_days: number;
  safe_return: number;
  /** Whether the PC looks for a newer DoreenOS, and what it found. Changed only on the PC. */
  update: { state: "off" } | { state: "on" } | { state: "available"; version: string };
  /** How many checklists the player changed. They are edited only on the PC. */
  checklists?: { edited: number; total: number };
}

export interface SettingsReply {
  ok: boolean;
  text?: string;
  state?: PcSettings;
}

/** What the Logbook page asks the PC (crates/doreenos-core/src/logbook.rs). */
export type LogbookAsk =
  | { what: "sessions"; before?: number }
  | { what: "session"; started: number }
  | { what: "landings"; before?: number }
  | { what: "trends"; last: number };

/** A session's heading. `started` is also its id; numbers are plain (s, m, aUEC). */
export interface SessionHead {
  started: number;
  ended: number;
  live: boolean;
  play_s: number;
  flights: number;
  jumps: number;
  distance_m: number;
  /** Wallet change; absent without wallet data. */
  uec?: number;
}

export interface LogbookLanding {
  at: number;
  place: string;
  ship: string;
  grade: string;
  /** Vertical speed in m/s, negative is down. */
  vsi: number;
  g?: number | null;
}

/** One session in the trends, or the sums over all of them. */
export interface TrendPoint {
  started: number;
  play_s: number;
  flights: number;
  jumps: number;
  distance_m: number;
  uec?: number;
  /** Mean vertical speed at touchdown; absent without a landing. */
  vsi?: number;
}

export type LogbookReply =
  | { what: "sessions"; total: number; since?: number; sessions: SessionHead[]; more: boolean }
  | { what: "session"; head: SessionHead; log: LogEntry[] }
  | {
      what: "landings";
      summary: { total: number; smooth: number; rough: number; hard: number; softest?: number; average?: number; hardest?: number };
      landings: LogbookLanding[];
      more: boolean;
    }
  | { what: "trends"; total: TrendPoint; average: { play_s: number; distance_m: number; uec?: number }; points: TrendPoint[] }
  | { what: "failed"; text: string };

export type ServerMessage =
  | { type: "hello"; protocol: number }
  | ({ type: "view" } & View)
  | { type: "heartbeat"; rev: number }
  | { type: "press_result"; seq: number; outcome: PressOutcome }
  | ({ type: "settings"; seq: number } & SettingsReply)
  | { type: "logbook"; seq: number; reply: LogbookReply };
export type ClientMessage =
  | { type: "hello"; client: string }
  | { type: "press"; seq: number; page: Page; item: string; hold_ms?: number }
  | { type: "pin"; page: Page }
  | { type: "follow_auto" }
  | { type: "volatile_timer"; run: boolean }
  | { type: "settings"; seq: number; ask: SettingsAsk }
  | { type: "logbook"; seq: number; ask: LogbookAsk };
