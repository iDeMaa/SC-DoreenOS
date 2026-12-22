// Screens without live game data (Figma Boot 1:94, Offline 1:96, Not in game 69:3619).
// The tablet keeps what it saw last ("last known"), and when the link or the game went away.
// Session totals and the timeline come from the PC's journal (View.summary); the device keeps
// the latest copy so Offline can show them when the PC is gone.
// Not sent to the device, so left out: the game and SDK versions and the PC's retry count.

import type { Contract, LogEntry, Readout, Ship, Summary, View } from "./protocol";
import { PLATE_EMBLEM, clock, esc, ftitle, mark } from "./pages";
import { motionOff } from "./motion";
import { bar as phoneBar, cell, cells, event, events, isPhone, line, ptitle } from "./phone";

const NO = "—";
/** DoreenOS version, as in the root Cargo.toml. */
const VERSION = "0.3.0";
const KNOWN = "dos-last-known";
const SUMMARY = "dos-summary";
const KEEP = ["location", "location_system", "h2_fuel", "qt_fuel", "hull", "pwr_engines"];

interface Known {
  t: number;
  page: string;
  ship?: Ship;
  items: Record<string, Readout>;
  contract?: Contract;
}

const hhmm = (t: number) => new Date(t).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false });

function summary(): Summary | undefined {
  try {
    const raw = localStorage.getItem(SUMMARY);
    return raw ? (JSON.parse(raw) as Summary) : undefined;
  } catch {
    return undefined;
  }
}

let savedSummary = "";

function known(): Known | undefined {
  try {
    const raw = localStorage.getItem(KNOWN);
    return raw ? (JSON.parse(raw) as Known) : undefined;
  } catch {
    return undefined;
  }
}

// Moments the device notes itself.
let lostAt: number | undefined;
let linkedSince: number | undefined;
let menuSince: number | undefined;
let savedAt = 0;

/** Called with each view: remembers the ship and the place while in the game. */
export function trackKnown(view: View): void {
  if (view.summary) {
    const raw = JSON.stringify(view.summary);
    if (raw !== savedSummary) {
      savedSummary = raw;
      localStorage.setItem(SUMMARY, raw);
    }
  }
  const inGame = view.game === "connected" && view.page !== "not_in_game" && view.page !== "offline";
  if (view.game === "connected") {
    linkedSince ??= Date.now();
    if (lostAt && view.page !== "offline") lostAt = undefined;
  } else {
    if (linkedSince !== undefined) lostAt ??= Date.now();
    linkedSince = undefined;
  }
  if (view.page === "not_in_game") menuSince ??= Date.now();
  else menuSince = undefined;
  if (!inGame || Date.now() - savedAt < 2000) return;
  savedAt = Date.now();
  const before = known();
  const items: Record<string, Readout> = view.ship ? { ...(before?.items ?? {}) } : {};
  for (const p of view.panels) {
    if (p.kind === "readouts") {
      for (const r of p.items) if (KEEP.includes(r.id) && r.severity !== "no_data") items[r.id] = r;
    } else if (p.kind === "toggles") {
      for (const t of p.items) {
        if (KEEP.includes(t.id) && t.on !== null) {
          items[t.id] = { id: t.id, label: t.label, text: t.text, unit: "", severity: "normal" } as Readout;
        }
      }
    }
  }
  const next: Known = { t: savedAt, page: view.page, ship: view.ship, items, contract: view.contract };
  localStorage.setItem(KNOWN, JSON.stringify(next));
}

/** The device lost the PC (or got it back). */
export function noteLink(state: string): void {
  if (state === "live") return;
  lostAt ??= Date.now();
}

// ---- Panels ----

const SEGS = 18;

function bar(label: string, r: Readout | undefined): string {
  const v = r ? Number.parseFloat(r.text) : Number.NaN;
  const lit = Number.isFinite(v) ? Math.round((Math.min(100, Math.max(0, v)) / 100) * SEGS) : 0;
  const l = r && (r.severity === "warning" || r.severity === "danger") ? r.severity : "nominal";
  return (
    `<div class="vrow" data-l="${l}"><span class="k">${esc(label)}</span><span class="segs">` +
    Array.from({ length: SEGS }, (_, i) => `<i${i < lit ? ' class="lit"' : ""}></i>`).join("") +
    `</span><span class="v">${r ? `${esc(r.text)} <span class="un">%</span>` : NO}</span><span class="n"></span></div>`
  );
}

