// The four ship pages drawn per Figma (Flight 195:16884 / 195:17567, Approach 194:15720, Landed
// 1:110, Quantum 194:16191 / 194:16675), with some changes: no icons on buttons, no "ready" buttons, the VSI
// gauge, phases ribbon, SPOOL / CALIB bars, drop-out and fuel plan kept as they were.

import { graphHtml } from "./graph";
import type { LogEntry, Panel, Readout, View } from "./protocol";
import { barHtml, cellHtml, esc, railHtml, title, unit } from "./render";

type Readouts = Extract<Panel, { kind: "readouts" }>;

export const SHIP_PAGES = new Set(["flight", "approach", "landed", "quantum"]);

const NO = "—";
const get = (items: Readout[], id: string) => items.find((r) => r.id === id);
const val = (r: Readout | undefined) => (r ? `${esc(r.text)}${unit(r)}` : NO);
const known = (r: Readout | undefined) => !!r && r.text !== "" && !/^[-—]+$/.test(r.text) && r.severity !== "no_data";
const hhmm = (t: number) => {
  const d = new Date(t);
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
};

/** A value under its label, in a row of three (Fuel & range, the debrief). */
const stat = (r: Readout | undefined, label?: string) =>
  `<div class="sstat" data-sev="${r?.severity ?? "no_data"}"><span class="k${/[a-z]/.test(label ?? r?.label ?? "") ? " nocase" : ""}">` +
  `${esc(label ?? r?.label ?? "")}</span><span class="v">${val(r)}</span></div>`;

/** The page's main number (Figma 1 Main numbers): its label, the number large with its unit small,
 *  and one line under it. Long numbers step down a size so they stay in their column. */
function mainNumber(
  m: { label: string; text: string; unit?: string; sev?: string; note?: string; fits: number },
  beside = "",
): string {
  const [, about = "", number] = /^(≈\s*)?(.*)$/.exec(m.text)!;
  return (
    `<div class="mainno" data-sev="${m.sev ?? "normal"}"><span class="k">${esc(m.label)}</span>` +
    `<div class="big${number.length > m.fits ? " long" : ""}">${about ? "<small>≈</small>" : ""}<span class="v">${esc(number)}</span>` +
    `${m.unit ? `<small>${esc(m.unit)}</small>` : ""}</div>` +
    `<span class="note">${m.note ?? ""}</span>${beside}</div>`
  );
}

/** HTML for a panel of a ship page, or undefined for the generic look. */
export function shipPanelHtml(view: View, panel: Panel, extra: Panel[]): string | undefined {
  if (!SHIP_PAGES.has(view.page)) return undefined;
  const page = view.page;
  if (panel.kind === "log") {
    if (page === "approach") return landingLog(panel.title, panel.entries);
    if (page === "quantum") return jumpLog(view, panel.title, panel.entries, extra);
    return timeline(panel.title, panel.entries, page === "flight");
  }
  if (panel.kind === "toggles" && page === "landed" && panel.id === "power") {
    const subs = extra.find((p) => p.id === "subsystems");
    return title(panel.title) + railHtml(page, panel.items) + (subs?.kind === "readouts" ? subsystems(subs.items) : "");
  }
  if (panel.kind !== "readouts") return undefined;
  const items = panel.items;
  switch (`${page}:${panel.id}`) {
    case "flight:fuel":
      return fuelRange(panel);
    case "flight:session":
      return title(panel.title) + `<div class="cells two">${items.map(cellHtml).join("")}</div>`;
    case "approach:profile":
      return profile(view, panel);
    case "landed:ship":
      return shipCard(items);
    case "landed:readiness":
      return readiness(panel);
    case "landed:debrief":
      return debrief(panel);
    case "quantum:jump":
      return jump(view, items);
    case "quantum:drive":
      return drive(view, panel);
    default:
      return undefined;
  }
}

// ---- Flight ----

/** Range, or hydrogen left while the PC can't work a range out (no burn, or too little data). */
export function flightMain(range: Readout | undefined, h2: Readout | undefined, burn: Readout | undefined) {
  const sev = h2?.severity ?? "no_data";
  if (known(range)) return { label: "RANGE", text: range!.text, unit: range!.unit, sev };
  const idle = known(burn) && num(burn) === 0;
  return { label: "HYDROGEN", text: known(h2) ? h2!.text : NO, unit: known(h2) ? h2!.unit : "", sev, note: idle ? "NOT BURNING" : "" };
}

