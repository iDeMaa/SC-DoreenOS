// Panels drawn after their Figma frames (On foot 1:102, EVA 1:104, Downed 1:100, Combat 1:114,
// Turret 1:116, Crew 1:126, Mining 1:118, Salvage 1:120, Scanning 1:122, Refuel 1:124).
// The PC sends the values; these functions only lay them out.
// Values DoreenOS works out itself (estimates, Recent, your last ship) arrive as "—".

import { graphHtml, type Point } from "./graph";
import type { Annunciator, Gun, LogEntry, Panel, Readout, Severity, Toggle, View } from "./protocol";

export type Level = "good" | "nominal" | "warning" | "danger" | "off" | "nodata";

export function esc(text: string): string {
  return text.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
}

const NO = "—";

/** Figma HUD/Severity: ring, filled ring, triangle, square, dashed ring or a dim dash. */
export const mark = (level: Level) => `<i class="sev" data-l="${level}"></i>`;

export function level(sev: Severity, normal: Level = "good"): Level {
  switch (sev) {
    case "warning":
      return "warning";
    case "danger":
    case "critical":
      return "danger";
    case "off":
      return "off";
    case "no_data":
      return "nodata";
    default:
      return normal;
  }
}

/** "// TITLE" with the slashes in holo and the words in white. */
export const ftitle = (text: string) =>
  text ? `<h2 class="ftitle"><b>//</b> ${esc(text.toUpperCase())}</h2>` : "";

const value = (r: Readout | undefined) =>
  !r ? NO : r.text === NO || !r.unit ? esc(r.text) : `${esc(r.text)} <span class="un">${esc(r.unit)}</span>`;

const note = (text: string) => (text ? `<p class="fnote">${esc(text)}</p>` : "");

// ---- Client-side clocks: how long the player has been down or out on EVA ----

const since = new Map<string, number>();

/** Notes when the auto page became downed or EVA, so the device can count the time itself. */
export function trackClocks(view: View): void {
  for (const page of ["downed", "eva"] as const) {
    if (view.auto === page) {
      if (!since.has(page)) since.set(page, Date.now());
    } else since.delete(page);
  }
  const hr = num(findIn(view, "heart_rate")?.text);
  if (hr !== undefined) {
    const now = Date.now();
    if (!heart.length || now - heart[heart.length - 1].t >= 500) heart.push({ t: now, v: hr });
    while (heart.length && now - heart[0].t > 120_000) heart.shift();
  }
  trackJump(view);
  page = view.page;
  trackFuel(view);
  trackSession(view);
}

/** m:ss (h:mm:ss past an hour); "hms" always shows hours; "hm" is hours and minutes only. */
export function clock(ms: number, fmt = ""): string {
  const s = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const mm = String(m).padStart(2, "0");
  const ss = String(s % 60).padStart(2, "0");
  if (fmt === "hm") return `${h}:${mm}`;
  return h || fmt === "hms" ? `${h}:${mm}:${ss}` : `${m}:${ss}`;
}

const ticking = (start: number, fmt = "") =>
  `<span data-since="${start}"${fmt ? ` data-fmt="${fmt}"` : ""}>${clock(Date.now() - start, fmt)}</span>`;

/** A counting value: the PC sends when it started; the device fills in the time each second
 *  (from when the page came up, for a PC that doesn't send it). */
function counting(r: Readout): string {
  const page = r.id === "downed_for" ? "downed" : r.id === "eva_time" ? "eva" : "";
  const start = r.since ?? (page ? since.get(page) : undefined);
  return start === undefined ? NO : `<span data-since="${start}">${clock(Date.now() - start)}</span>`;
}

export function shown(r: Readout): string {
  if (r.id === "downed_for" || r.id === "eva_time") return counting(r);
  if (r.id === "session_time") {
    const s = session(page);
    return s ? ticking(s.t, "hm") : NO;
  }
  if (r.id === "session_rate") return sessionNumbers(page).rate;
  return value(r);
}

/** The page on screen, for the values the device works out itself. */
let page = "";

// ---- Work sessions (Mining, Salvage): kept on this device until RESET; never sent anywhere ----

interface Session {
  t: number;
  uec?: number;
  place: string;
}

const SESSION_PAGES = new Set(["mining", "salvage"]);
const sessionKey = (p: string) => `dos-session:${p}`;
let wallet: number | undefined;

function session(p: string): Session | undefined {
  try {
    const raw = localStorage.getItem(sessionKey(p));
    return raw ? (JSON.parse(raw) as Session) : undefined;
  } catch {
    return undefined;
  }
}

function trackSession(view: View): void {
  wallet = num(findIn(view, "uec")?.text);
  if (!SESSION_PAGES.has(view.page)) return;
  const s = session(view.page);
  const place = findIn(view, "location")?.text ?? NO;
  if (!s) {
    localStorage.setItem(sessionKey(view.page), JSON.stringify({ t: Date.now(), uec: wallet, place }));
  } else if (s.uec === undefined && wallet !== undefined) {
    localStorage.setItem(sessionKey(view.page), JSON.stringify({ ...s, uec: wallet }));
  }
}

/** RESET SESSION: the counter starts again from now. The game is not touched. */
export function resetSession(p: string): void {
  localStorage.removeItem(sessionKey(p));
}

const thousands = (n: number) => Math.round(n).toLocaleString("en-US");

function sessionNumbers(p: string): { earned: string; rate: string } {
  const s = session(p);
  if (!s || s.uec === undefined || wallet === undefined) return { earned: NO, rate: NO };
  const delta = wallet - s.uec;
  const hours = (Date.now() - s.t) / 3_600_000;
  return {
    earned: `${delta >= 0 ? "+" : "−"}${thousands(Math.abs(delta))}`,
    rate: hours >= 1 / 60 ? thousands(delta / hours) : NO,
  };
}

