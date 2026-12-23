// Phone pages (Figma 01 Pages, sections 182:16746 and 182:16747; 390 px wide). One column with a
// bar at the bottom. The PC sends the same View as to a wide screen; this file only picks what a
// phone shows and in which order. Buttons keep `data-item` and check rows `data-check`, so taps go
// the same way as on the other devices (render.ts).

import type { LogEntry, Panel, Readout, Row, Toggle, View } from "./protocol";
import { isTicked } from "./checks";
import { makerKey } from "./makers";
import { miningBlocks } from "./mining";
import {
  esc, gunList, jumpPercent, lamp, lastPingAt, level, localButtons, mark, marks, noHeading, pingRing, ring, shown, verdict, worded,
  type Level,
} from "./pages";
import { railHtml } from "./render";
import { flightMain, hiddenPanels, qtState, quantumMain, STATE_WORD } from "./ships";

const NO = "—";
const query = window.matchMedia("(max-width: 700px)");

/** Whether this screen gets the phone pages. */
export const isPhone = () => query.matches;
/** Runs `redraw` when a window crosses the phone width. */
export const onPhoneChange = (redraw: () => void) => query.addEventListener("change", redraw);

export interface Block {
  id: string;
  html: string;
  /** Buttons stand on the page without a frame. */
  bare?: boolean;
  tone?: "warning" | "danger" | "";
}

// ---- Building blocks (also used by the phone's Offline and Not in game, status.ts) ----

const hhmm = (t: number) =>
  new Date(t).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false });

export const ptitle = (text: string, count = "") =>
  `<div class="p-head"><h2><b>//</b> ${esc(text.toUpperCase())}</h2>${count ? `<span class="p-count">${count}</span>` : ""}</div>`;

/** A label over a value. `v` is HTML. */
export const cell = (k: string, v: string, l = "") =>
  `<div class="p-cell"${l ? ` data-l="${l}"` : ""}><span class="k">${esc(k)}</span><span class="v">${v}</span></div>`;
export const cells = (list: string[]) => `<div class="p-cells">${list.join("")}</div>`;

/** The big value of a panel, with a smaller one beside it. */
const hero = (k: string, v: string, l: string, second = "") =>
  `<div class="p-hero${v.length > 10 ? " longer" : v.length > 8 ? " long" : ""}"><div class="p-cell big"${l ? ` data-l="${l}"` : ""}><span class="k">${esc(k)}</span><span class="v">${v}</span></div>${second}</div>`;
const mid = (k: string, v: string, l = "") => cell(k, v, l).replace("p-cell", "p-cell mid");

const SEGS = 18;
/** Label, segments and value on one line. */
export function bar(label: string, v: string, value: number | undefined, l = ""): string {
  const lit = value === undefined ? 0 : Math.round(Math.min(1, Math.max(0, value)) * SEGS);
  return (
    `<div class="p-bar"${l ? ` data-l="${l}"` : ""}><span class="k">${esc(label)}</span><span class="p-segs">` +
    Array.from({ length: SEGS }, (_, i) => `<i${i < lit ? ' class="lit"' : ""}></i>`).join("") +
    `</span><span class="v">${v}</span></div>`
  );
}

/** Severity mark, label, value. */
export const line = (k: string, v: string, l: Level, plain = false) =>
  `<div class="p-row" data-l="${l}"${plain ? ' data-plain="true"' : ""}>${mark(l)}<span class="k">${esc(k)}</span><span class="v">${v}</span></div>`;

/** What happened, newest first: time, dot, what, details. */
export const events = (list: { at: number; what: string; detail?: string; l?: string }[], none: string) =>
  list.length
    ? `<ol class="p-log">${list
        .map(
          (e) =>
            `<li${e.l ? ` data-l="${e.l}"` : ""}><span class="tm">${hhmm(e.at)}</span><i></i><div><span class="t">${esc(e.what)}</span>` +
            `${e.detail ? `<span class="d">${esc(e.detail)}</span>` : ""}</div></li>`,
        )
        .join("")}</ol>`
    : `<p class="p-none">${none}</p>`;