/** The main number, then both tanks: percent, bar and one fact each. */
function fuelRange(panel: Readouts): string {
  const g = (id: string) => get(panel.items, id);
  const main = flightMain(g("range"), g("h2_fuel"), g("burn_rate"));
  const left = g("time_to_empty");
  const jumps = g("qt_jumps_left");
  const tank = (r: Readout | undefined, label: string, fact: string) =>
    r ? `<div class="tank">${barHtml({ ...r, label })}<span class="note">${fact}</span></div>` : "";
  return (
    title(panel.title) +
    `<div class="fuel-cols">${mainNumber({ ...main, note: main.note ?? (known(left) ? `${esc(left!.text)} to empty` : ""), fits: 4 })}` +
    `<div class="tanks">${tank(g("h2_fuel"), "H2", val(g("burn_rate")))}` +
    `${tank(g("qt_fuel"), "QT", known(jumps) ? `${esc(jumps!.text)} jumps left` : NO)}</div></div>`
  );
}

/** Travel log: time, a dot on a rail, then what happened and its details. */
function timeline(name: string, entries: LogEntry[], all: boolean): string {
  return (
    title(name) +
    // Opens the logbook (src/picker.ts).
    (all ? `<button class="all-entries" type="button" data-logbook>ALL ENTRIES&nbsp;&nbsp;›</button>` : "") +
    (entries.length
      ? `<ol class="tline">${entries
          .map(
            (e) =>
              `<li data-kind="${e.kind}"><span class="tm">${hhmm(e.at)}</span><svg class="rail" aria-hidden="true"><rect/><circle/></svg>` +
              `<div class="ev"><span class="tt">${esc(e.title)}</span>` +
              (e.detail ? `<span class="td">${esc(e.detail)}</span>` : "") +
              `</div></li>`,
          )
          .join("")}</ol>`
      : `<p class="empty">Nothing logged this session</p>`)
  );
}

// ---- Approach ----

/** Radar altitude and speed over the last 60 s, sampled from the views (newest last). */
const trace: { t: number; v: number; speed: number }[] = [];
const SPAN = 60_000;
const MARKS = [100, 50, 30, 10];

const num = (r: Readout | undefined) => {
  const n = r ? Number.parseFloat(r.text.replace(/,/g, "")) : NaN;
  return Number.isFinite(n) ? n : undefined;
};

/** Notes the approach trace; called on every view. */
export function trackApproach(view: View): void {
  const now = Date.now();
  while (trace.length && now - trace[0].t > SPAN) trace.shift();
  if (view.page !== "approach") return;
  const summary = view.panels.find((p) => p.id === "summary");
  if (summary?.kind !== "readouts") return;
  const alt = num(get(summary.items, "radar_alt"));
  const speed = num(get(summary.items, "speed"));
  if (alt === undefined) return;
  if (trace.length && now - trace[trace.length - 1].t < 250) return;
  trace.push({ t: now, v: alt, speed: speed ?? NaN });
}

/** Time to touchdown and predicted grade over the altitude graph (by design). */
function profile(view: View, panel: Readouts): string {
  const ttd = get(panel.items, "time_to_touchdown");
  const grade = get(panel.items, "predicted_grade");
  return (
    title(panel.title) +
    `<div class="pfacts"><div class="pfact"><span class="k">TIME TO TOUCHDOWN</span><span class="v big">${val(ttd)}</span></div>` +
    `<div class="pfact" data-sev="${grade?.severity ?? "no_data"}"><span class="k">PREDICTED GRADE</span>` +
    `<span class="v big grade">${val(grade)}</span></div></div>` +
    graph(view)
  );
}

/** Altitude steps between the grid lines; the graph is four steps high. */
const ALT_STEPS = [10, 15, 25, 50, 100, 150, 250, 500, 1000, 2500, 5000];
const ALT_LINES = 4;
/** Time lines, in seconds before now. */
const TIME_LINES = [60, 45, 30, 15, 0];

/** The altitude graph, marked where the speed first fell below 100, 50, 30 and 10 m/s. */
function graph(view: View): string {
  const points = view.page === "approach" ? trace : [];
  const highest = Math.max(0, ...points.map((p) => p.v));
  const step = ALT_STEPS.find((s) => s * ALT_LINES >= highest) ?? Math.ceil(highest / ALT_LINES / 1000) * 1000;
  const marks = MARKS.flatMap((m) => {
    const i = points.findIndex((p, k) => k > 0 && points[k - 1].speed >= m && p.speed < m);
    return i < 0 ? [] : [{ p: points[i], label: `${m} m/s` }];
  });
  const levels = Array.from({ length: ALT_LINES + 1 }, (_, i) => i * step);
  return graphHtml({ points, levels, times: TIME_LINES, now: Date.now(), unit: " m", marks });
}