// ---- Fuel fill rates (Refuel): from the last 30 s of change ----

const fuelSeen: Record<string, [number, number][]> = {};

function trackFuel(view: View): void {
  const now = Date.now();
  for (const id of ["h2_fuel", "qt_fuel"]) {
    const v = num(findIn(view, id)?.text);
    const list = (fuelSeen[id] ??= []);
    if (v !== undefined) list.push([now, v]);
    while (list.length && now - list[0][0] > 30_000) list.shift();
  }
}

function fillRate(id: string): { rate: string; full: string } {
  const list = fuelSeen[id] ?? [];
  if (list.length < 2) return { rate: NO, full: "" };
  const [t0, v0] = list[0];
  const [t1, v1] = list[list.length - 1];
  const minutes = (t1 - t0) / 60_000;
  const perMin = minutes >= 5 / 60 ? (v1 - v0) / minutes : 0;
  if (perMin < 0.05) return { rate: NO, full: "" };
  return { rate: `+${perMin.toFixed(1)}`, full: `full in ${clock(((100 - v1) / perMin) * 60_000)}` };
}

// ---- Search log marks (Scanning): time, place and heading, on this device only ----

interface Mark {
  n: number;
  t: number;
  place: string;
  heading: string;
}

const MARKS = "dos-marks";

export function marks(): Mark[] {
  try {
    return JSON.parse(localStorage.getItem(MARKS) ?? "[]") as Mark[];
  } catch {
    return [];
  }
}

/** MARK / MARK SPOT: notes where you are now. */
export function addMark(view: View): void {
  const list = marks();
  const n = (list[0]?.n ?? 0) + 1;
  list.unshift({ n, t: Date.now(), place: findIn(view, "location")?.text ?? NO, heading: findIn(view, "heading")?.text ?? NO });
  localStorage.setItem(MARKS, JSON.stringify(list.slice(0, 50)));
}

const hhmm = (t: number) => new Date(t).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false });

// ---- Ping (Scanning): hold to charge, release to send ----

let lastPing: number | undefined;

/** Called when a held ping is let go fully charged and its press goes out. */
export function pinged(): void {
  lastPing = Date.now();
}

/** When the last ping went out from this device. */
export const lastPingAt = () => lastPing;

function findIn(view: View, id: string): Readout | undefined {
  for (const p of view.panels) {
    if (p.kind === "readouts") {
      const r = p.items.find((i) => i.id === id && i.severity !== "no_data");
      if (r) return r;
    }
  }
  return undefined;
}

function num(text: string | undefined): number | undefined {
  if (!text) return undefined;
  const n = Number.parseFloat(text.replace(/,/g, ""));
  return Number.isFinite(n) ? n : undefined;
}

// ---- Heart rate graph (last 2 min, kept on the device) ----

const heart: Point[] = [];
/** Beats per minute between the level lines; the graph is two steps high. */
const HEART_STEPS = [10, 20, 30, 40, 50, 60, 80, 100];

function heartGraph(): string {
  const values = heart.map((p) => p.v);
  // Two beats of room, so a steady pulse doesn't run along the edge.
  const low = values.length ? Math.max(0, Math.min(...values) - 2) : 60;
  const high = values.length ? Math.max(...values) + 2 : 80;
  const base = (step: number) => Math.floor(low / step) * step;
  const step = HEART_STEPS.find((s) => base(s) + 2 * s >= high) ?? 200;
  const levels = [0, 1, 2].map((i) => base(step) + i * step);
  const now = heart[heart.length - 1]?.t ?? Date.now();
  return graphHtml({ points: heart, levels, times: [120, 90, 60, 30, 0], now });
}

// ---- Quantum progress (progress uses the farthest distance seen) ----

let jumpFar = 0;
let jumpDest = "";

const METRES: Record<string, number> = { m: 1, km: 1e3, Mm: 1e6, Gm: 1e9 };

function metres(text: string | undefined): number | undefined {
  const m = text?.match(/^([\d.,]+)\s*(m|km|Mm|Gm)$/);
  return m ? Number.parseFloat(m[1].replace(/,/g, "")) * METRES[m[2]] : undefined;
}

function trackJump(view: View): void {
  const dest = findIn(view, "qt_dest")?.text ?? "";
  const left = metres(findIn(view, "qt_dist")?.text);
  if (dest !== jumpDest) {
    jumpDest = dest;
    jumpFar = 0;
  }
  if (left !== undefined) jumpFar = Math.max(jumpFar, left);
}

function seconds(text: string | undefined): number | undefined {
  if (!text || text === NO) return undefined;
  const parts = text.split(":").map(Number);
  if (parts.some((p) => !Number.isFinite(p))) return undefined;
  return parts.reduce((acc, p) => acc * 60 + p, 0);
}

/** The DoreenOS emblem on the ship-card plate (no ship model yet), in a 40 x 52 box. */
export const PLATE_EMBLEM =
  `<g class="rotor" transform="translate(4.4 1.6) scale(0.3) translate(-8 -8)">` +
  `<polyline points="65.46,21.15 96.37,39.00 96.37,74.70"/><polyline points="23.63,74.70 23.63,39.00 54.54,21.15"/>` +
  `<polyline class="v" points="90.92,84.15 60.00,102.00 29.08,84.15"/>` +
  `<polygon points="60.00,47.00 71.26,53.50 71.26,66.50 60.00,73.00 48.74,66.50 48.74,53.50"/></g>`;

// ---- Building blocks ----

const SEGS = 18;

