// The logbook (Figma 201:21873, phones 201:21877): travel log, landings and trends over every saved
// session. It lies over the page on this device only and never pins one. The PC answers in pages
// (crates/doreenos-core/src/logbook.rs), so older sessions and landings load while you scroll.

import type {
  ClientMessage, LogbookAsk, LogbookLanding, LogbookReply, LogEntry, SessionHead, TrendPoint,
} from "./protocol";
import { isPhone, onPhoneChange } from "./phone";
import { esc, renderPageName, title } from "./render";

type Tab = "travel" | "landings" | "trends";
type Reply<W extends LogbookReply["what"]> = Extract<LogbookReply, { what: W }>;

const TABS: [Tab, string][] = [
  ["travel", "TRAVEL LOG"],
  ["landings", "LANDINGS"],
  ["trends", "TRENDS"],
];
const RANGES: [number, string][] = [
  [10, "LAST 10"],
  [30, "LAST 30"],
  [0, "ALL"],
];

/** No answer for this long: the PC is gone, or its app is older than the logbook. */
const ANSWER_MS = 5000;
/** While the logbook is open, the session going on is asked for again this often. */
const LIVE_MS = 30_000;
/** Lists load the next part this far before you reach it. */
const AHEAD = "600px 0px";

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;

let send: (msg: ClientMessage) => boolean = () => false;
let tab: Tab = "travel";
/** Trends over this many sessions, 0 for all. */
let range = 10;
/** What a phone shows under the page name. */
let sub = "";
/** Goes up with every redraw, so an answer to an older one is dropped. */
let drawing = 0;
let retry: number | undefined;

// ---- Asking the PC ----

let seq = 0;
const waiting = new Map<number, { done: (reply: LogbookReply) => void; failed: () => void; timer: number }>();

/** Asks the PC. `done` and `failed` only run while the same drawing is on screen. */
function ask<W extends LogbookReply["what"]>(question: LogbookAsk & { what: W }, done: (reply: Reply<W>) => void, failed = noAnswer): void {
  const mine = drawing;
  const n = ++seq;
  const fail = () => {
    waiting.delete(n);
    if (mine === drawing) failed();
  };
  const timer = window.setTimeout(fail, ANSWER_MS);
  waiting.set(n, {
    timer,
    failed: fail,
    done: (reply) => {
      if (mine === drawing) done(reply as Reply<W>);
    },
  });
  if (!send({ type: "logbook", seq: n, ask: question })) {
    window.clearTimeout(timer);
    window.setTimeout(fail);
  }
}

/** The PC's answer. */
export function onLogbookReply(n: number, reply: LogbookReply): void {
  const asked = waiting.get(n);
  if (!asked) return;
  waiting.delete(n);
  window.clearTimeout(asked.timer);
  if (reply.what === "failed") asked.failed();
  else asked.done(reply);
}

/** Says so, and tries again until the PC answers or the logbook closes. */
function noAnswer(): void {
  $("lb-body").innerHTML = panel("lb-message", TABS.find(([id]) => id === tab)![1], message("", "PC NOT ANSWERING", "The logbook is kept on the PC."));
  retry = window.setTimeout(draw, ANSWER_MS);
}

// ---- Opening and closing (src/picker.ts) ----

export function initLogbook(sender: (msg: ClientMessage) => boolean): void {
  send = sender;
  $("lb-secs").addEventListener("click", (e) => {
    const button = (e.target as HTMLElement).closest<HTMLElement>("[data-tab]");
    if (button) show(button.dataset.tab as Tab);
  });
  $("lb-body").addEventListener("click", (e) => {
    const target = e.target as HTMLElement;
    const card = target.closest<HTMLElement>("[data-started]");
    if (card) goTo(card.dataset.started!);
    const button = target.closest<HTMLElement>("[data-range]");
    if (button && Number(button.dataset.range) !== range) {
      range = Number(button.dataset.range);
      for (const b of $("lb-body").querySelectorAll<HTMLElement>("[data-range]")) b.dataset.on = String(b === button);
      drawing += 1;
      drawTrends();
    }
  });
  window.setInterval(refreshLive, LIVE_MS);
  // A window that crosses the phone width gets the other layout.
  onPhoneChange(() => {
    if (!$("logbook").hidden) draw();
  });
}