const GRADE_SEV: Record<string, string> = { SMOOTH: "good", ROUGH: "warning", HARD: "danger" };

/** "ROUGH · -5.5 m/s · 1.3 G" → grade, the rest without a G the game didn't send. */
function landing(e: LogEntry): { place: string; grade: string; rest: string; vsi: number } {
  const [grade = "", ...rest] = e.detail.split(" · ");
  const vsi = Number.parseFloat(rest[0] ?? "");
  return {
    place: e.title.replace(/^Landed\s+/, ""),
    grade,
    rest: rest.filter((p) => p !== "0.0 G").join(" · "),
    vsi,
  };
}

/** Landing log strip: the last three landings, then the count, average and best. */
function landingLog(name: string, entries: LogEntry[]): string {
  const all = entries.map(landing);
  const cells = all.slice(0, 3).map(
    (l, i) =>
      `<div class="lcell"><span class="tm">${hhmm(entries[i].at)}</span><div class="ev"><span class="tt">${esc(l.place.toUpperCase())}</span>` +
      `<span class="td">${esc(l.rest)}</span></div><span class="lg" data-sev="${GRADE_SEV[l.grade] ?? "normal"}">${esc(l.grade)}</span></div>`,
  );
  const vsis = all.map((l) => l.vsi).filter(Number.isFinite);
  const avg = vsis.length ? (vsis.reduce((a, b) => a + b, 0) / vsis.length).toFixed(1) : NO;
  const order = ["SMOOTH", "ROUGH", "HARD"];
  const best = all.map((l) => l.grade).sort((a, b) => order.indexOf(a) - order.indexOf(b))[0];
  return (
    title(name) +
    `<div class="lstrip">${cells.length ? cells.join("") : `<p class="empty">No landings this session</p>`}` +
    `<div class="lsum"><span class="k nocase">${all.length} LANDING${all.length === 1 ? "" : "S"} · AVG ${avg}${vsis.length ? " m/s" : ""}</span>` +
    `<span class="v" data-sev="${best ? GRADE_SEV[best] ?? "normal" : "no_data"}">${best ? `BEST ${esc(best)}` : NO}</span></div></div>`
  );
}

// ---- Landed ----

function shipCard(items: Readout[]): string {
  const g = (id: string) => get(items, id);
  const line = (r: Readout | undefined) => (known(r) ? esc(r!.text) : NO);
  return (
    title("Ship") +
    `<div class="scard"><span class="sname">${line(g("veh_name")).toUpperCase()}</span>` +
    `<span class="smaker">${line(g("veh_manufacturer")).toUpperCase()}</span>` +
    `<span class="k">CLASS</span><span class="sval">${line(g("veh_type"))}</span>` +
    `<span class="k">SEAT</span><span class="sval big">${line(g("crew_role")).toUpperCase()}</span></div>`
  );
}

/** Readiness bars, then the first thing to fix before flying (Figma: an amber line). */
function readiness(panel: Readouts): string {
  const n = (id: string) => num(get(panel.items, id));
  const qt = n("qt_fuel");
  const h2 = n("h2_fuel");
  const hull = n("hull");
  // Same limits as the pre-flight checks: fuel above 50 %, hull above 90 %.
  const needs = [
    h2 !== undefined && h2 < 50 ? "Hydrogen refuel recommended" : "",
    qt !== undefined && qt < 50 ? "Quantum refuel recommended" : "",
    hull !== undefined && hull < 90 ? "Hull repair recommended" : "",
  ].filter(Boolean);
  return (
    title(panel.title) +
    panel.items.filter((r) => r.bar).map(barHtml).join("") +
    needs.map((n) => `<div class="snote" data-sev="warning"><i class="sev-tri"></i>${n}</div>`).join("")
  );
}

function subsystems(items: Readout[]): string {
  return `<div class="subs">${items
    .map((r) => {
      const on = r.text.toUpperCase() === "ON";
      const state = !known(r) ? "nodata" : on ? "on" : "off";
      return `<span class="sub" data-state="${state}"><i></i>${esc(r.label)}</span>`;
    })
    .join("")}</div>`;
}