const STATES: Record<string, string> = {
  landed: "LANDED",
  flight: "FLYING",
  approach: "APPROACH",
  quantum: "QUANTUM",
  combat: "COMBAT",
  missiles: "COMBAT",
  on_foot: "ON FOOT",
  eva: "EVA",
  downed: "DOWNED",
};

/** Last known / Where you left off: the ship and place the device saw last. */
function lastKnown(title: string, contractHead: string, contractTail: string, closing: string): string {
  const k = known();
  if (!k) return ftitle(title) + `<p class="fnote">Nothing seen yet. Values appear once the game has sent some.</p>`;
  const ship = k.ship;
  const it = k.items;
  const place = (it.location?.text ?? NO).toUpperCase();
  const system = (it.location_system?.text ?? "").toUpperCase();
  const c = k.contract;
  const left = c?.ends_at_unix_ms ? c.ends_at_unix_ms - k.t : undefined;
  return (
    ftitle(`${title} · ${hhmm(k.t)}`) +
    `<div class="known-top"><svg class="holo big" viewBox="0 0 40 52" aria-hidden="true">` +
    PLATE_EMBLEM +
    `<ellipse cx="20" cy="45" rx="18" ry="5"/><ellipse cx="20" cy="45" rx="11" ry="2.6"/></svg>` +
    `<div class="known-id"><span class="name">${esc((ship?.name ?? "ON FOOT").toUpperCase())}</span>` +
    `<span class="maker">${esc([ship?.maker, ship?.role].filter((s) => s && s !== NO).join(" · ").toUpperCase())}</span>` +
    `<span class="k">LOCATION</span><span class="place">${esc(place)}</span><span class="maker">${esc(system)}</span>` +
    `<div class="known-trio"><div><span class="k">MODE</span><span class="v">${esc(ship?.mode || NO)}</span></div>` +
    `<div><span class="k">STATE</span><span class="v">${esc(STATES[k.page] ?? NO)}</span></div>` +
    (ship ? `<div><span class="k">ENGINES</span><span class="v">${esc(it.pwr_engines?.text ?? NO)}</span></div>` : "") +
    `</div></div></div>` +
    (ship ? `<div class="vrows">${bar("H2", it.h2_fuel)}${bar("Q FUEL", it.qt_fuel)}${bar("HULL", it.hull)}</div>` : "") +
    (c
      ? `<div class="known-contract"><span class="k">${contractHead}</span>` +
        `<span class="t">${esc([c.title, c.objective].filter(Boolean).join(" · "))}</span>` +
        (left && left > 0 ? `<span class="sub">${clock(left)} ${contractTail}</span>` : "") +
        `</div>`
      : "") +
    `<p class="fnote push">${closing}</p>`
  );
}

/** Session totals (Figma: PLAY TIME, FLIGHTS, JUMPS over DISTANCE, AUEC, BEST LANDING). */
function sessionStats(title: string, s: Summary | undefined): string {
  const cell = (k: string, v: string | undefined, l = "") =>
    `<div class="stat mid"${l ? ` data-l="${l}"` : ""}><span class="k">${k}</span><span class="v">${v ? esc(v) : NO}</span></div>`;
  const range = s ? `${hhmm(s.started)} – ${hhmm(s.ended)}` : NO;
  const best = s?.best_landing;
  return (
    ftitle(`${title} · ${range}`) +
    `<div class="stats6">${cell("PLAY TIME", s?.play)}${cell("FLIGHTS", s && String(s.flights))}${cell("JUMPS", s && String(s.jumps))}` +
    `${cell("DISTANCE", s && `${s.distance} ${s.distance_unit}`)}${cell("AUEC", s?.uec, s?.uec_severity === "good" ? "good" : s?.uec_severity === "danger" ? "danger" : "")}` +
    `${cell("BEST LANDING", best, gradeLevel(best))}</div>`
  );
}

const gradeLevel = (g: string | undefined) => (g === "SMOOTH" ? "good" : g === "ROUGH" ? "warning" : g === "HARD" ? "danger" : "");