/** Figma "vital" row: label, 18 segments, value, note. */
function vrow(r: Readout, noteText = "", noteSev: Severity = "normal"): string {
  const b = r.bar;
  const lit = b ? Math.round(Math.min(1, Math.max(0, (b.value - b.min) / (b.max - b.min || 1))) * SEGS) : 0;
  const segs = Array.from({ length: SEGS }, (_, i) => `<i${i < lit ? ' class="lit"' : ""}></i>`).join("");
  return (
    `<div class="vrow" data-l="${level(r.severity, "nominal")}"><span class="k">${esc(r.label)}</span>` +
    `<span class="segs">${segs}</span><span class="v">${value(r)}</span>` +
    `<span class="n" data-l="${level(noteSev, "nominal")}">${esc(noteText)}</span></div>`
  );
}

/** Bar rows with the "note_<field>" readouts that follow them. */
function vrows(items: Readout[]): string {
  let html = "";
  items.forEach((r, i) => {
    if (!r.bar) return;
    const next = items[i + 1];
    const note = next?.id.startsWith("note_") ? next : undefined;
    html += vrow(r, note && note.text !== NO ? note.text : "", note?.severity);
  });
  return `<div class="vrows">${html}</div>`;
}

/** Figma "mini"/"stat": a label over a value. */
function stat(r: Readout, cls = "", sub = ""): string {
  return (
    `<div class="stat ${cls}" data-l="${level(r.severity, "nominal")}"><span class="k">${esc(r.label)}</span>` +
    `<span class="v">${shown(r)}</span>${sub ? `<span class="sub">${esc(sub)}</span>` : ""}</div>`
  );
}

/** "DRAK_IRONCLAD_SCITEM_Seat_Turret_Top_Left" reads "TURRET TOP LEFT": the game sends the seat's
 *  item id, so drop the maker code, the ship name and the item words. */
export function seatName(raw: string): string {
  if (!raw.includes("_")) return raw;
  const words = raw.split("_").filter(Boolean);
  const item = words.findIndex((w) => /^scitem$/i.test(w));
  const rest = (item >= 0 ? words.slice(item + 1) : words.slice(/^[A-Z]{3,4}$/.test(words[0]) ? 2 : 0))
    .filter((w) => !/^(seat|scitem|item|\d{2,})$/i.test(w));
  return (rest.length ? rest : words).join(" ").toUpperCase();
}

/** In space the game sends heading 0 (no north there), so a heading of exactly 0 is left out. */
export const noHeading = (r: Readout) => r.id === "heading" && num(r.text) === 0;

/** Words as the frames show them: breathable YES/NO, the armistice zone ON/OFF. */
export function worded(r: Readout): Readout {
  if (r.severity === "no_data" || r.text === NO) return r;
  if (r.id === "breathable") {
    const ok = BREATHABLE.has(r.text.toUpperCase());
    return { ...r, text: ok ? "YES" : "NO", severity: ok ? "normal" : "danger" };
  }
  if (r.id === "armistice_zone") {
    const on = r.text === "ARMISTICE";
    return { ...r, text: on ? "ON" : "OFF", severity: on ? "normal" : "off" };
  }
  if (r.id === "qt_state" && r.text === "TRAVELING") return { ...r, text: "IN TRAVEL" };
  if (r.id.startsWith("ann_") && r.text === "NOMINAL") return { ...r, text: r.label === "RADAR WARNING" ? "QUIET" : "OK" };
  if (r.id === "seat_name") return { ...r, text: seatName(r.text) };
  if (r.id === "heading") {
    const deg = num(r.text);
    return deg === undefined ? r : { ...r, text: `${Math.round(deg) % 360}°`, unit: "" };
  }
  return r;
}

/** Figma "env"/"rows": severity mark, label, value; 40 px rows with rules between. */
function rows(items: Readout[], normal: Level | ((r: Readout) => Level), labels: Record<string, string> = {}): string {
  const base = (r: Readout) => (typeof normal === "function" ? normal(r) : normal);
  return `<div class="frows">${items
    .map(worded)
    .map(
      (r) =>
        `<div class="frow" data-l="${level(r.severity, base(r))}">${mark(level(r.severity, base(r)))}` +
        `<span class="k">${esc(labels[r.id] ?? r.label)}</span><span class="v">${shown(r)}</span></div>`,
    )
    .join("")}</div>`;
}

const chip = (label: string, on: boolean | null) =>
  `<span class="fchip" data-on="${on === true}">${esc(label)}</span>`;

const chips = (items: Toggle[]) => `<div class="fchips">${items.map((t) => chip(t.button, t.on)).join("")}</div>`;

const get = (items: Readout[], id: string) => items.find((r) => r.id === id);

// ---- Panels ----

const BREATHABLE = new Set(["BREATHABLE", "YES", "ON", "TRUE"]);

/** The helmet verdict from the air readings. */
export function verdict(items: Readout[]): { head: string; sub: string; l: Level } {
  const [air, ...rest] = items;
  const pressure = get(rest, "pressure");
  const known = air && air.severity !== "no_data" && air.text !== NO;
  const ok = known && BREATHABLE.has(air.text.toUpperCase());
  const vacuum = (num(pressure?.text) ?? 1) < 1;
  const head = !known ? "NO DATA" : ok ? "HELMET OFF OK" : vacuum ? "VACUUM · STAY SEALED" : "HAZARDOUS · HELMET ON";
  const sub = !known ? "" : `${ok ? "BREATHABLE" : "NOT BREATHABLE"} · ${value(pressure)}`; // already escaped
  const l: Level = !known ? "nodata" : ok ? "good" : "warning";
  return { head, sub, l };
}

/** Environment: the helmet verdict, then the readings. */
function environment(items: Readout[]): string {
  const { head, sub, l } = verdict(items);
  return (
    ftitle("Environment") +
    `<div class="verdict-box" data-l="${l}">${mark(l)}<div><span class="vh">${head}</span>` +
    `<span class="vs">${sub}</span></div></div>` +
    rows(items.slice(1), "good")
  );
}