/** Last flight debrief: one strip, the landing grade in its colour, the session at the end. */
function debrief(panel: Readouts): string {
  const g = (id: string) => get(panel.items, id);
  const grade = g("touchdown_grade");
  const word = grade && known(grade) ? grade.text.split(" · ")[0] : "";
  const flights = g("session_flights");
  const uec = g("uec_session");
  const ids = ["last_flight_time", "last_flight_distance", "last_flight_jumps", "last_flight_h2", "last_flight_qt", "last_flight_uec"];
  return (
    title(panel.title) +
    `<div class="dstrip">${ids.map((id) => stat(g(id))).join("")}` +
    `<div class="sstat" data-sev="${GRADE_SEV[word] ?? "no_data"}"><span class="k">LANDING</span><span class="v">${word ? esc(word) : NO}</span></div>` +
    `<div class="sstat dsess" data-sev="${uec?.severity ?? "no_data"}"><span class="k">SESSION · ${known(flights) ? esc(flights!.text) : "0"} FLIGHT${flights?.text === "1" ? "" : "S"}</span>` +
    `<span class="v">${known(uec) ? `${esc(uec!.text)} aUEC` : NO}</span></div></div>`
  );
}

// ---- Quantum ----

export function qtState(view: View): string {
  for (const p of view.panels) {
    if (p.kind === "readouts") {
      const s = get(p.items, "qt_state");
      if (s) return s.text.toUpperCase();
    }
    if (p.kind === "phases" && p.current !== null) return p.steps[p.current] ?? "";
  }
  return "";
}

export const STATE_WORD: Record<string, string> = { ALIGNING: "ALIGNING", TRAVELING: "IN TRAVEL", COOLDOWN: "COOLDOWN", IDLE: "IDLE" };

/** Quantum's main number: the countdown while traveling, otherwise the drive's state in a word. */
export function quantumMain(state: string, eta: Readout | undefined): { label: string; text: string; counting: boolean } {
  if (state === "TRAVELING" && known(eta)) return { label: "ARRIVING IN", text: eta!.text, counting: true };
  return { label: "JUMP DRIVE", text: STATE_WORD[state] ?? (state || NO), counting: false };
}

/** Jump: the main number, then from and to over the route with its progress. */
function jump(view: View, items: Readout[]): string {
  const g = (id: string) => get(items, id);
  const from = known(g("jump_from")) ? g("jump_from")!.text : NO;
  const to = known(g("qt_dest")) ? g("qt_dest")!.text : NO;
  const state = qtState(view);
  const p = state === "TRAVELING" ? Math.min(100, Math.max(0, num(g("jump_progress")) ?? 0)) : 0;
  const ticks = Array.from({ length: 9 }, (_, i) => `<i style="left:calc(12px + (100% - 24px) * ${(i + 1) / 10})"></i>`).join("");
  const at = g("qt_arrival_clock");
  const main = quantumMain(state, g("qt_eta"));
  const drive = view.panels.find((panel) => panel.id === "drive");
  const bars = drive?.kind === "readouts" ? drive.items : [];
  const note = main.counting ? "" : `SPOOL ${val(get(bars, "qt_spool"))} · CALIB ${val(get(bars, "qt_calib"))}`;
  const clock = main.counting && known(at) ? `<div class="beside"><span class="v">${val(at)}</span><span class="note">local time</span></div>` : "";
  // The distance left isn't in the frame.
  const left = g("qt_dist");
  const travel = `IN TRAVEL · ${p.toFixed(0)} %${known(left) ? ` · ${esc(left!.text)}${left!.unit ? ` ${esc(left!.unit)}` : ""}` : ""}`;
  const under: Record<string, string> = { ALIGNING: "ALIGN TO JUMP", TRAVELING: travel, COOLDOWN: "ARRIVED" };
  return (
    title(`Jump · ${to}`) +
    mainNumber({ label: main.label, text: main.text, note, fits: main.counting ? 5 : 0 }, clock) +
    `<div class="route-ends"><span class="place">${esc(from.toUpperCase())}</span><span class="place">${esc(to.toUpperCase())}</span></div>` +
    `<div class="route" style="--p:${p}"><span class="line"></span>${ticks}<b></b><span class="from"></span><span class="dest"></span>` +
    `${state === "TRAVELING" ? `<span class="here"></span>` : ""}</div>` +
    `<div class="route-state">${under[state] ?? ""}</div>`
  );
}