const VERBS: Partial<Record<LogEntry["kind"], string>> = { landed: "Landed", departed: "Departed", boarded: "Boarded", left_ship: "Left seat" };

export function event(e: LogEntry): { at: number; what: string; detail: string; l: string } {
  const verb = VERBS[e.kind];
  const [route, ...rest] = e.detail.split(" · ");
  const what =
    e.kind === "jump"
      ? `Jump · ${route.replace(" → ", " to ")}`
      : verb
        ? `${verb} · ${e.title.replace(/^(Landed|Departed|Boarded|Left)\s+/, "")}`
        : e.title;
  const detail = e.kind === "jump" ? rest.slice(0, 2).join(" · ") : e.detail;
  return { at: e.at, what, detail, l: e.detail.startsWith("SMOOTH") || e.kind === "revived" ? "good" : e.kind === "downed" ? "danger" : "" };
}

/** From and to, over a line with how far along. */
const route = (from: string, to: string, percent: number) =>
  `<div class="p-route"><div><span class="k">FROM</span><b>${esc(from.toUpperCase())}</b></div>` +
  `<div class="to"><span class="k">TO</span><b>${esc(to.toUpperCase())}</b></div>` +
  `<div class="p-line" style="--p:${percent}"><i></i></div></div>`;

// ---- Values ----

/** Finds values anywhere in the view; known ones win over a "no data" twin. */
class Values {
  private readonly map = new Map<string, Readout>();

  constructor(view: View) {
    for (const p of view.panels) {
      if (p.kind !== "readouts") continue;
      for (const raw of p.items) {
        const r = worded(raw);
        const old = this.map.get(r.id);
        // A bar's own reading first, so its segments are there too.
        if (!old || old.severity === "no_data" || (r.bar && !old.bar && r.severity !== "no_data")) this.map.set(r.id, r);
      }
    }
  }

  get(id: string): Readout | undefined {
    return this.map.get(id);
  }
  /** The value without its unit, or a dash. */
  text(id: string): string {
    const r = this.get(id);
    return r && r.severity !== "no_data" && r.text ? r.text : NO;
  }
  /** The value and unit as HTML. */
  html(id: string): string {
    const r = this.get(id);
    if (!r) return NO;
    if (r.since !== undefined || CLOCKS.has(id)) return shown(r);
    if (r.severity === "no_data" || !r.text || r.text === NO) return NO;
    if (id === "wpn_preset_name") return esc(r.text.toUpperCase());
    return esc(r.unit && id !== "uec" ? `${r.text}${r.unit === "°" ? "" : " "}${r.unit}` : r.text);
  }
  /** Colored only when there is something to say. */
  tone(id: string): string {
    const r = this.get(id);
    if (r && (r.since !== undefined || CLOCKS.has(id))) return "";
    if (!r || r.severity === "no_data") return "nodata";
    if (r.severity === "good") return "good";
    const l = level(r.severity, "nominal");
    return l === "nominal" || l === "off" ? "" : l;
  }
  cell(id: string, label?: string): string {
    return cell(label ?? this.get(id)?.label ?? "", this.html(id), this.tone(id));
  }
  bar(id: string, label?: string): string {
    const r = this.get(id);
    const n = r && r.severity !== "no_data" ? Number.parseFloat(r.text) / 100 : undefined;
    const b = r?.bar;
    const fill = b ? (b.value - b.min) / (b.max - b.min || 1) : n;
    return bar(label ?? r?.label ?? "", this.html(id), Number.isFinite(fill) ? fill : undefined, this.tone(id));
  }
  line(id: string, normal: Level, label?: string): string {
    const r = this.get(id);
    return line(label ?? r?.label ?? "", this.html(id), r ? level(r.severity, normal) : "nodata");
  }
}

const CLOCKS = new Set(["downed_for", "eva_time", "session_time"]);

// ---- Header and summary ----

const SHORT: Record<string, string> = { rsi: "RSI", misc: "MISC" };