export function openLogbook(): void {
  range = 10;
  show("travel");
}

export function closeLogbook(): void {
  drawing += 1;
  window.clearTimeout(retry);
  watcher?.disconnect();
  $("lb-body").innerHTML = "";
}

export const logbookSub = () => sub;

function show(next: Tab): void {
  tab = next;
  $("lb-secs").innerHTML = TABS.map(
    ([id, label]) => `<button class="set-sec" type="button" data-tab="${id}" data-on="${id === tab}">${label}</button>`,
  ).join("");
  draw();
}

function draw(): void {
  drawing += 1;
  window.clearTimeout(retry);
  watcher?.disconnect();
  const body = $("lb-body");
  body.dataset.tab = tab;
  body.scrollTop = 0;
  setSub("");
  if (tab === "travel") drawTravel();
  else if (tab === "landings") drawLandings();
  else drawTrends();
}

function setSub(text: string): void {
  sub = text;
  renderPageName();
}

// ---- Words and numbers ----

const DAYS = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"];
const MONTHS = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"];
const pad = (n: number) => String(n).padStart(2, "0");
const dayMonth = (d: Date) => `${d.getDate()} ${MONTHS[d.getMonth()]}`;
const dayKey = (t: number) => new Date(t).toDateString();

function clock(t: number): string {
  const d = new Date(t);
  return `${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

/** "TUE 22 DEC", with the year when it isn't this one. */
function dayName(t: number): string {
  const d = new Date(t);
  const year = d.getFullYear() === new Date().getFullYear() ? "" : ` ${d.getFullYear()}`;
  return `${DAYS[d.getDay()]} ${dayMonth(d)}${year}`;
}

const dayHeading = (t: number) => (dayKey(t) === dayKey(Date.now()) ? `TODAY · ${dayName(t)}` : dayName(t));

/** Seconds as "1:42" (h:mm). */
function hours(s: number): string {
  const min = Math.floor(s / 60);
  return `${Math.floor(min / 60)}:${pad(min % 60)}`;
}

const count = (n: number, one: string) => `${n.toLocaleString("en-US")} ${one}${n === 1 ? "" : "S"}`;
const change = (n: number) => `${n > 0 ? "+" : ""}${Math.round(n).toLocaleString("en-US")}`;
const changeSev = (n: number) => (n > 0 ? "good" : n < 0 ? "warning" : "normal");
const speed = (vsi: number | undefined) => (vsi === undefined ? "—" : `${vsi.toFixed(1)} m/s`);
const span = (h: SessionHead) => `${clock(h.started)} – ${h.live ? "NOW" : clock(h.ended)}`;
const trips = (h: SessionHead) => `${count(h.flights, "FLIGHT")} · ${count(h.jumps, "JUMP")}`;

const GRADE_SEV: Record<string, string> = { SMOOTH: "good", ROUGH: "warning", HARD: "danger" };
/** The same limits as `grade` in crates/doreenos-core/src/journal.rs. */
const gradeOf = (vsi: number) => (Math.abs(vsi) < 4 ? "good" : Math.abs(vsi) < 8 ? "warning" : "danger");

// ---- Building blocks ----

const panel = (cls: string, name: string, html: string, note = "") =>
  `<section class="panel fig ${cls}"><i class="bracket tl"></i><i class="bracket br"></i>${title(name)}${note}${html}</section>`;

const message = (art: string, head: string, text: string) =>
  `<div class="lb-msg">${art}<p class="lb-msg-t">${head}</p><p class="lb-msg-s">${text}</p></div>`;

const LIVE = `<span class="lb-live">LIVE</span>`;

/** Runs a function when an element comes near the part of its list that is on screen. */
let watcher: IntersectionObserver | undefined;
const near = new WeakMap<Element, () => void>();

function watchIn(root: HTMLElement): void {
  watcher = new IntersectionObserver(
    (entries) => {
      for (const e of entries) if (e.isIntersecting) near.get(e.target)?.();
    },
    { root, rootMargin: AHEAD },
  );
}

function whenNear(el: Element, run: () => void): void {
  near.set(el, () => {
    watcher?.unobserve(el);
    run();
  });
  watcher?.observe(el);
}

// ---- Travel log ----

let heads: SessionHead[] = [];
/** The session tapped in the list; it stays marked until you scroll the log yourself. */
let held: string | undefined;

const sessionEl = (started: number | string) => $("lb-log")?.querySelector<HTMLElement>(`[data-id="${started}"]`);
const cardEl = (started: number | string) => $("lb-list")?.querySelector<HTMLElement>(`[data-started="${started}"]`);

function drawTravel(): void {
  heads = [];
  held = undefined;
  ask({ what: "sessions" }, (reply) => {
    const body = $("lb-body");
    setSub(count(reply.total, "SESSION"));
    if (!reply.total) {
      const art = `<svg class="lb-dots" viewBox="0 0 8 132" aria-hidden="true"><circle cx="4" cy="4" r="4"/><path d="M4 16v38"/><circle cx="4" cy="66" r="3.5"/><path d="M4 78v38"/><circle cx="4" cy="128" r="3.5"/></svg>`;
      body.innerHTML = panel("lb-message", "TRAVEL LOG", message(art, "NO SESSIONS YET", "Your first session starts here when you enter the game."));
      return;
    }
    const since = reply.since === undefined ? "" : ` · SINCE ${dayMonth(new Date(reply.since))} ${new Date(reply.since).getFullYear()}`;
    body.innerHTML =
      panel("lb-sessions", "SESSIONS", `<div class="lb-scroll" id="lb-list"></div>`) +
      panel("lb-travel", "TRAVEL LOG", `<div class="lb-scroll" id="lb-log"></div>`, `<span class="lb-note">${count(reply.total, "SESSION")}${since}</span>`);
    const log = $("lb-log");
    watchIn(log);
    log.addEventListener("scroll", markCurrent, { passive: true });
    for (const type of ["pointerdown", "wheel"]) log.addEventListener(type, () => (held = undefined), { passive: true });
    // The list can be scrolled further than the log, so its end loads more too.
    const list = $("lb-list");
    list.addEventListener("scroll", () => {
      if (list.scrollTop + list.clientHeight > list.scrollHeight - 600) loadOlder();
    }, { passive: true });
    addSessions(reply);
    markCurrent();
  });
}

let older: (() => void) | undefined;
function loadOlder(): void {
  const run = older;
  older = undefined;
  run?.();
}

function addSessions(reply: Reply<"sessions">): void {
  let day = heads.length ? dayKey(heads[heads.length - 1].started) : "";
  let cards = "";
  let sections = "";
  for (const h of reply.sessions) {
    const newDay = dayKey(h.started) !== day;
    day = dayKey(h.started);
    if (newDay) cards += `<h3 class="lb-day">${dayHeading(h.started)}</h3>`;
    cards += `<button class="lb-card" type="button" data-started="${h.started}">${cardHtml(h)}</button>`;
    sections +=
      `<section class="lb-session" data-id="${h.started}">${newDay ? `<h3 class="lb-date">${dayHeading(h.started)}</h3>` : ""}` +
      `<div class="lb-bar">${barHtml(h)}</div><ol class="lb-rows"></ol></section>`;
  }
  heads.push(...reply.sessions);
  $("lb-list").insertAdjacentHTML("beforeend", cards);
  $("lb-log").insertAdjacentHTML("beforeend", sections);
  for (const h of reply.sessions) {
    const el = sessionEl(h.started)!;
    whenNear(el, () => loadSession(h.started));
  }
  if (!reply.more) return;
  const last = reply.sessions[reply.sessions.length - 1];
  older = () => ask({ what: "sessions", before: last.started }, addSessions);
  whenNear(sessionEl(last.started)!, () => {
    loadSession(last.started);
    loadOlder();
  });
}

const cardHtml = (h: SessionHead) =>
  `<span class="s">${span(h)}</span><span class="p">${hours(h.play_s)}</span><span class="n">${trips(h)}</span>${h.live ? LIVE : ""}`;

const barHtml = (h: SessionHead) =>
  `<span class="s">${span(h)}</span>${h.live ? LIVE : ""}<span class="n">${hours(h.play_s)}&nbsp;&nbsp;·&nbsp;&nbsp;${trips(h)}</span>` +
  (h.uec === undefined ? "" : `<span class="u" data-sev="${changeSev(h.uec)}">${change(h.uec)} aUEC</span>`);

function loadSession(started: number): void {
  ask({ what: "session", started }, ({ head, log }) => {
    const el = sessionEl(started);
    const card = cardEl(started);
    if (!el || !card) return;
    card.innerHTML = cardHtml(head);
    el.querySelector(".lb-bar")!.innerHTML = barHtml(head);
    el.querySelector(".lb-rows")!.innerHTML = rowsHtml(head.started, log);
    const i = heads.findIndex((h) => h.started === started);
    if (i >= 0) heads[i] = head;
  });
}

/** The entries, newest first. Past midnight a small line says which date they belong to. */
function rowsHtml(started: number, log: LogEntry[]): string {
  let day = dayKey(started);
  let html = "";
  for (const e of log) {
    if (dayKey(e.at) !== day) html += `<li class="lb-midnight">${dayName(e.at)}</li>`;
    day = dayKey(e.at);
    const sev = e.kind === "landed" ? GRADE_SEV[(e.detail ?? "").split(" · ")[0]] ?? "" : "";
    html +=
      `<li data-kind="${e.kind}" data-sev="${sev}"><span class="tm">${clock(e.at)}</span>` +
      `<svg class="lb-rail" aria-hidden="true"><rect/><circle/></svg>` +
      `<span class="tt">${esc(e.title)}</span><span class="td">${esc(e.detail ?? "")}</span></li>`;
  }
  return html;
}

function refreshLive(): void {
  if ($("logbook").hidden || tab !== "travel") return;
  // Also once more after it ended, for its last entries.
  if (heads[0]?.live && sessionEl(heads[0].started)) loadSession(heads[0].started);
}

/** Marks the session at the top of the log in the list, and keeps its card in sight. */
function markCurrent(): void {
  const log = $("lb-log");
  const list = $("lb-list");
  if (!log || !list) return;
  let id = held;
  if (!id) {
    const top = log.scrollTop + 40;
    const all = log.children;
    let from = 0;
    let to = all.length - 1;
    while (from < to) {
      const mid = Math.ceil((from + to) / 2);
      if ((all[mid] as HTMLElement).offsetTop <= top) from = mid;
      else to = mid - 1;
    }
    id = (all[from] as HTMLElement | undefined)?.dataset.id;
  }
  const card = id ? cardEl(id) : undefined;
  if (!card || card.dataset.on === "true") return;
  for (const c of list.querySelectorAll<HTMLElement>('[data-on="true"]')) c.dataset.on = "false";
  card.dataset.on = "true";
  // From its date heading, so the first card of a day keeps its heading.
  const top = card.offsetTop - 30;
  if (top < list.scrollTop) list.scrollTop = top;
  else if (card.offsetTop + card.offsetHeight > list.scrollTop + list.clientHeight) {
    list.scrollTop = card.offsetTop + card.offsetHeight - list.clientHeight;
  }
}

function goTo(started: string): void {
  const el = sessionEl(started);
  if (!el) return;
  held = started;
  markCurrent();
  // Sessions around it grow as their entries arrive, so keep it at the top for a moment.
  const until = performance.now() + 1000;
  const align = () => {
    if (held !== started || !el.isConnected) return;
    $("lb-log").scrollTop = el.offsetTop;
    if (performance.now() < until) requestAnimationFrame(align);
  };
  align();
}

// ---- Landings ----

function drawLandings(): void {
  ask({ what: "landings" }, (reply) => {
    const body = $("lb-body");
    const s = reply.summary;
    setSub(count(s.total, "LANDING"));
    if (!s.total) {
      body.innerHTML = panel("lb-message", "LANDINGS", message("", "NO LANDINGS YET", "Your landings are listed here with their grade and speed."));
      return;
    }
    const grades: [string, string, number][] = [["SMOOTH", "good", s.smooth], ["ROUGH", "warning", s.rough], ["HARD", "danger", s.hard]];
    const fact = (k: string, v: number | undefined) => `<span class="k">${k}</span><span class="v">${speed(v)}</span>`;
    const shown = reply.landings.slice(0, isPhone() ? 10 : 30).reverse();
    body.innerHTML =
      panel(
        "lb-summary",
        `LANDINGS · ${s.total.toLocaleString("en-US")}`,
        `<div class="lb-sum"><div class="lb-share"><span class="k">SMOOTH</span><span class="big">${Math.round((s.smooth / s.total) * 100)}<small>%</small></span></div>` +
          `<div class="lb-grades"><div class="lb-split">${grades.map(([, sev, n]) => (n ? `<i data-sev="${sev}" style="flex-grow:${n}"></i>` : "")).join("")}</div>` +
          grades.map(([name, sev, n]) => `<span class="lb-grade" data-sev="${sev}"><i class="sev" data-l="${sev}"></i><b>${name}</b><em>${n.toLocaleString("en-US")}</em></span>`).join("") +
          `</div><div class="lb-facts">${fact("SOFTEST", s.softest)}${fact("AVERAGE", s.average)}${fact("HARDEST", s.hardest)}</div></div>`,
      ) +
      panel(
        "lb-speeds",
        `TOUCHDOWN SPEED · LAST ${shown.length}`,
        linePlot(shown.map((l) => l.vsi), true) + `<div class="lb-ends"><span>OLDEST</span><span>LATEST</span></div>`,
      ) +
      panel(
        "lb-all",
        "ALL LANDINGS",
        `<div class="lb-land lb-land-h"><span>DATE</span><span>PLACE</span><span>SHIP</span><span>GRADE</span><span>SPEED</span><span>G</span></div>` +
          `<div class="lb-scroll" id="lb-landings"></div>`,
      );
    watchIn(isPhone() ? body : $("lb-landings"));
    addLandings(reply);
  });
}

function addLandings(reply: Reply<"landings">): void {
  const list = $("lb-landings");
  list.insertAdjacentHTML("beforeend", `<div class="lb-page">${reply.landings.map(landingHtml).join("")}</div>`);
  if (!reply.more) return;
  const before = reply.landings[reply.landings.length - 1].at;
  whenNear(list.lastElementChild!.lastElementChild!, () => ask({ what: "landings", before }, addLandings));
}

function landingHtml(l: LogbookLanding): string {
  const d = new Date(l.at);
  const year = d.getFullYear() === new Date().getFullYear() ? "" : ` ${d.getFullYear()}`;
  const sev = GRADE_SEV[l.grade] ?? "normal";
  return (
    `<div class="lb-land"><span class="d">${dayMonth(d)}${year} ${clock(l.at)}</span><span class="t">${esc(l.place)}</span><span class="t ship">${esc(l.ship)}</span>` +
    `<span class="g" data-sev="${sev}"><i class="sev" data-l="${sev}"></i>${esc(l.grade)}</span><span class="v">${speed(l.vsi)}</span>` +
    `<span class="v gs">${l.g == null ? "—" : `${l.g.toFixed(1)} G`}</span></div>`
  );
}

// ---- Trends ----

function drawTrends(): void {
  ask({ what: "trends", last: range }, ({ total, average, points }) => {
    setSub("PER SESSION");
    const fact = (k: string, v: string, sev = "") => `<div><span class="k">${k}</span><span class="v" data-sev="${sev}">${v}</span></div>`;
    const wallet = total.uec;
    const strip =
      `<section class="panel fig lb-totals"><i class="bracket tl"></i><i class="bracket br"></i>` +
      fact("SESSIONS", points.length.toLocaleString("en-US")) +
      fact("PLAY TIME", hours(total.play_s)) +
      fact("FLIGHTS", total.flights.toLocaleString("en-US")) +
      fact("JUMPS", total.jumps.toLocaleString("en-US")) +
      fact("<i>aUEC</i> CHANGE", wallet === undefined ? "—" : change(wallet), wallet === undefined ? "" : changeSev(wallet)) +
      `<div class="lb-segs">${RANGES.map(([n, label]) => `<button type="button" data-range="${n}" data-on="${n === range}">${label}</button>`).join("")}</div></section>`;

    if (points.length < 3) {
      const art = `<div class="lb-few">${Array.from({ length: 8 }, (_, i) => `<i data-on="${i < points.length}"></i>`).join("")}</div>`;
      $("lb-body").innerHTML =
        strip + panel("lb-message", "PER SESSION", message(art, `${points.length} OF 3 SESSIONS`, "Trends start with your third session."));
      return;
    }
    const uec = points.map((p) => p.uec);
    const known = uec.filter((v) => v !== undefined);
    const far = distanceUnit(Math.max(...points.map((p) => p.distance_m)));
    const longest = Math.max(...points.map((p) => p.play_s));
    const [perHour, hourUnit] = longest >= 3600 ? [3600, " h"] : [60, " min"];
    const most = Math.max(...known.map(Math.abs), 0);
    const [money, moneyUnit] = most >= 1e6 ? [1e6, " M"] : most >= 1000 ? [1000, " k"] : [1, ""];
    $("lb-body").innerHTML =
      strip +
      graph("PLAY TIME", hours(average.play_s), barPlot(points, points.map((p) => p.play_s / perHour), hourUnit)) +
      graph("aUEC CHANGE", average.uec === undefined ? "—" : change(average.uec), barPlot(points, uec.map((v) => (v === undefined ? undefined : v / money)), moneyUnit, true)) +
      graph("DISTANCE", `≈ ${(average.distance_m / far.size).toFixed(1)} ${far.name}`, barPlot(points, points.map((p) => p.distance_m / far.size), isPhone() ? "" : ` ${far.name}`)) +
      graph("TOUCHDOWN SPEED", speed(total.vsi), linePlot(points.map((p) => p.vsi)) + days(points, true));
  });
}

const graph = (name: string, average: string, plot: string) =>
  panel("lb-graph", name, plot, `<span class="lb-avg"><span class="k">AVERAGE</span><span class="v">${average}</span></span>`)
    // The game writes its currency with a small a.
    .replace("AUEC CHANGE", "aUEC CHANGE");

function distanceUnit(m: number): { size: number; name: string } {
  if (m >= 1e9) return { size: 1e9, name: "Gm" };
  if (m >= 1e6) return { size: 1e6, name: "Mm" };
  return { size: 1e3, name: "km" };
}

/** The smallest round step that needs at most `most` lines above and below zero. */
function niceStep(high: number, low: number, most: number): number {
  for (let ten = 10 ** Math.floor(Math.log10(Math.max(high, -low, 1e-6) / most)); ; ten *= 10) {
    for (const step of [1, 2, 2.5, 5].map((n) => n * ten)) {
      if (Math.ceil(high / step) + Math.ceil(-low / step) <= most) return step;
    }
  }
}

const tick = (n: number) => String(Number(n.toFixed(2)));

/** Horizontal lines with their value; the top one also has the unit. */
function gridHtml(top: number, bottom: number, step: number, unit: string): string {
  let html = "";
  for (let i = Math.round(top / step); i >= Math.round(bottom / step); i--) {
    const v = i * step;
    html += `<i class="lb-h" data-zero="${i === 0}" style="top:${((top - v) / (top - bottom)) * 100}%"><span>${tick(v)}${v === top ? unit : ""}</span></i>`;
  }
  return html;
}

/** One bar per session. `signed` bars go up in green or down in orange. */
function barPlot(points: TrendPoint[], values: (number | undefined)[], unit: string, signed = false): string {
  const known = values.filter((v) => v !== undefined);
  const high = Math.max(...known, 0);
  const low = Math.min(...known, 0);
  const step = high || low ? niceStep(high, low, isPhone() ? 3 : 4) : 1;
  const top = Math.ceil(high / step) * step || (low ? 0 : step);
  const bottom = Math.floor(low / step) * step;
  const y = (v: number) => ((top - v) / (top - bottom)) * 100;
  const bars = values.map((v, i) =>
    v
      ? `<i class="lb-b" data-last="${i === values.length - 1}" data-sev="${signed ? changeSev(v) : ""}" ` +
        `style="left:${((i + 0.5) / values.length) * 100}%;width:${59.4 / values.length}%;top:${y(Math.max(v, 0))}%;height:${y(Math.min(v, 0)) - y(Math.max(v, 0))}%"></i>`
      : "",
  );
  return `<div class="lb-plot">${gridHtml(top, bottom, step, unit)}${bars.join("")}</div>${days(points)}`;
}

/** The day of each session under the graph; many sessions share ten labels, or six over months. */
function days(points: TrendPoint[], line = false): string {
  const last = points.length - 1;
  const long = points[last].started - points[0].started > 60 * 86_400_000;
  const every = Math.ceil(points.length / (long ? 6 : 10));
  let month: number | undefined;
  let html = "";
  points.forEach((p, i) => {
    if ((last - i) % every) return;
    const d = new Date(p.started);
    // A phone has no room for the month.
    const turned = month !== undefined && month !== d.getMonth() && !isPhone();
    if (month === undefined) html += `<b>${MONTHS[d.getMonth()]}</b>`;
    month = d.getMonth();
    const x = line ? (last ? i / last : 0.5) : (i + 0.5) / points.length;
    html += `<span data-last="${i === last}" data-wide="${turned}" style="left:${x * 100}%">${turned ? dayMonth(d) : d.getDate()}</span>`;
  });
  return `<div class="lb-days${line ? " line" : ""}">${html}</div>`;
}

/** Touchdown speeds as a line with a mark in the shape of each grade. */
function linePlot(vsis: (number | undefined)[], named = false): string {
  const at = vsis.map((v, i) => ({ v: Math.abs(v ?? 0), x: vsis.length > 1 ? (i / (vsis.length - 1)) * 100 : 50, known: v != null })).filter((p) => p.known);
  const high = Math.max(12, ...at.map((p) => p.v));
  // Lines on the limits of the grades (4 and 8 m/s), unless a crash needs a far longer scale.
  const step = 4 * Math.ceil(high / 24);
  const top = Math.ceil(high / step) * step;
  const y = (v: number) => (1 - v / top) * 100;
  const line = at.map((p) => `${p.x.toFixed(2)},${y(p.v).toFixed(2)}`).join(" ");
  const area = at.length ? `${at[0].x},100 ${line} ${at[at.length - 1].x},100` : "";
  const marks = at.length > 60 ? "" : at.map((p) => `<i class="lb-m" data-sev="${gradeOf(p.v)}" style="left:${p.x}%;top:${y(p.v)}%"></i>`).join("");
  const bands: [string, string, number][] = [["HARD", "danger", (8 + top) / 2], ["ROUGH", "warning", 6], ["SMOOTH", "good", 2]];
  return (
    `<div class="lb-plot line">${gridHtml(top, 0, step, " m/s")}` +
    Array.from({ length: 7 }, (_, i) => `<i class="lb-v" style="left:${(i / 6) * 100}%"></i>`).join("") +
    `<div class="lb-line"><svg viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true"><polygon points="${area}"/><polyline points="${line}"/></svg>${marks}</div>` +
    (named ? bands.map(([name, sev, v]) => `<span class="lb-band" data-sev="${sev}" style="top:${y(v)}%">${name}</span>`).join("") : "") +
    `</div>`
  );
}