/** Alignment (SPOOL / CALIB bars), then the QT speed and the last jump. */
function drive(view: View, panel: Readouts): string {
  const g = (id: string) => get(panel.items, id);
  const travel = qtState(view) === "TRAVELING";
  const speed = g("qt_speed");
  const last = g("last_jump");
  return (
    title(travel ? "In transit" : "Alignment") +
    panel.items.filter((r) => r.bar).map(barHtml).join("") +
    `<div class="dpair">` +
    `<div class="sstat"><span class="k">QT SPEED</span><span class="v huge">${known(speed) ? val(speed) : NO}</span></div>` +
    `<div class="sstat lastj"><span class="k">LAST JUMP</span><span class="v">${known(last) ? esc(last!.text.split(" · ")[0]) : NO}</span></div></div>`
  );
}

/** Jump log strip: this session's last jumps, the one under way, then the session total. */
function jumpLog(view: View, name: string, entries: LogEntry[], extra: Panel[]): string {
  const totals = extra.find((p) => p.id === "jump_total");
  const t = totals?.kind === "readouts" ? totals.items : [];
  const count = num(get(t, "session_jumps")) ?? entries.length;
  const cells = [...entries].reverse().map((e, i) => {
    const [route, ...rest] = e.detail.split(" · ");
    const n = count - entries.length + i + 1;
    return `<div class="jcell"><span class="k">${String(n).padStart(2, "0")}&nbsp;&nbsp;${esc(route.toUpperCase())}</span><span class="v">${esc(rest.join(" · "))}</span></div>`;
  });
  const state = qtState(view);
  if (state === "ALIGNING" || state === "TRAVELING") {
    const jumpPanel = view.panels.find((p) => p.id === "jump");
    const j = jumpPanel?.kind === "readouts" ? jumpPanel.items : [];
    const from = get(j, "jump_from");
    const to = get(j, "qt_dest");
    const route = [known(from) ? from!.text : "", known(to) ? to!.text : ""].filter(Boolean).join(" → ");
    const p = num(get(j, "jump_progress")) ?? 0;
    cells.push(
      `<div class="jcell"><span class="k">${String(count + 1).padStart(2, "0")}&nbsp;&nbsp;${esc(route.toUpperCase() || NO)}</span>` +
        `<span class="v">${STATE_WORD[state]}${state === "TRAVELING" ? ` · ${p.toFixed(0)} %` : ""}</span></div>`,
    );
  }
  const total = get(t, "jump_total");
  return (
    title(name) +
    `<div class="jstrip">${cells.slice(-3).join("") || `<p class="empty">No jumps this session</p>`}` +
    `<div class="jcell jsum"><span class="k">SESSION · ${count} JUMP${count === 1 ? "" : "S"}</span>` +
    `<span class="v">${known(total) ? esc(total!.text) : NO}</span></div></div>`
  );
}

/** Procedure tabs (Landed, Quantum): which procedure the page shows, and why. */
export function procTabs(view: View, id: string): string {
  const tabs: Record<string, [string, string][]> = {
    landed: [["preflight", "PRE-FLIGHT"], ["shutdown", "SHUTDOWN"]],
    quantum: [["prejump", "PRE-JUMP"], ["arrival", "ARRIVAL"]],
  };
  const list = tabs[view.page];
  if (!list || !list.some(([p]) => p === id)) return "";
  let why = "";
  const pickable = view.page === "landed";
  if (view.page === "quantum") {
    why = `AUTO · ${STATE_WORD[qtState(view)] ?? "IDLE"}`;
  } else if (picked) {
    why = "PICKED";
  } else {
    const summary = view.panels.find((p) => p.id === "summary");
    const eng = summary?.kind === "readouts" ? get(summary.items, "pwr_engines") : undefined;
    why = landedPhase(view) === "shutdown" ? "AUTO · AFTER TOUCHDOWN" : known(eng) ? `AUTO · ENGINES ${eng!.text.toUpperCase()}` : "AUTO";
  }
  return (
    `<div class="ptabs">${list
      .map(
        ([p, label]) =>
          `<span class="ptab" data-on="${p === id}"${pickable ? ` data-local="tab:${p}" role="button"` : ""}>${label}</span>`,
      )
      .join("")}` +
    `<span class="pwhy">${why}</span></div>`
  );
}