// Small line glyphs for the timeline rows (Figma), 16 px.
const GLYPH: Record<string, string> = {
  pulse: `<path d="M1 8h4l2-4 3 8 2-4h3"/>`,
  landed: `<path d="M8 1v8M5 6l3 3 3-3M3 12h10M5 15h6"/>`,
  departed: `<path d="M5 15V4M2 7l3-3 3 3M11 15V4M8 7l3-3 3 3"/>`,
  jump: `<path d="M8 1l1.5 5.5L15 8l-5.5 1.5L8 15l-1.5-5.5L1 8l5.5-1.5z"/>`,
};
const glyph = (k: string) =>
  GLYPH[k] ? `<svg class="gl" viewBox="0 0 16 16" aria-hidden="true">${GLYPH[k]}</svg>` : `<svg class="gl" viewBox="0 0 16 16" aria-hidden="true"><circle cx="8" cy="8" r="2.5"/></svg>`;

/** One timeline row: what happened on the left, its numbers on the right. */
function tlRow(at: number, kind: string, what: string, right = "", l = ""): string {
  return (
    `<div class="tl"${l ? ` data-l="${l}"` : ""}><span class="tm">${hhmm(at)}</span>${glyph(kind)}` +
    `<span class="t">${esc(what)}</span><span class="r">${esc(right)}</span></div>`
  );
}

function entryRow(e: LogEntry): string {
  const rest = (prefix: RegExp) => e.title.replace(prefix, "");
  const parts = e.detail ? e.detail.split(" · ") : [];
  switch (e.kind) {
    case "landed": {
      const grade = parts[0] ?? "";
      const row = tlRow(e.at, "landed", `Landed · ${rest(/^Landed\s+/)}`, parts.slice(0, 2).join(" · "));
      return row.replace('class="r"', `class="r" data-l="${gradeLevel(grade)}"`);
    }
    case "departed":
      return tlRow(e.at, "departed", `Departed · ${rest(/^Departed\s+/)}`);
    case "jump":
      return tlRow(e.at, "jump", `Jump · ${parts[0] ?? ""}`, parts.slice(1, 3).join(" · "));
    case "boarded":
      return tlRow(e.at, "boarded", `Boarded · ${rest(/^Boarded\s+/)}`, e.detail);
    case "left_ship":
      return tlRow(e.at, "left_ship", `Left seat · ${rest(/^Left\s+/)}`, e.detail);
    case "contract":
      return tlRow(e.at, "contract", `Contract · ${e.title}`);
    default:
      return tlRow(e.at, e.kind, e.title, e.detail);
  }
}

/** The session's events, newest first, under a device row (link lost or logged out). */
function timeline(title: string, s: Summary | undefined, top: string, rows: number): string {
  const lines = [top];
  for (const e of s?.log ?? []) if (lines.length < rows) lines.push(entryRow(e));
  if (s && lines.length < rows) lines.push(tlRow(s.started, "pulse", s.first_ship ? `Session start · ${s.first_ship}` : "Session start"));
  return ftitle(title) + `<div class="timeline">${lines.join("")}</div>`;
}

const panel = (id: string, html: string) =>
  `<section class="panel fig" data-id="${id}"><i class="bracket tl"></i><i class="bracket br"></i>${html}</section>`;

/** Offline: the PC or the game went away. */
export function offlineHtml(pcLost: boolean): string {
  if (isPhone()) return phoneOffline(pcLost);
  const sum = summary();
  const t = lostAt ?? Date.now();
  const mins = Math.floor((Date.now() - t) / 60_000);
  const reason = pcLost
    ? "The PC stopped answering · DoreenOS or the PC may be off"
    : "Game closed or crashed · the stream stopped without a goodbye";
  const link =
    `<div class="link-head"><div>${ftitle("Link")}<div class="lost-word">LINK LOST</div>` +
    `<div class="lost-when">${hhmm(t)} · ${mins < 1 ? "just now" : `${mins} min ago`}</div></div>` +
    `<div class="tbtn fbtn retry" data-retry="true" data-on="false" data-pressable="true" role="button">RETRY NOW</div></div>` +
    `<div class="frow plain">${mark("warning")}<span class="k">${reason}</span></div>` +
    `<div class="frow plain mono">${mark("nominal")}<span class="k">${pcLost ? "AUTO-RETRY UP TO EVERY 5 s" : "THE PC RETRIES ON ITS OWN"}</span></div>`;
  return (
    `<div class="col">${panel("link", link)}${panel(
      "last_known",
      lastKnown("Last known", "CONTRACT AT LINK LOSS", "WAS LEFT WHEN THE LINK DROPPED", "Values froze when the link dropped. They update once the game answers."),
    )}</div>` +
    `<div class="col">${panel("session", sessionStats("Session", sum))}${panel(
      "timeline",
      timeline("Session timeline", sum, tlRow(t, "pulse", "Link lost", pcLost ? "PC lost" : "game closed", "danger"), 8),
    )}</div>`
  );
}