/** "CUTLASS BLACK · DRAKE · PILOT", or the player outside a ship. */
export function phoneSub(view: View | undefined): string {
  if (!view) return "";
  const ship = view.ship;
  if (ship) {
    const key = makerKey(ship.maker);
    const maker = SHORT[key] ?? ship.maker.split(/\s+/)[0];
    return [ship.name, maker, ship.role].filter((s) => s && s !== NO).join(" · ").toUpperCase();
  }
  const player = view.player && !/^[-—]+$/.test(view.player) ? view.player : "";
  return [player, view.page === "downed" ? "INCAPACITATED" : "CITIZEN"].filter(Boolean).join(" · ").toUpperCase();
}

/** Summary values per page: the id, and its label where the PC's own is another word. */
const SUMMARY: Partial<Record<View["page"], [string, string?][]>> = {
  landed: [["h2_fuel", "H2"], ["qt_fuel", "Q FUEL"], ["hull"], ["shields"], ["pwr_plants", "POWER"], ["pwr_engines", "ENGINES"]],
  flight: [["speed"], ["alt"], ["mode", "MODE"], ["h2_fuel", "H2"], ["qt_fuel", "Q FUEL"], ["hull"]],
  approach: [["h2_fuel", "H2"], ["qt_fuel", "Q FUEL"], ["hull"], ["shields"], ["time_to_touchdown", "TOUCHDOWN"], ["predicted_grade", "GRADE"]],
  quantum: [["h2_fuel", "H2"], ["qt_fuel", "Q FUEL"], ["hull"], ["shields"], ["qt_eta", "ETA"], ["qt_arrival_clock", "ARRIVES"]],
  combat: [["shields"], ["hull"], ["boost_reserves", "BOOST"], ["wpn_decoys"], ["wpn_noise"], ["wpn_preset_name", "PRESET"]],
  turret: [["shields"], ["hull"], ["crew_role", "ROLE"]],
  crew: [["shields"], ["hull"], ["h2_fuel", "H2"], ["qt_state", "QT"], ["health"], ["oxygen", "O2"]],
  scanning: [["master_mode", "MODE"], ["pwr_sensors", "SENSORS"], ["ann_radr", "RADAR"], ["speed"], ["heading", "HDG"]],
  on_foot: [["health"], ["oxygen"], ["body_temp", "BODY"], ["hunger"], ["thirst"], ["crime_stat", "CS"]],
  eva: [["health"], ["heart_rate", "HEART"], ["body_temp", "BODY"]],
};
SUMMARY.missiles = SUMMARY.combat;

export function phoneSummary(view: View): string {
  const v = new Values(view);
  return (SUMMARY[view.page] ?? [])
    .filter(([id]) => !(id === "heading" && noHeading(v.get(id) ?? ({ id, text: "0°" } as Readout))))
    .map(([id, label]) => {
      if (id === "mode") return sum("MODE", esc(view.ship?.mode || NO), "");
      const tone = id === "master_mode" && v.text(id) === "STEALTH" ? "good" : v.tone(id);
      return sum(label ?? v.get(id)?.label ?? "", v.html(id), tone);
    })
    .join("");
}

/** The shape beside a colored value says the same as the color. */
const sum = (k: string, v: string, l: string) =>
  `<div class="p-cell"${l ? ` data-l="${l}"` : ""}><span class="k">${esc(k)}</span><span class="v">${v}</span>` +
  `${l === "warning" || l === "danger" ? mark(l) : ""}</div>`;

// ---- Panels ----

/** A page's buttons in the phone's order; anything unnamed follows. */
function buttons(view: View, panelId: string, name: string, order: string[] = []): Block[] {
  const panel = view.panels.find((p) => p.id === panelId);
  if (panel?.kind !== "toggles") return [];
  const rank = (t: Toggle) => (order.includes(t.button) ? order.indexOf(t.button) : order.length);
  const saved = marks().length;
  const items = localButtons(view, panel.items)
    .filter((t) => t.button !== "PING") // the big hold button
    .map((t) => (t.id === "todo_mark" ? { ...t, button: "MARK SPOT", text: `${saved} SAVED` } : t))
    .sort((a, b) => rank(a) - rank(b));
  return [{ id: panelId, html: ptitle(name) + railHtml(view.page, items), bare: true }];
}