// ---- Touchdown card (Figma 43:3122): the grade, big, for 8 s after a landing ----

/** Vertical speed over the last 10 s, from any page that shows it (Approach). */
const sink: { t: number; v: number }[] = [];
const CARD_MS = 8000;
let shownAt = 0; // the landing the card is for (its log time)
let cardStart = 0;
let dismissed = 0;
let timer = 0;

function noteSink(view: View): void {
  const now = Date.now();
  while (sink.length && now - sink[0].t > 10_000) sink.shift();
  for (const p of view.panels) {
    if (p.kind !== "readouts") continue;
    const v = num(get(p.items, "vsi"));
    if (v !== undefined) sink.push({ t: now, v });
  }
}

/** Shows the card when a new landing appears, for 8 s or until tapped. Called on every view. */
export function touchdownCard(view: View): void {
  noteSink(view);
  const log = view.panels.find((p) => p.id === "touchdown");
  const e = log?.kind === "log" ? log.entries[0] : undefined;
  const now = Date.now();
  // A landing within the last minute that this device hasn't shown yet.
  if (e && e.at !== shownAt && e.at !== dismissed && now - e.at < 60_000) {
    shownAt = e.at;
    cardStart = now;
    draw(e);
    window.clearTimeout(timer);
    timer = window.setTimeout(hide, CARD_MS);
  }
  if (view.page !== "landed") hide();
}

function hide(): void {
  if (shownAt) dismissed = shownAt;
  document.getElementById("touchdown")?.remove();
}

function draw(e: LogEntry): void {
  const l = landing(e);
  const parts = e.detail.split(" · ").slice(1);
  const pts = sink.slice();
  const W = 360;
  const H = 60;
  const lo = Math.min(-1, ...pts.map((p) => p.v));
  const t0 = pts[0]?.t ?? 0;
  const span = Math.max(1, (pts[pts.length - 1]?.t ?? 1) - t0);
  const line = pts
    .map((p) => `${(((p.t - t0) / span) * W).toFixed(1)},${((p.v / lo) * H).toFixed(1)}`)
    .join(" ");
  let el = document.getElementById("touchdown");
  if (!el) {
    el = document.createElement("div");
    el.id = "touchdown";
    el.addEventListener("pointerup", hide);
    document.getElementById("app")?.appendChild(el);
  }
  el.style.setProperty("--card-ms", `${Math.max(0, CARD_MS - (Date.now() - cardStart))}ms`);
  el.innerHTML =
    `<div class="tcard panel" data-sev="${GRADE_SEV[l.grade] ?? "normal"}"><i class="bracket tl"></i><i class="bracket br"></i>` +
    `<h2 class="ptitle"><b>//</b> TOUCHDOWN · ${esc(l.place.toUpperCase())}</h2>` +
    `<div class="tgrade">${esc(l.grade)}</div>` +
    `<div class="tfacts">${[...parts.filter((p) => p !== "0.0 G"), hhmm(e.at)].map(esc).join("<b>·</b>")}</div>` +
    (line
      ? `<svg viewBox="0 0 ${W} ${H}" preserveAspectRatio="none"><polyline points="${line}"/></svg><span class="k">SINK RATE · LAST 10 S</span>`
      : "") +
    `<div class="tfoot"><span class="tbar"></span><span class="k">TAP TO DISMISS</span></div></div>`;
}

// ---- Landed: the player can pick the procedure (by design) ----

/** The procedure the PC would open (derived `phase`). */
function landedPhase(view: View): string {
  const p = view.panels.find((x) => x.id === "phase");
  return p?.kind === "readouts" ? (p.items[0]?.text ?? "preflight").toLowerCase() : "preflight";
}

/** The procedure the player picked, kept until the PC's own choice changes. */
let picked: string | undefined;
let pickedOver = "";

/** Picks a Landed procedure tab; picking the one auto shows goes back to auto. */
export function pickProcedure(view: View, id: string): void {
  const auto = landedPhase(view);
  picked = id === auto ? undefined : id;
  pickedOver = auto;
}

/** Panels the device leaves out: the phase hint, and the procedure not shown on Landed. */
export function hiddenPanels(view: View): Set<string> {
  if (view.page !== "landed") return new Set();
  const auto = landedPhase(view);
  if (picked && auto !== pickedOver) picked = undefined; // a new phase: follow it again
  const show = picked ?? auto;
  return new Set(["phase", show === "shutdown" ? "preflight" : "shutdown"]);
}