/** Not in game: linked, but on the menu or loading. */
export function notInGameHtml(): string {
  if (isPhone()) return phoneNotInGame();
  const sum = summary();
  const since = menuSince ?? Date.now();
  const game =
    ftitle("Game") +
    `<div class="lost-word menu">IN THE MENUS</div><div class="lost-when">Linked · waiting for you to spawn</div>` +
    `<div class="frow plain">${mark("nominal")}<span class="k">In menu <span data-since="${since}">${clock(Date.now() - since)}</span></span></div>` +
    `<div class="frow plain mono">${mark("nominal")}<span class="k">LINKED SINCE ${linkedSince ? hhmm(linkedSince) : NO}</span></div>`;
  return (
    `<div class="col">${panel("game", game)}${panel(
      "last_known",
      lastKnown("Where you left off", "CONTRACT AT LOGOUT", "WAS LEFT AT LOGOUT", "From your last session. Your spawn point may differ."),
    )}</div>` +
    `<div class="col">${panel("session", sessionStats("Last session", sum))}${panel(
      "timeline",
      timeline("Last session timeline", sum, sum ? tlRow(sum.ended, "pulse", "Logged out", known()?.items.location?.text ?? "") : "", 7),
    )}</div>`
  );
}

// ---- The same two on a phone (Figma 182:14199, 182:14449) ----

const phonePanel = (html: string, tone = "") =>
  `<section class="panel ph" data-alert="${tone}"><i class="bracket tl"></i><i class="bracket br"></i>${html}</section>`;

function phoneKnown(title: string): string {
  const k = known();
  if (!k) return phonePanel(ptitle(title) + `<p class="p-none">Nothing seen yet</p>`);
  const it = k.items;
  const fuel = (label: string, r: Readout | undefined) => {
    const l = r && (r.severity === "warning" || r.severity === "danger") ? r.severity : "";
    return phoneBar(label, r ? `${esc(r.text)} %` : NO, r ? Number.parseFloat(r.text) / 100 : undefined, l);
  };
  return phonePanel(
    ptitle(`${title} · ${hhmm(k.t)}`) +
      `<div class="p-name">${esc(k.ship?.name ?? "On foot")}</div>` +
      cells([
        cell("PLACE", esc((it.location?.text ?? NO).toUpperCase())),
        cell("MODE", esc(k.ship?.mode || NO)),
        cell("ENGINES", esc(it.pwr_engines?.text ?? NO)),
      ]) +
      (k.ship ? fuel("H2", it.h2_fuel) + fuel("Q FUEL", it.qt_fuel) + fuel("HULL", it.hull) : ""),
  );
}

function phoneSession(s: Summary | undefined): string {
  const uec = s?.uec_severity === "good" || s?.uec_severity === "danger" ? s.uec_severity : "";
  return phonePanel(
    ptitle("Session") +
      cells([
        cell("PLAY TIME", s ? esc(s.play) : NO),
        cell("FLIGHTS", s ? String(s.flights) : NO),
        cell("JUMPS", s ? String(s.jumps) : NO),
        cell("DISTANCE", s ? `${esc(s.distance)} ${esc(s.distance_unit)}` : NO),
        cell("aUEC", s?.uec ? esc(s.uec) : NO, uec).replace('"k"', '"k nocase"'),
        cell("BEST", s?.best_landing ? esc(s.best_landing) : NO, gradeLevel(s?.best_landing)),
      ]),
  );
}

const phoneTimeline = (s: Summary | undefined, first: { at: number; what: string; detail: string; l?: string } | undefined) =>
  phonePanel(ptitle("Timeline") + events([...(first ? [first] : []), ...(s?.log ?? []).slice(0, 7).map(event)], "Nothing logged yet"));

function phoneOffline(pcLost: boolean): string {
  const s = summary();
  const t = lostAt ?? Date.now();
  const mins = Math.floor((Date.now() - t) / 60_000);
  return (
    phonePanel(
      ptitle("Link") +
        `<div class="p-lost">LINK LOST</div><div class="p-when">${hhmm(t)} · ${mins < 1 ? "just now" : `${mins} min ago`}</div>` +
        `<p class="p-text">${
          pcLost
            ? "The PC stopped answering. It may be off or asleep. This device keeps retrying on its own."
            : "The game closed or stopped sending. The PC keeps retrying on its own."
        }</p>`,
      "warning",
    ) +
    `<div class="p-group"><div class="rail-row"><div class="tbtn" data-retry="true" data-on="false" data-pressable="true" role="button"><span>RETRY NOW</span></div></div></div>` +
    phoneKnown("Last known") +
    phoneSession(s) +
    phoneTimeline(s, { at: t, what: "Link lost", detail: pcLost ? "PC lost" : "game closed", l: "danger" })
  );
}