function vitals(items: Readout[]): string {
  const minis = items.filter((r) => r.size === "l");
  return (
    ftitle("Vitals") +
    vrows(items) +
    `<hr class="rule"/>` +
    `<div class="minis">${minis.map((r) => stat(r, "mini")).join("")}</div>` +
    heartGraph()
  );
}

function oxygen(items: Readout[]): string {
  const big = items.find((r) => r.size === "xl");
  const left = get(items, "o2_left");
  const minis = items.filter((r) => r.size === "l");
  return (
    ftitle("Oxygen") +
    `<div class="hero">${big ? stat(big, "xl") : ""}${left ? stat(left, "big", "from the last 60 s") : ""}</div>` +
    vrows(items) +
    `<hr class="rule"/>` +
    `<div class="minis">${minis.map((r) => stat(r, "mini", r.id === "rad_dose" ? "this EVA" : "")).join("")}</div>` +
    note("The safe return point leaves the same oxygen for the way back as you used getting here. Change it in Settings.")
  );
}

function downedVitals(items: Readout[]): string {
  const [health, ...rest] = items;
  const down = get(items, "downed_for");
  return (
    ftitle("Vitals") +
    (health ? stat({ ...health, label: "HEALTH" }, "xl danger") : "") +
    vrows(rest) +
    (down ? stat(down, "xl2 danger") : "")
  );
}

/** Your ship as you left it (dashes until it is known). */
function yourShip(items: Readout[], compact: boolean): string {
  const left = get(items, "last_ship_left");
  const name = get(items, "last_ship");
  const maker = get(items, "last_ship_maker");
  const rowItems = items.filter((r) => !["last_ship_left", "last_ship", "last_ship_maker"].includes(r.id));
  const head = `Your ship · left ${left ? left.text : NO}`;
  if (compact) {
    return (
      `<div class="sub-panel">${ftitle(head)}${rows(items.filter((r) => r.id !== "last_ship_left"), "nominal")}` +
      `</div>`
    );
  }
  return (
    ftitle(head) +
    // No ship model yet: the DoreenOS emblem on a plate (Figma "ship card fallback").
    `<div class="ship-top"><svg class="holo" viewBox="0 0 40 52" aria-hidden="true">` +
    PLATE_EMBLEM +
    `<ellipse cx="20" cy="45" rx="18" ry="5"/><ellipse cx="20" cy="45" rx="11" ry="2.6"/></svg>` +
    `<div class="ship-id"><span class="name">${value(name)}</span><span class="maker">${value(maker)}</span></div></div>` +
    rows(rowItems, "nominal")
  );
}

/** Arc thickness of a full shield, and of one that is nearly gone or down (the ring is 300 wide). */
const ARC_FULL = 26;
const ARC_MIN = 3;

/** How a shield value looks: thinner as it drops, red when it is down. No data stays a full, dark arc. */
function arcLook(r: Readout | undefined): { l: Level; width: number } {
  const percent = Number.parseFloat(r?.text ?? "");
  if (!r || r.severity === "no_data" || Number.isNaN(percent)) return { l: "nodata", width: ARC_FULL };
  const share = Math.min(1, Math.max(0, percent / 100));
  return { l: share === 0 ? "danger" : level(r.severity), width: ARC_MIN + (ARC_FULL - ARC_MIN) * share };
}

/** The shield ring (Figma "shield ring"): one arc per face the ship reports. */
export function ring(items: Readout[], size: number): string {
  const total = get(items, "shields");
  const faces = (["shield_front", "shield_right", "shield_back", "shield_left"] as const)
    .map((id, i) => ({ r: get(items, id), angle: i * 90 }))
    .filter((f) => f.r && f.r.severity !== "no_data");
  const two = faces.length === 2;
  const list = faces.length ? faces : [{ r: total, angle: 0 }];
  const span = faces.length === 4 ? 80 : two ? 172 : faces.length ? 350 / faces.length - 6 : 359.9;
  const c = 150;
  const rad = 136;
  const arc = (from: number, to: number) => {
    const p = (a: number) => {
      const t = ((a - 90) * Math.PI) / 180;
      return `${(c + rad * Math.cos(t)).toFixed(2)} ${(c + rad * Math.sin(t)).toFixed(2)}`;
    };
    return `M ${p(from)} A ${rad} ${rad} 0 ${to - from > 180 ? 1 : 0} 1 ${p(to)}`;
  };
  const arcs = list
    .map((f) => {
      const { l, width } = arcLook(f.r);
      return `<path d="${arc(f.angle - span / 2, f.angle + span / 2)}" data-l="${l}" stroke-width="${width.toFixed(1)}"/>`;
    })
    .join("");
  const where = ["top", "right", "bottom", "left"];
  const labels = faces
    .map((f) => `<span class="face ${where[f.angle / 90]}" data-l="${arcLook(f.r).l}">${esc(f.r!.label)} ${esc(f.r!.text)}</span>`)
    .join("");
  return (
    `<div class="ring" style="--ring:${size}px"><svg viewBox="0 0 300 300" aria-hidden="true">${arcs}</svg>${labels}` +
    `<div class="ring-mid"><span class="v">${value(total)}</span><span class="k">SHIELDS</span></div></div>`
  );
}