const TABS: Partial<Record<View["page"], [string, string][]>> = {
  landed: [["preflight", "PRE-FLIGHT"], ["shutdown", "SHUTDOWN"]],
  quantum: [["prejump", "PRE-JUMP"], ["arrival", "ARRIVAL"]],
};

/** The page's checklist; its ticks are the same as on a wide screen. */
function checklist(view: View, name = ""): Block[] {
  const hidden = hiddenPanels(view);
  const panel = view.panels.find((p) => p.kind === "procedure" && p.id !== "readiness" && !hidden.has(p.id));
  if (panel?.kind !== "procedure") return [];
  const ticked = (r: Row) => r.state === "check" && isTicked(view.page, panel.id, r.id);
  const done = panel.rows.filter((r) => r.state === "done" || ticked(r)).length;
  const tabs = TABS[view.page];
  const rows = panel.rows.map((r) => {
    const state = ticked(r) ? "ticked" : r.state;
    const right = r.state === "check" ? (ticked(r) ? "DONE" : "CHECK") : esc(r.value ?? NO);
    const attrs = r.state === "check" ? ` data-check="${esc(r.id)}" role="checkbox" aria-checked="${ticked(r)}"` : "";
    return `<li class="p-check" data-state="${state}"${attrs}><i></i><span class="t">${esc(r.text)}</span><span class="val">${right}</span></li>`;
  });
  return [
    {
      id: "procedure",
      html:
        ptitle(name || panel.title, `${done} / ${panel.rows.length}`) +
        (tabs
          ? `<div class="p-tabs">${tabs
              .map(([id, label]) => `<span data-on="${id === panel.id}"${view.page === "landed" ? ` data-local="tab:${id}" role="button"` : ""}>${label}</span>`)
              .join("")}</div>`
          : "") +
        `<ol class="p-checks" data-proc="${esc(panel.id)}">${rows.join("")}</ol>`,
    },
  ];
}

function location(view: View, v: Values): Block {
  const upper = (id: string) => esc(v.text(id).toUpperCase());
  const list = [
    cell("PLACE", upper("location"), v.tone("location")),
    cell("SYSTEM", upper("location_system"), v.tone("location_system")),
    cell("LAW", upper("jurisdiction"), v.tone("jurisdiction")),
  ];
  if (view.page === "on_foot") {
    const session = v.text("uec_session");
    list.push(v.cell("armistice_zone", "ARM ZONE"), cell("aUEC", v.html("uec")).replace('"k"', '"k nocase"'));
    list.push(cell("SESSION", session === NO || /^[-+−]/.test(session) ? esc(session) : `+${esc(session)}`, session === NO || session === "0" ? "" : "good"));
  }
  return { id: "location", html: ptitle("Location") + cells(list) };
}

/** Shield ring and hull. */
const shields = (name: string, view: View, v: Values): Block => {
  const panel = view.panels.find((p) => p.id === "shields");
  return { id: "shields", html: ptitle(name) + (panel?.kind === "readouts" ? ring(panel.items, 180) : "") + v.bar("hull", "HULL") };
};

const lamps = (view: View): Block => {
  const ann = (id: string) => view.annunciators.find((a) => a.id === id);
  return {
    id: "lamps",
    html: `<div class="flamps">${lamp("HIT", ann("ann_hit"), "TAKING HITS")}${lamp("MISSILE", ann("ann_misl"), "INCOMING")}</div>`,
  };
};

const ready = (v: Values) => `${esc(v.text("wpn_ready_count"))} / ${esc(v.text("wpn_total_count"))}`;

function environment(view: View, v: Values): Block {
  const panel = view.panels.find((p) => p.id === "air");
  const e = verdict(panel?.kind === "readouts" ? panel.items : []);
  return {
    id: "air",
    tone: e.l === "warning" ? "warning" : "",
    html:
      ptitle("Environment") +
      `<div class="p-verdict" data-l="${e.l}">${mark(e.l)}<div><b>${e.head}</b><span>${e.sub}</span></div></div>` +
      v.line("ext_temp", "good", "EXT TEMP") + v.line("ambient_radiation", "good", "RADIATION") + v.line("gravity", "good", "GRAVITY"),
  };
}