function phoneNotInGame(): string {
  const s = summary();
  const since = menuSince ?? Date.now();
  return (
    phonePanel(
      ptitle("Game") +
        `<div class="p-name">In the menus</div>` +
        line("IN MENU", `<span data-since="${since}">${clock(Date.now() - since)}</span>`, "nominal") +
        line("LINKED SINCE", linkedSince ? hhmm(linkedSince) : NO, "good"),
    ) +
    phoneKnown("Where you left off") +
    phoneSession(s) +
    phoneTimeline(s, s && { at: s.ended, what: "Logged out", detail: "game in the menus" })
  );
}

// ---- Boot ----

/** The DoreenOS emblem (Rotor Tri: three steel arcs, violet base, hexagon core), with the logo
 *  kit's boot animation: the arcs fly in, the ring turns once, the core lights up. */
const EMBLEM =
  `<svg class="boot-emblem dos-boot" viewBox="8 8 104 104" aria-hidden="true"><g class="dos-ring">` +
  `<polyline class="dos-arc dos-arc-r" points="65.46,21.15 96.37,39.00 96.37,74.70"/>` +
  `<polyline class="dos-arc dos-arc-l" points="23.63,74.70 23.63,39.00 54.54,21.15"/>` +
  `<polyline class="v dos-arc dos-arc-v" points="90.92,84.15 60.00,102.00 29.08,84.15"/></g>` +
  `<polygon class="dos-core" points="60.00,47.00 71.26,53.50 71.26,66.50 60.00,73.00 48.74,66.50 48.74,53.50"/></svg>`;

/** A row of alien glyphs under the wordmark (decoration; Figma also uses placeholder strokes). */
const GLYPHS = (() => {
  const shapes = [
    "M2 2h10M7 2v14M3 8l8 6", "M2 2l10 14M12 2 2 16", "M3 2v14h9M7 6h5", "M2 3h10v13M2 9h6",
    "M7 2 2 16M7 2l5 14M4 10h6", "M7 2 12 9 7 16 2 9Z", "M2 6h10M2 12h10M7 2v14", "M12 3 3 9l9 6",
  ];
  const lit = new Set([2, 7, 13]);
  const out = Array.from({ length: 16 }, (_, i) =>
    `<path transform="translate(${i * 22} 0)"${lit.has(i) ? ' class="lit"' : ""} d="${shapes[i % shapes.length]}"/>`,
  ).join("");
  return `<svg class="boot-glyphs" viewBox="0 0 344 18" aria-hidden="true">${out}</svg>`;
})();

export interface BootState {
  paired: boolean;
  pc: boolean;
  game: boolean;
  stream: boolean;
  actions: number;
}