function shields(page: string, panel: Extract<Panel, { kind: "readouts" }>, view: View): string {
  const hull = get(panel.items, "hull");
  const crew = page === "crew";
  const lamps = crew
    ? `<span class="k ann-k">ANNUNCIATORS</span><div class="fchips">${view.annunciators
        .map((a: Annunciator) => `<span class="fchip" data-sev="${a.severity}">${esc(a.label)}</span>`)
        .join("")}</div>`
    : "";
  return (
    ftitle(panel.title) +
    ring(panel.items, crew ? 240 : 300) +
    (hull ? vrow(hull) : "") +
    lamps
  );
}

export function lamp(name: string, a: Annunciator | undefined, onText: string, offText = "CLEAR"): string {
  const on = !!a && (a.severity === "warning" || a.severity === "danger" || a.severity === "critical");
  const l: Level = !on ? "off" : a!.severity === "warning" ? "warning" : "danger";
  return (
    `<div class="flamp" data-l="${l}"><div class="top">${mark(l)}<span>${name}</span></div>` +
    `<span class="sub">${on ? onText : offText}</span></div>`
  );
}

function threats(page: string, items: Readout[], view: View, extra: Panel[]): string {
  const ann = (id: string) => view.annunciators.find((a) => a.id === id);
  const lamps = `<div class="flamps">${lamp("HIT", ann("ann_hit"), "TAKING HITS")}${lamp("MISSILE", ann("ann_misl"), "INCOMING")}</div>`;
  if (page === "turret") {
    const ready = get(items, "wpn_ready_count");
    const total = get(items, "wpn_total_count");
    return (
      ftitle("Threats") +
      lamps +
      ftitle("Turret guns") +
      `<div class="stat xl-ish"><span class="k">READY</span><span class="v">${value(ready)} / ${value(total)}</span></div>` +
      ""
    );
  }
  const decoys = get(items, "wpn_decoys");
  const noise = get(items, "wpn_noise");
  const speed = get(items, "speed");
  const g = get(items, "g_current");
  const gmax = get(items, "g_max");
  const boost = get(items, "boost_reserves");
  const flight = extra.find((p) => p.id === "flight_chips");
  const ship = view.ship;
  const chipItems = flight?.kind === "toggles" ? flight.items : [];
  const chipHtml =
    chipItems
      .map((t) =>
        t.id === "master_spooled"
          ? chip(`${ship?.mode || NO} · ${t.on ? "SPOOLED" : "SPOOLING"}`, t.on)
          : chip(t.button, t.on),
      )
      .join("");
  const low = (r?: Readout) => (r && r.severity !== "normal" && r.severity !== "no_data" ? "low" : "");
  return (
    ftitle("Threats") +
    lamps +
    ftitle("Countermeasures") +
    `<div class="pair">${decoys ? stat(decoys, "big", low(decoys)) : ""}${noise ? stat(noise, "big", low(noise)) : ""}</div>` +
    ftitle("Flight") +
    `<div class="pair">${speed ? stat(speed, "mid") : ""}${g ? stat(g, "mid", gmax && gmax.text !== NO ? `max ${gmax.text}` : "") : ""}</div>` +
    (boost ? vrow(boost) : "") +
    `<div class="fchips">${chipHtml}</div>`
  );
}

/** A gun row's mark and count: amber only without power, since "not ready" flips between shots. */
function gunRow(name: string, g: Omit<Gun, "name">): string {
  const l: Level = g.unpowered ? "warning" : g.ready === g.fitted ? "good" : "nominal";
  return (
    `<div class="gun" data-l="${l}"${g.in_preset ? "" : ' data-out="true"'}>${mark(l)}<span class="name">${esc(name.toUpperCase())}</span>` +
    `<span class="v">${g.unpowered ? `${g.unpowered} NO POWER` : `${g.ready} / ${g.fitted}`}</span></div>`
  );
}

/** One row per kind of gun, those outside the active preset below the others. More kinds than
 *  `max` fold into a last row with their totals. */
export function gunList(guns: Gun[], max = Infinity): string {
  if (!guns.length) return "";
  const fold = guns.length > max;
  const shown = fold ? guns.slice(0, max - 1) : guns;
  const rest = guns.slice(shown.length);
  const row = (g: Gun) => gunRow(g.name, g);
  const inside = shown.filter((g) => g.in_preset);
  const outside = shown.filter((g) => !g.in_preset);
  const caption = (text: string, right = "") => `<div class="gun-cap"><span class="k">${text}</span><span class="k">${right}</span></div>`;
  const sum = (of: (g: Gun) => number) => rest.reduce((n, g) => n + of(g), 0);
  return (
    `<div class="guns">${caption(guns.every((g) => g.in_preset) ? "GUNS" : "IN PRESET", "READY")}${inside.map(row).join("")}` +
    (outside.length ? caption("NOT IN PRESET") + outside.map(row).join("") : "") +
    (fold
      ? gunRow(`+ ${rest.length} more types`, {
          ready: sum((g) => g.ready),
          fitted: sum((g) => g.fitted),
          unpowered: sum((g) => g.unpowered),
          in_preset: rest.some((g) => g.in_preset),
        })
      : "") +
    `</div>`
  );
}

/** How many gun rows fit over the weapon settings (Figma 216:24914). */
const GUN_ROWS = 5;

function weapons(items: Readout[], extra: Panel[]): string {
  const ready = get(items, "wpn_ready_count");
  const total = get(items, "wpn_total_count");
  const preset = get(items, "wpn_preset_name");
  const settings = extra.find((p) => p.id === "weapon_chips");
  const guns = extra.find((p) => p.kind === "guns");
  return (
    ftitle(`Weapons · preset ${preset && preset.text !== NO ? preset.text : NO}`) +
    `<div class="stat xl-ish"><span class="k">READY</span><span class="v">${value(ready)} / ${value(total)}</span></div>` +
    (guns?.kind === "guns" ? gunList(guns.items, GUN_ROWS) : "") +
    (settings?.kind === "toggles" ? ftitle("Weapon settings") + chips(settings.items) : "")
  );
}