function yourShip(view: View, v: Values): Block {
  const eva = view.page === "eva";
  const fuel = ["last_ship_h2", "last_ship_qt"].map((id) => v.html(id)).join(" / ");
  return {
    id: "your_ship",
    html:
      ptitle(`Your ship · left ${v.text("last_ship_left")}`) +
      (eva ? v.line("last_ship", "nominal", "SHIP") : `<div class="p-name">${esc(v.text("last_ship"))}</div>${v.line("last_ship_parked", "nominal", "PARKED")}`) +
      v.line("last_ship_doors", "nominal", "DOORS") + v.line("last_ship_locks", "nominal", "LOCKS") +
      (eva ? "" : line("H2 / Q FUEL", fuel, "nominal")),
  };
}

const METHOD = { SMOOTH: "good", ROUGH: "warning", HARD: "danger" } as Record<string, string>;

/** Combat's checks say what they found, as the frame does. */
function readinessRows(view: View, rows: Row[], v: Values): string {
  const found: [RegExp, string][] = [
    [/weapon ready/i, v.html("wpn_ready_count")],
    [/preset/i, v.html("wpn_preset_name")],
    [/spooled/i, view.ship?.spooled ? "YES" : "NO"],
    [/^CM /i, `${v.html("wpn_decoys")} / ${v.html("wpn_noise")}`],
  ];
  return rows
    .map((r) => {
      const l: Level = r.state === "done" ? "good" : r.state === "open" ? "warning" : "nodata";
      const value = r.value ? esc(r.value) : l === "nodata" ? NO : (found.find(([re]) => re.test(r.text))?.[1] ?? (l === "good" ? "ON" : "OFF"));
      return line(r.text.toUpperCase(), value, l);
    })
    .join("");
}

const sinkLevel = (text: string) => {
  const n = Number.parseFloat(text);
  return Number.isFinite(n) ? (n > -4 ? "good" : n > -8 ? "warning" : "danger") : "nodata";
};