/** Boot sequence: what the device has seen so far, in order. */
export function bootHtml(s: BootState, version: string): string {
  const phone = isPhone();
  const steps: [string, boolean, string, string][] = phone
    ? [
        ["SETTINGS", true, "loaded", "pending"],
        ["PC LINK", s.pc, "connected", "connecting …"],
        ["PAIRING", s.paired && s.pc, "accepted", "pending"],
        ["GAME LINK", s.game, "connected", "waiting …"],
        ["STREAM", s.stream, "receiving", "starting …"],
        ["ACTIONS", s.stream, `${s.actions} ready`, "pending"],
      ]
    : [
    ["SETTINGS", s.paired, "paired device", "pending"],
    ["FIELD CATALOG", s.pc, "from the PC", "pending"],
    ["TELEMETRY LINK", s.game, "127.0.0.1:2942", "pending"],
    ["PASSPHRASE", s.game, "accepted", "pending"],
    ["STREAM", s.stream, "receiving", "starting …"],
    ["ACTIONS", s.stream, `${s.actions} ready`, "pending"],
    ["VERSION CHECK", s.pc, "protocol ok", "pending"],
  ];
  const done = steps.filter(([, ok]) => ok).length;
  const firstOpen = steps.findIndex(([, ok]) => !ok);
  const lit = Math.round((done / steps.length) * 40);
  return (
    `<div class="boot-logo">${EMBLEM}<div class="boot-name">D<small>OREEN</small><b>OS</b></div>` +
    `<div class="boot-sub">D<small>OREEN</small> S<small>YSTEMS</small></div>${GLYPHS}</div>` +
    `<section class="panel fig boot-panel"><i class="bracket tl"></i><i class="bracket br"></i>${ftitle("Boot sequence")}<ol class="boot-steps">` +
    steps
      .map(([name, ok, okText, waitText], i) => {
        const l = ok ? "good" : i === firstOpen ? "nominal" : "off";
        return (
          `<li data-l="${l}"><span class="n">${String(i + 1).padStart(2, "0")}</span>${mark(l)}<span class="t">${name}</span>` +
          `<span class="v">${ok ? okText : i === firstOpen ? waitText : "pending"}</span></li>`
        );
      })
      .join("") +
    `</ol></section>` +
    (phone
      ? `<section class="panel ph boot-link"><i class="bracket tl"></i><i class="bracket br"></i>${phoneBar(done === steps.length ? "LINKED" : "LINKING", `${done} / ${steps.length}`, done / steps.length)}</section>`
      : "") +
    `<div class="boot-bar"><div class="boot-head"><span>${done === steps.length ? "LINKED" : "CONNECTING"}</span><span>${done} / ${steps.length}</span></div>` +
    `<div class="boot-segs">${Array.from({ length: 40 }, (_, i) => `<i${i < lit ? ' class="lit"' : ""}></i>`).join("")}</div></div>` +
    `<p class="boot-hint">Hand-off to the context page about 1.5 s after LINKED · tap to skip</p>` +
    `<footer class="boot-foot"><span>DOREENOS ${esc(version)}</span><span>UNOFFICIAL FAN PROJECT · MADE BY THE COMMUNITY</span></footer>`
  );
}

// ---- Boot screen controller: shown at start, hands off 1.5 s after the stream starts ----

const boot: BootState = { paired: true, pc: false, game: false, stream: false, actions: 0 };
let bootStart = 0;
let pcSince = 0;
let streamSince = 0;
let bootTimer: number | undefined;

function bootEl(): HTMLElement | null {
  return document.getElementById("boot");
}

function drawBoot(): void {
  const el = bootEl();
  if (!el || el.hidden) return;
  const html = bootHtml(boot, VERSION);
  if (el.dataset.html === html) return;
  el.dataset.html = html;
  const logo = el.querySelector(":scope > .boot-logo");
  if (!logo) {
    el.innerHTML = html;
    return;
  }
  // Keep the logo in place, so a new boot step doesn't restart its animation.
  const next = document.createElement("template");
  next.innerHTML = html;
  // Not `:scope >` here: in a template's fragment it matches nothing, and the logo doubled.
  [...next.content.children].find((child) => child.classList.contains("boot-logo"))?.remove();
  for (const child of [...el.children]) if (child !== logo) child.remove();
  el.append(next.content);
}

/** Ends the boot screen (also on a tap). */
export function endBoot(): void {
  const el = bootEl();
  if (!el || el.hidden) return;
  el.hidden = true;
  delete document.body.dataset.boot;
  window.clearInterval(bootTimer);
}

/** Starts the boot screen. */
export function startBoot(): void {
  const el = bootEl();
  // Reduce motion (Settings › Display) skips the boot sequence.
  if (!el || motionOff()) return;
  bootStart = Date.now();
  el.hidden = false;
  document.body.dataset.boot = "true";
  el.addEventListener("pointerup", endBoot, { once: true });
  drawBoot();
  bootTimer = window.setInterval(() => {
    const now = Date.now();
    // Linked and streaming: hand off. Linked but no game, or no PC at all: show the reason.
    if (boot.stream && now - streamSince > 1500) endBoot();
    else if (boot.pc && !boot.game && now - pcSince > 4000) endBoot();
    else if (!boot.pc && now - bootStart > 8000) endBoot();
  }, 250);
}

export function bootLink(state: string): void {
  if (state === "live" && !boot.pc) {
    boot.pc = true;
    pcSince = Date.now();
  }
  drawBoot();
}

export function bootView(view: View): void {
  boot.game = view.game === "connected";
  if (boot.game && !boot.stream) {
    boot.stream = true;
    streamSince = Date.now();
  }
  boot.actions = view.panels.reduce((n, p) => n + (p.kind === "toggles" ? p.items.filter((t) => t.pressable).length : 0), 0);
  drawBoot();
}
