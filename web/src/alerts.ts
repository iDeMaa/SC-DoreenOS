// The banner over the top strip (Figma Flight/warning 93:9166, /danger 93:10520, /disconnected
// 93:13171). It says what is low or failing until tapped, and comes back only when something gets
// worse. While the PC is out of reach it says so instead, and the page stays frozen for 30 s.

import { isPhone } from "./phone";
import type { Severity, View } from "./protocol";
import { dismissMissile } from "./takeover";

const esc = (v: string) => v.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;

interface Problem {
  id: string;
  /** 1 warning, 2 danger, 3 critical. */
  rank: number;
  text: string;
  /** After the name and value: how long it lasts. */
  note: string;
}

const RANK: Partial<Record<Severity, number>> = { warning: 1, danger: 2, critical: 3 };

const NAMES: Record<string, string> = {
  h2_fuel: "H2 FUEL",
  qt_fuel: "QUANTUM FUEL",
  hull: "HULL",
  oxygen: "OXYGEN",
  health: "HEALTH",
};

/** The ship's own lamps, in words. Shields are left out: they drop in every fight (by design). */
const LAMPS: Record<string, string> = {
  ann_pwr: "POWER",
  ann_wpn: "WEAPONS",
  ann_thr: "THRUSTERS",
  ann_cool: "COOLING",
  ann_qdrv: "QUANTUM DRIVE",
  ann_radr: "RADAR",
  ann_prox: "PROXIMITY",
  ann_hit: "HULL HIT",
};

/** On Mining only these say something: over a rock the proximity lamp is lit all the time. */
const MINING_LAMPS = new Set(["ann_cool", "ann_pwr", "ann_thr", "ann_hit"]);
export const lampCounts = (view: View, id: string) => view.page !== "mining" || MINING_LAMPS.has(id);

/** On Mining the shields count too, with the hull's limits: nobody should be shooting there. */
function shieldProblem(view: View): Problem | undefined {
  const summary = view.page === "mining" ? view.panels.find((p) => p.id === "summary") : undefined;
  const r = summary?.kind === "readouts" ? summary.items.find((i) => i.id === "shields") : undefined;
  const n = r && r.severity !== "no_data" ? Number.parseFloat(r.text) : NaN;
  return n <= 50 ? { id: "shields", rank: n <= 25 ? 2 : 1, text: `SHIELDS ${r!.text} %`, note: "" } : undefined;
}

/** A problem must be gone this long before it can raise the banner again, so a value that hovers
 *  around its limit doesn't. */
const GONE_MS = 5000;

/** Rank tapped away, and when the problem was last there, per problem. */
const acked = new Map<string, { rank: number; seen: number }>();
let problems: Problem[] = [];
/** When each takeover began: a new one brings a tapped-away banner back. */
const raised = new Map<string, number>();

const MISSILE = "ann_misl";

function find(view: View): Problem[] {
  // Downed has its own page for this; the menus have nothing to warn about.
  if (view.game !== "connected" || view.page === "downed" || view.page === "not_in_game") return [];
  const out: Problem[] = (view.alerts ?? []).map((a) => ({
    id: a.id,
    rank: RANK[a.severity] ?? 1,
    text: `${NAMES[a.id] ?? a.id.toUpperCase()} ${a.text}`,
    note: a.left ? `${a.id === "h2_fuel" ? "EMPTY" : "RUNS OUT"} IN ${a.left} AT THIS RATE` : "",
  }));
  const shields = shieldProblem(view);
  if (shields) out.push(shields);
  // Whatever takes over the screen stays in the banner afterwards, always as a danger. (The safe
  // return point can be above the oxygen level where the banner starts.)
  for (const c of view.critical ?? []) {
    const known = out.find((p) => p.id === c.id);
    if (known) known.rank = Math.max(known.rank, 2);
    else out.push({ id: c.id, rank: 2, text: `${NAMES[c.id]} ${c.text} %`, note: "" });
  }
  // The lamp alone counts too: right after boarding the PC doesn't trust it yet.
  const missile = view.missile !== undefined || view.annunciators.some((a) => a.id === MISSILE && RANK[a.severity]);
  for (const lamp of view.annunciators) {
    const rank = RANK[lamp.severity];
    // Setting down is what the proximity lamp is about: on Approach the strip's lamp is enough.
    if (!rank || !LAMPS[lamp.id] || !lampCounts(view, lamp.id) || (lamp.id === "ann_prox" && view.page === "approach")) continue;
    out.push({ id: lamp.id, rank, text: `${LAMPS[lamp.id]} ${rank > 1 ? "WARNING" : "CAUTION"}`, note: "" });
  }
  out.sort((a, b) => b.rank - a.rank);
  if (missile) out.unshift({ id: MISSILE, rank: 2, text: "MISSILE INCOMING", note: "" });
  return out;
}