/** How far along a jump is, and the arrival in this device's time. */
export function jumpPercent(items: Readout[]): { percent?: number; arrives: string } {
  const left = metres(get(items, "qt_dist")?.text);
  const secs = seconds(get(items, "qt_eta")?.text);
  return {
    percent: left !== undefined && jumpFar > 0 ? Math.round((1 - left / jumpFar) * 100) : undefined,
    arrives: secs === undefined ? NO : hhmm(Date.now() + secs * 1000),
  };
}

function journey(items: Readout[]): string {
  const state = get(items, "qt_state");
  const from = get(items, "qt_from");
  const to = get(items, "qt_dest");
  const eta = get(items, "qt_eta");
  const { percent: pct, arrives } = jumpPercent(items);
  const word = state?.text === "TRAVELING" ? "IN TRAVEL" : value(state);
  return (
    ftitle("Journey") +
    `<div class="stat qstate"><span class="k">QUANTUM</span><span class="v">${word}</span></div>` +
    `<div class="route"><span>${value(from)}</span><span>${value(to)}</span></div>` +
    `<div class="route-bar"><i style="width:${pct ?? 0}%"></i></div>` +
    `<div class="route-pct">${pct === undefined ? NO : `${pct} %`}</div>` +
    `<div class="pair">${eta ? stat({ ...eta, label: "ETA" }, "big") : ""}` +
    `<div class="stat big"><span class="k">ARRIVES</span><span class="v">${arrives}</span><span class="sub">local time</span></div></div>` +
    ""
  );
}

function you(items: Readout[]): string {
  return (
    ftitle("You") +
    rows(items.filter((r) => !r.bar), "nominal") +
    vrows(items) +
    ""
  );
}

/** What a log entry reads as in the Recent strip: kind word, one line, and whether it's good. */
function recentLine(e: LogEntry): [string, string, boolean] {
  const join = (...p: string[]) => p.filter(Boolean).join(" · ");
  const rest = (prefix: RegExp) => e.title.replace(prefix, "");
  switch (e.kind) {
    case "departed":
      return ["DEPARTED", join(rest(/^Departed\s+/), e.detail), false];
    case "landed": {
      const grade = e.detail.split(" · ")[0] ?? "";
      return ["LANDED", join(rest(/^Landed\s+/), grade), grade === "SMOOTH"];
    }
    case "jump": {
      const [route = "", dist = ""] = e.detail.split(" · ");
      return ["JUMP", join(route, dist), false];
    }
    case "boarded":
      return ["BOARDED", join(rest(/^Boarded\s+/), e.detail), false];
    case "left_ship":
      return ["LEFT SEAT", join(rest(/^Left\s+/), e.detail), false];
    case "contract":
      return ["CONTRACT", e.title, false];
    case "downed":
      return ["DOWNED", join(e.title, e.detail), false];
    case "revived":
      return ["REVIVED", join(e.title, e.detail), true];
  }
}

/** Recent strip (On foot, EVA, Downed, Crew): the session's last events, newest first. */
export function recent(title: string, entries: LogEntry[]): string {
  // Figma: "21:47 · LANDED" over "Teasa Pad 04 · BUTTER".
  const cells = entries.slice(0, 4).map((e) => {
    const [word, line, good] = recentLine(e);
    return (
      `<div class="entry"><span class="k">${hhmm(e.at)} · ${word}</span>` +
      `<span class="t"${good ? ' data-l="good"' : ""}>${esc(line)}</span></div>`
    );
  });
  while (cells.length < 4) cells.push(`<div class="entry"><span class="k">${NO}</span><span class="t">${NO}</span></div>`);
  return ftitle(title || "Recent") + `<div class="recent">${cells.join("")}</div>`;
}

// ---- Mining, Salvage, Scanning, Refuel ----

const LAMPS: Record<string, [string, string, string][]> = {
  mining: [["COOL", "ann_cool", "RUNNING HOT"], ["PWR", "ann_pwr", "POWER LOW"], ["THR", "ann_thr", "THRUSTER FAULT"]],
  salvage: [["COOL", "ann_cool", "RUNNING HOT"], ["PWR", "ann_pwr", "POWER LOW"]],
};

const SAFETY_NOTES: Record<string, string> = {
  salvage: "Salvage heads pull a lot of power. Wreck and hull-scraping data are not in the telemetry, so this page watches your ship.",
};

/** Ship safety: warning lamps, hull and shields, then fuel with its estimates. */
function safety(pageId: string, items: Readout[], view: View): string {
  const lamps = LAMPS[pageId] ?? [];
  const ann = (id: string) => view.annunciators.find((a) => a.id === id);
  const split = items.findIndex((r) => r.id === "h2_fuel");
  return (
    ftitle("Ship safety") +
    `<div class="flamps" style="grid-template-columns:repeat(${lamps.length},1fr)">` +
    lamps.map(([name, id, on]) => lamp(name, ann(id), on, "OK")).join("") +
    `</div>` +
    vrows(items.slice(0, split)) +
    `<div class="gap"></div>` +
    ftitle("Resources") +
    vrows(items.slice(split)) +
    note(SAFETY_NOTES[pageId] ?? "")
  );
}

const STILL_NOTES: Record<string, string> = {
  salvage: "Hold still against the wreck: any drift shows here before you feel it.",
  refuel: "Hold steady while the arm is connected.",
};