/** The blocks of a page, top to bottom. */
export function phoneBlocks(view: View): Block[] {
  const v = new Values(view);
  switch (view.page) {
    case "landed": {
      const grade = v.text("touchdown_grade").split(" · ")[0];
      return [
        ...checklist(view),
        ...buttons(view, "power", "Power"),
        ...buttons(view, "access", "Access"),
        {
          id: "debrief",
          html:
            ptitle("Last flight") +
            cells([
              v.cell("last_flight_time", "DURATION"), v.cell("last_flight_distance", "DISTANCE"), v.cell("last_flight_jumps", "JUMPS"),
              v.cell("last_flight_h2", "H2 USED"), v.cell("last_flight_qt", "QT USED"), cell("LANDING", esc(grade), METHOD[grade] ?? "nodata"),
            ]),
        },
        location(view, v),
      ];
    }
    case "flight": {
      const main = flightMain(v.get("range"), v.get("h2_fuel"), v.get("burn_rate"));
      return [
        {
          id: "fuel",
          html:
            ptitle("Fuel & range") +
            hero(main.label, main.label === "RANGE" ? v.html("range") : v.html("h2_fuel"), v.tone("h2_fuel"), mid("TO EMPTY", v.html("time_to_empty"))) +
            v.bar("h2_fuel", "H2") + v.bar("qt_fuel", "Q FUEL"),
        },
        ...checklist(view),
        ...buttons(view, "assists", "Flight assists"),
        ...buttons(view, "systems", "Power & systems"),
        location(view, v),
      ];
    }
    case "approach": {
      const gear = view.panels.flatMap((p) => (p.kind === "toggles" ? p.items : [])).find((t) => t.id === "gear");
      return [
        {
          id: "descent",
          html:
            ptitle("Descent") +
            hero("SINK RATE", v.html("vsi"), sinkLevel(v.text("vsi")), mid("RADAR ALT", v.html("radar_alt"))) +
            cells([
              v.cell("speed", "SPEED"),
              cell("GEAR", esc(gear?.on ? "DOWN" : gear?.on === false ? "UP" : NO), gear?.on ? "good" : ""),
              v.cell("predicted_grade", "PREDICTED"),
            ]),
        },
        ...buttons(view, "commands", "Ship commands", ["GEAR", "VTOL", "LIGHTS", "DOORS", "LOCKS", "REQUEST"]),
        ...checklist(view),
        location(view, v),
      ];
    }
    case "quantum": {
      const state = qtState(view);
      const moving = state === "ALIGNING" || state === "TRAVELING";
      const last = v.text("last_jump").split(" · ")[0];
      const main = quantumMain(state, v.get("qt_eta"));
      return [
        {
          id: "jump",
          html:
            ptitle(`Jump · ${STATE_WORD[state] ?? (state || NO)}`) +
            hero(main.label, main.counting ? v.html("qt_eta") : esc(main.text), "", mid("DISTANCE", v.html("qt_dist"))) +
            route(v.text("jump_from"), v.text("qt_dest"), moving ? Number.parseFloat(v.text("jump_progress")) || 0 : 0),
        },
        ...checklist(view),
        ...buttons(view, "dropout", "Drop-out"),
        {
          id: "drive",
          html:
            ptitle("Drive & fuel") +
            v.bar("qt_spool", "SPOOL") + v.bar("qt_calib", "CALIB") + v.bar("qt_fuel", "QT NOW") + v.bar("qt_fuel_at_arrival", "ARRIVAL") +
            `<div class="p-pair">${cell("JUMPS LEFT", v.html("qt_jumps_left"))}${cell("LAST JUMP", esc(last))}</div>`,
        },
      ];
    }
    case "combat":
    case "missiles": {
      const readiness = view.panels.find((p) => p.id === "readiness");
      const rows = readiness?.kind === "procedure" ? readiness.rows : [];
      const guns = view.panels.find((p) => p.kind === "guns");
      return [
        lamps(view),
        shields("Shields & hull", view, v),
        ...buttons(view, "buttons", "Combat controls"),
        { id: "weapons", html: ptitle("Weapons & flight") + cells([cell("READY", ready(v)), v.cell("speed", "SPEED"), cell("MODE", esc(view.ship?.mode || NO))]) + (guns?.kind === "guns" ? gunList(guns.items) : "") },
        { id: "readiness", html: ptitle("Readiness", `${rows.filter((r) => r.state === "done").length} / ${rows.length}`) + readinessRows(view, rows, v) },
      ];
    }
    case "mining":
      return miningBlocks(view);
    case "turret":
      return [
        lamps(view),
        { id: "guns", html: ptitle("Turret guns") + hero("READY", ready(v), "", mid("SPEED", v.html("speed"))) },
        ...buttons(view, "buttons", "Turret controls"),
        shields("Ship · read-only", view, v),
        { id: "gunner", html: ptitle("Gunner") + v.line("seat_name", "nominal", "SEAT") + v.line("crew_role", "nominal", "ROLE") + v.line("master_mode", "nominal", "MODE") },
        location(view, v),
      ];
    case "crew": {
      const journey = view.panels.find((p) => p.id === "journey");
      const { percent, arrives } = jumpPercent(journey?.kind === "readouts" ? journey.items : []);
      return [
        {
          id: "journey",
          html:
            ptitle(`Journey · ${v.text("qt_state")}`) +
            hero("ETA", v.html("qt_eta"), "", mid("ARRIVES", arrives)) +
            route(v.text("qt_from"), v.text("qt_dest"), percent ?? 0),
        },
        shields("Ship · read-only", view, v),
        { id: "you", html: ptitle("You") + v.line("seat_name", "nominal", "SEAT") + v.line("crew_role", "nominal", "ROLE") + v.bar("health", "HEALTH") + v.bar("oxygen", "O2") },
        location(view, v),
        recent(view),
      ];
    }
    case "scanning": {
      const mode = v.text("master_mode");
      const power = (id: string, label: string) => {
        const on = v.text(id);
        return line(label, on === "ON" ? "POWERED" : esc(on), on === "ON" ? "good" : on === NO ? "nodata" : "off");
      };
      const saved = marks();
      const ping = lastPingAt();
      const ago = ping ? Math.round((Date.now() - ping) / 60_000) : undefined;
      return [
        {
          id: "ping",
          html:
            ptitle("Ping") + pingRing(view) +
            `<div class="p-pair">${cell("LAST PING", ago === undefined ? NO : ago < 1 ? "just now" : `${ago} min ago`)}${cell("MARKS", String(saved.length))}</div>`,
        },
        ...buttons(view, "buttons", "Scanning controls", ["MARK SPOT", "LIGHTS", "NAV", "SCM"]),
        {
          id: "signature",
          html:
            ptitle("Signature") + `<div class="p-name" data-l="${mode === "STEALTH" ? "good" : ""}">${esc(mode)}</div>` +
            power("pwr_sensors", "SENSORS") + power("pwr_shield_emitters", "SHIELD EMITTERS") +
            line("RADAR WARNING", v.text("ann_radr") === "OK" ? "QUIET" : v.html("ann_radr"), v.get("ann_radr") ? level(v.get("ann_radr")!.severity) : "nodata"),
        },
        {
          id: "search_log",
          html: ptitle("Search log") + events(saved.slice(0, 8).map((m) => ({ at: m.t, what: `Mark ${m.n} · ${m.place}`, detail: Number.parseFloat(m.heading) ? `HDG ${Math.round(Number.parseFloat(m.heading))}°` : "" })), "No marks yet"),
        },
        location(view, v),
      ];
    }
    case "on_foot":
      return [
        environment(view, v),
        {
          id: "vitals",
          html:
            ptitle("Vitals") + v.bar("health", "HEALTH") + v.bar("oxygen", "OXYGEN") + v.bar("hunger", "HUNGER") + v.bar("thirst", "THIRST") +
            cells([v.cell("body_temp", "BODY TEMP"), v.cell("heart_rate", "HEART RATE"), v.cell("intoxication", "INTOX")]),
        },
        ...checklist(view),
        yourShip(view, v),
        location(view, v),
      ];
    case "eva": {
      const back = v.text("note_oxygen");
      return [
        {
          id: "oxygen",
          html:
            ptitle("Oxygen") + hero("SUIT OXYGEN", v.html("oxygen"), v.tone("oxygen"), mid("LEFT", v.html("o2_left"))) + v.bar("oxygen", "OXYGEN") +
            cells([cell("RETURN AT", /^RETURN AT /.test(back) ? esc(back.slice(10)) : back === NO ? NO : "NOW", v.tone("note_oxygen")), v.cell("eva_time", "EVA TIME"), v.cell("rad_dose", "RAD DOSE")]),
        },
        environment(view, v),
        ...checklist(view, "EVA checks"),
        yourShip(view, v),
        location(view, v),
      ];
    }
    case "downed":
      return [
        {
          id: "vitals",
          tone: "danger",
          html:
            ptitle("Vitals") + hero("HEALTH", v.html("health"), "danger", mid("DOWNED FOR", v.html("downed_for"), "danger")) +
            v.bar("oxygen", "OXYGEN") + v.bar("heart_rate", "HEART") + v.bar("body_temp", "BODY"),
        },
        {
          id: "read_out",
          html:
            ptitle("Read this out") + `<div class="p-name">${esc(v.text("location"))}</div>` +
            v.line("location_system", "nominal", "SYSTEM") + v.line("jurisdiction", "nominal", "LAW") + v.line("armistice_zone", "nominal", "ARM ZONE") +
            v.line("ext_temp", "nominal", "EXT TEMP") + v.line("breathable", "nominal", "BREATHABLE"),
        },
        ...checklist(view),
      ];
    default:
      return [location(view, v)];
  }
}

function recent(view: View): Block {
  const log = view.panels.find((p): p is Extract<Panel, { kind: "log" }> => p.kind === "log");
  return { id: "recent", html: ptitle("Recent") + events((log?.entries ?? []).slice(0, 4).map(event), "Nothing logged this session") };
}

/** One block as a page section. */
export const blockClass = (b: Block) => (b.bare ? "p-group" : "panel ph");