/** Looks for problems in a new view and draws the banner. */
export function renderAlerts(view: View): void {
  problems = find(view);
  const now = Date.now();
  if (view.missile !== undefined) noteRaised(MISSILE, view.missile);
  for (const c of view.critical ?? []) noteRaised(c.id, c.at);
  for (const p of problems) {
    const ack = acked.get(p.id);
    if (ack) ack.seen = now;
  }
  for (const [id, ack] of acked) if (now - ack.seen > GONE_MS) acked.delete(id);
  draw();
}

function noteRaised(id: string, at: number): void {
  if (raised.get(id) !== at) acked.delete(id);
  raised.set(id, at);
}

/** What the strip still shows after the banner is tapped away: the worst problem in short. */
export function openProblem(): { text: string; severity: Severity } | undefined {
  const p = problems.find((x) => !x.id.startsWith("ann_"));
  return p && { text: p.text.replace(/ [^ ]+( %)?$/, " LOW"), severity: p.rank > 1 ? "danger" : "warning" };
}

// ---- Link lost: the last page stays, frozen, before the Offline page takes over ----

const FREEZE_MS = 30_000;
let lostAt: number | undefined;
let ticker: number | undefined;
let live = false;

/** Whether the last page still shows although the PC is out of reach. */
export const frozen = () => lostAt !== undefined && Date.now() - lostAt < FREEZE_MS;

/** Follows the link; `redraw` runs when the frozen time is over. */
export function noteAlertLink(state: string, redraw: () => void): void {
  if (state === "live") {
    live = true;
    lostAt = undefined;
    window.clearInterval(ticker);
  } else if (live) {
    live = false;
    lostAt = Date.now();
    window.clearInterval(ticker);
    ticker = window.setInterval(() => {
      if (frozen()) return draw();
      window.clearInterval(ticker);
      draw();
      redraw();
    }, 1000);
  }
  document.body.dataset.frozen = String(frozen());
  draw();
}

// ---- The banner ----

function draw(): void {
  const el = $("alert");
  document.body.dataset.frozen = String(frozen());
  const open = problems.filter((p) => p.rank > (acked.get(p.id)?.rank ?? 0));
  let level = "";
  let html = "";
  if (frozen()) {
    const s = Math.floor((Date.now() - lostAt!) / 1000);
    const at = new Date(lostAt!).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit", hour12: false });
    level = "lost";
    html =
      `<b><i class="sev" data-l="nodata"></i>LINK LOST 00:${String(s).padStart(2, "0")}</b>` +
      `<span>VALUES FROZEN AT ${at} · RETRYING · COMMANDS PAUSED</span><em>OFFLINE PAGE AFTER 30 s</em>`;
  } else if (open.length && lostAt === undefined) {
    const top = open[0];
    level = top.rank > 1 ? "danger" : "warning";
    const more = open.slice(1, 3).map((p) => p.text);
    // On a phone the missile is the headline (Figma 199:22046).
    const headline = top.id === MISSILE && isPhone();
    html = headline
      ? `<b class="headline"><i class="sev" data-l="danger"></i>${top.text}</b><em>TAP TO ACKNOWLEDGE</em>`
      : `<b><i class="sev" data-l="${level}"></i>${level.toUpperCase()}</b>` +
        `<span>${esc([top.text, top.note, ...more].filter(Boolean).join(" · "))}</span><em>TAP TO ACKNOWLEDGE</em>`;
  }
  el.hidden = !html;
  el.dataset.level = level;
  if (el.dataset.html === html) return;
  el.innerHTML = html;
  el.dataset.html = html;
}

/** Tapping the banner takes it away until something gets worse. */
export function initAlerts(): void {
  $("alert").addEventListener("click", () => {
    if (lostAt !== undefined) return;
    dismissMissile();
    for (const p of problems) acked.set(p.id, { rank: Math.max(p.rank, acked.get(p.id)?.rank ?? 0), seen: Date.now() });
    draw();
  });
}