/** Hold position / Station keeping: drift in big numbers, then the assists that matter here. */
function still(pageId: string, panel: Extract<Panel, { kind: "readouts" }>, extra: Panel[]): string {
  const items = panel.items;
  const speed = get(items, "speed");
  const alt = get(items, "radar_alt");
  const vsi = get(items, "vsi");
  const chipPanel = extra.find((p) => p.kind === "toggles");
  const chipItems = chipPanel?.kind === "toggles" ? chipPanel.items : [];
  const chipHtml = `<div class="fchips">${chipItems
    .map((t) => chip(t.id === "ifcs_gravity_comp" && t.on ? `${t.button} ON` : t.button, t.on))
    .join("")}</div>`;
  return (
    ftitle(panel.title) +
    (speed ? stat(speed, "big", pageId === "salvage" ? "drift shows here first" : "") : "") +
    (alt ? stat(alt, "big", pageId === "mining" ? "" : "above the surface") : "") +
    (vsi ? stat(vsi, alt ? "mid" : "big") : "") +
    `<div class="${pageId === "refuel" ? "after" : "push"}">${chipHtml}${note(STILL_NOTES[pageId] ?? "")}</div>`
  );
}

/** Session counter: time, aUEC earned and per hour, where it started, and RESET. */
function workSession(pageId: string, title: string): string {
  const s = session(pageId);
  const { earned, rate } = sessionNumbers(pageId);
  const time = s ? ticking(s.t, "hms") : NO;
  return (
    ftitle(title) +
    `<div class="stat big"><span class="k">TIME IN MODE</span><span class="v">${time}</span></div>` +
    `<div class="stat big" data-l="${earned === NO ? "nominal" : "good"}"><span class="k">AUEC SINCE START</span><span class="v">${earned}</span></div>` +
    `<div class="stat mid"><span class="k">AUEC PER HOUR</span><span class="v">${rate}</span></div>` +
    `<div class="stat small"><span class="k">STARTED AT</span><span class="v">${esc((s?.place ?? NO).toUpperCase())}</span>` +
    `<span class="sub">${s ? hhmm(s.t) : ""}</span></div>` +
    `<div class="push"><div class="tbtn fbtn" data-local="reset" data-on="false" data-pressable="true" role="button">RESET SESSION</div>` +
    note(pageId === "mining" ? "" : "Counter only. RESET never touches the game.") +
    `</div>`
  );
}

const MODE_NOTES: Record<string, string> = {
  STEALTH: "lower signature while you search",
  SCM: "normal signature, ready to fight",
  NAV: "loud signature, fast travel",
};

/** Signature: the master mode, then what makes the ship loud. */
function signature(items: Readout[]): string {
  const [mode, ...rest] = items;
  const word = mode && mode.severity !== "no_data" ? mode.text : NO;
  const powered = (r: Readout) =>
    r.id.startsWith("pwr_") && r.severity !== "no_data" ? { ...r, text: r.text === "ON" ? "POWERED" : "OFF", severity: r.text === "ON" ? r.severity : ("off" as Severity) } : r;
  return (
    ftitle("Signature") +
    `<div class="stat big" data-l="${word === "STEALTH" ? "good" : "nominal"}"><span class="k">MASTER MODE</span>` +
    `<span class="v">${esc(word)}</span><span class="sub">${esc(MODE_NOTES[word] ?? "")}</span></div>` +
    rows(rest.filter((r) => !noHeading(r)).map(powered), (r) => (r.id === "speed" || r.id === "heading" ? "nominal" : "good")) +
    note("Scan results are not in the telemetry. This page keeps the ship quiet and the search organised.")
  );
}

/** The ring to hold: charges, then sends the ping on release. */
export function pingRing(view: View): string {
  const button = view.panels.find((p) => p.id === "buttons");
  const t = button?.kind === "toggles" ? button.items.find((i) => i.button === "PING") : undefined;
  const ready = !!t?.pressable && view.game === "connected";
  return (
    `<div class="ping" data-hold="${esc(t?.id ?? "")}" data-ready="${ready}" role="button" style="--p:0">` +
    `<svg viewBox="0 0 240 240" aria-hidden="true"><circle class="disc" cx="120" cy="120" r="112"/>` +
    `<circle class="arc" cx="120" cy="120" r="116" pathLength="100"/></svg>` +
    `<div class="ping-mid"><span class="v">HOLD</span><span class="sub"><span class="idle">${ready ? "TOUCH AND HOLD" : "NO GAME ACTION YET"}</span>` +
    `<span class="c">CHARGING · <b>0</b> %</span></span></div></div>`
  );
}

/** Ping: the ring, and when the last one went out. */
function ping(view: View): string {
  const ago = lastPing ? Math.round((Date.now() - lastPing) / 60_000) : undefined;
  return (
    ftitle("Ping") +
    pingRing(view) +
    note("Hold to charge, release to send. The ping goes out only on your touch, never on its own.") +
    `<div class="stat mid"><span class="k">LAST PING</span><span class="v">${lastPing ? hhmm(lastPing) : NO}</span>` +
    `<span class="sub">${ago === undefined ? "" : ago < 1 ? "just now" : `${ago} min ago`}</span></div>`
  );
}

/** Search log: MARK SPOT and the marks saved on this device, newest first. */
function searchLog(): string {
  const list = marks();
  return (
    ftitle("Search log") +
    `<div class="tbtn fbtn" data-local="mark" data-on="false" data-pressable="true" role="button">MARK SPOT</div>` +
    `<div class="marks">${list
      .map(
        (m) =>
          `<div class="frow">${mark("nominal")}<span class="k">MARK ${m.n}</span>` +
          `<span class="p">${esc(m.place.toUpperCase())}</span><span class="v">${hhmm(m.t)}</span></div>`,
      )
      .join("")}</div>` +
    note("MARK saves the time, place and heading so you can note what you found. It stays in DoreenOS.")
  );
}

/** Fuel: each tank as a big number with how fast it fills, then its bar. */
function fuel(items: Readout[]): string {
  const tank = (r: Readout | undefined, name: string) => {
    if (!r) return "";
    const { rate, full } = fillRate(r.id);
    return (
      `<div class="pair">${stat({ ...r, label: name }, "big")}` +
      `<div class="stat mid" data-l="${rate === NO ? "nominal" : "good"}"><span class="k">FILL RATE</span>` +
      `<span class="v">${rate === NO ? NO : `${rate} <span class="un">%/min</span>`}</span><span class="sub">${esc(full)}</span></div></div>` +
      vrow(r)
    );
  };
  return (
    ftitle("Fuel") +
    tank(get(items, "h2_fuel"), "HYDROGEN") +
    `<div class="gap"></div>` +
    tank(get(items, "qt_fuel"), "QUANTUM") +
    note('Rates come from the last 30 s of fuel change. When the fuel stops rising, the rate shows "—".')
  );
}

/** The Refuel page's ship rows, under its procedure. */
function shipRows(items: Readout[]): string {
  return `<div class="sub-panel">${ftitle("Ship")}${rows(items, (r) => (r.id === "lights" ? "nominal" : "good"))}</div>`;
}

/** Buttons the device handles or lights itself: MARK saves a spot here; the master mode
 *  buttons show which mode is on. Their game actions are still to come. */
export function localButtons(view: View, items: Toggle[]): Toggle[] {
  const mode = view.ship?.mode ?? "";
  return items.map((t) => {
    if (t.id === "todo_mark") return { ...t, pressable: true };
    if (["STEALTH", "NAV", "SCM"].includes(t.button) && mode) {
      const on = t.button === mode;
      return { ...t, on, text: on ? "ON" : "" };
    }
    return t;
  });
}

/** Readiness row (Combat): READINESS n / m, then each check with its mark. */
export function readiness(rows: { text: string; state: string }[]): string {
  const done = rows.filter((r) => r.state === "done").length;
  return (
    `<div class="ready-count"><span class="k">READINESS</span><span class="v">${done} / ${rows.length}</span></div>` +
    rows
      .map((r) => {
        const l: Level = r.state === "done" ? "good" : r.state === "open" ? "warning" : "nodata";
        return `<span class="ready-item" data-l="${l}">${mark(l)}${esc(r.text.toUpperCase())}</span>`;
      })
      .join("")
  );
}

/** Pages drawn from Figma, and the panels each one folds into another panel. */
export const FIGMA_PAGES = new Set([
  "on_foot", "eva", "downed", "combat", "missiles", "turret", "crew", "mining", "salvage", "scanning", "refuel",
]);
export const MERGED: Record<string, Record<string, string[]>> = {
  eva: { procedure: ["your_ship"] },
  combat: { threats: ["flight_chips"], weapons: ["guns", "weapon_chips"] },
  missiles: { threats: ["flight_chips"], weapons: ["guns", "weapon_chips"] },
  mining: { hold: ["hold_chips"] },
  salvage: { station: ["station_chips"] },
  refuel: { station: ["station_chips"], procedure: ["ship"] },
  landed: { power: ["subsystems"], debrief: ["touchdown"] },
  quantum: { log: ["jump_total"] },
};

/** HTML for a Figma page's readouts panel, or undefined to use the generic look. */
export function figmaReadouts(
  page: string,
  panel: Extract<Panel, { kind: "readouts" }>,
  view: View,
  extra: Panel[],
): string | undefined {
  if (!FIGMA_PAGES.has(page)) return undefined;
  const items = panel.items;
  switch (panel.id) {
    case "vitals":
      return page === "downed" ? downedVitals(items) : vitals(items);
    case "oxygen":
      return oxygen(items);
    case "air":
      return environment(items);
    case "your_ship":
      return yourShip(items, page === "eva");
    case "read_out":
      return (
        ftitle(panel.title) +
        rows(items, "nominal") +
        ""
      );
    case "gunner":
      return ftitle(panel.title) + rows(items, "nominal");
    case "shields":
      return shields(page, panel, view);
    case "threats":
      return threats(page, items, view, extra);
    case "weapons":
      return weapons(items, extra);
    case "journey":
      return journey(items);
    case "you":
      return you(items);
    case "safety":
      return safety(page, items, view);
    case "hold":
    case "station":
      return still(page, panel, extra);
    case "session":
      return workSession(page, panel.title);
    case "signature":
      return signature(items);
    case "ping":
      return ping(view);
    case "search_log":
      return searchLog();
    case "fuel":
      return fuel(items);
    case "ship":
      return shipRows(items);
    default:
      return undefined;
  }
}

/** Notes under the procedures of these pages. */
export const PROC_NOTES: Record<string, string> = {
};

/** The status word at the right end of the strip. */
export function pageStatus(view: View): string {
  const page = view.page;
  const words: Record<string, [string, Level]> = {
    on_foot: ["ON FOOT", "nominal"],
    eva: ["EVA", "nominal"],
    downed: ["DOWNED", "danger"],
    turret: ["TURRET", "nominal"],
    crew: ["CREW", "nominal"],
    combat: ["COMBAT", "nominal"],
    missiles: ["MISSILES", "nominal"],
    mining: ["MINING", "nominal"],
    salvage: ["SALVAGE", "nominal"],
    scanning: ["SCANNING", "nominal"],
    refuel: ["REFUELING", "nominal"],
  };
  let [word, l] = words[page] ?? ["", "nominal"];
  const hit = view.annunciators.find((a) => a.id === "ann_hit");
  if ((page === "combat" || page === "missiles") && hit && hit.severity !== "normal" && hit.severity !== "off") {
    [word, l] = ["UNDER FIRE", "warning"];
  }
  return `<span class="fstatus" data-l="${l}">${mark(l)}${word}</span>`;
}
