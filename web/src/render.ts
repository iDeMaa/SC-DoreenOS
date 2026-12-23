// Draws a View: header, summary strip, and the page's panels.
//
// The PC sends a new View up to 20 times a second. Each panel is rendered to an HTML string and
// only replaced when that string changed, so a still panel keeps its DOM (and its animations).
// Every text from the PC goes through esc(): ship and place names come from the game.

import type { Annunciator, Contract, Panel, Readout, Row, Toggle, View } from "./protocol";
import { clearChecks, isTicked, tickTime, toggleTick } from "./checks";
import { onViewForPresses, pressLook, tapButton, tapTimer } from "./presses";
import {
  FIGMA_PAGES, MERGED, PROC_NOTES, addMark, clock, figmaReadouts, gunList, localButtons, mark, pageStatus, pinged, readiness,
  noHeading, recent, resetSession, shown, trackClocks, worded,
} from "./pages";
import { bootView, notInGameHtml, offlineHtml, trackKnown } from "./status";
import { retryNow } from "./link";
import { hiddenPanels, pickProcedure, procTabs, shipPanelHtml, touchdownCard, trackApproach } from "./ships";
import { logbookSub } from "./logbook";
import { prefs } from "./settings";
import { makerBadge, setSkin } from "./makers";
import { frozen, lampCounts, openProblem, renderAlerts } from "./alerts";
import { miningPanel, timerChip } from "./mining";
import { swapHtml } from "./motion";
import { blockClass, isPhone, onPhoneChange, phoneBlocks, phoneSub, phoneSummary } from "./phone";

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;

/** Grid areas per page, by panel id (see AREA_OF). Panels without an area flow at the end. */
const AREAS: Partial<Record<View["page"], string>> = {
  flight: `"fuel session assists" "procedure log assists" "location location location" "systems systems systems"`,
  approach: `"procedure vsi commands" "procedure profile commands" "location location location" "log log log"`,
  landed: `"procedure ship readiness" "procedure power access" "procedure location location" "debrief debrief debrief"`,
  quantum: `"procedure jump fuel" "procedure phases dropout" "procedure drive dropout" "procedure location location" "log log log"`,
  on_foot: `"vitals air your_ship" "procedure air your_ship" "location location location" "recent recent recent"`,
  eva: `"oxygen air procedure" "location location location" "recent recent recent"`,
  downed: `"vitals procedure read_out" "location location location" "recent recent recent"`,
  combat: `"shields threats weapons" "readiness readiness readiness" "buttons buttons buttons"`,
  missiles: `"shields threats weapons" "readiness readiness readiness" "buttons buttons buttons"`,
  turret: `"shields threats gunner" "location location location" "buttons buttons buttons"`,
  crew: `"shields journey you" "location location location" "recent recent recent"`,
  salvage: `"safety station session" "location location location" "buttons buttons buttons"`,
  scanning: `"signature ping search_log" "location location location" "buttons buttons buttons"`,
  refuel: `"fuel station procedure" "location location location" "buttons buttons buttons"`,
};

/** Someone at a laser seat doesn't fly, so there is no position to hold. */
const areas = (view: View) =>
  view.page !== "mining"
    ? (AREAS[view.page] ?? "")
    : view.panels.some((p) => p.id === "hold")
      ? `"hold volatile" "controls controls"`
      : `"controls volatile"`;

/** Panels that take turns in one place, such as the two Landed procedures. */
const AREA_OF: Record<string, string> = {
  preflight: "procedure",
  shutdown: "procedure",
  prejump: "procedure",
  arrival: "procedure",
  controls_off: "controls",
};

/** Toggle panels drawn as big buttons only (state under the label), not label rows. */
const RAILS = new Set(["assists", "systems", "power", "dropout", "buttons"]);

export function esc(text: string): string {
  return text.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
}

const pad2 = (n: number) => String(n + 1).padStart(2, "0");

/** The last HTML drawn for each panel id, to skip panels that didn't change. */
let drawn = new Map<string, string>();
let drawnPage = "";
let current: View | undefined;

/** Draws `view`. Safe to call on every message. */
export function renderView(view: View): void {
  localClocks(view);
  current = view;
  trackClocks(view);
  trackApproach(view);
  touchdownCard(view);
  trackKnown(view);
  bootView(view);
  document.body.dataset.fig = String(FIGMA_PAGES.has(view.page));
  document.body.dataset.page = view.page;
  onViewForPresses(view);
  renderHeader(view);
  renderAlerts(view);
  renderStrip(view);
  renderPanels(view);
}

function renderHeader(view: View): void {
  const ship = view.ship;
  // Not in a vehicle, also under a pinned ship page: the player (Figma On foot, EVA, Downed): "UEE", handle, CITIZEN · state.
  const player = view.player && !/^[-—]+$/.test(view.player) ? view.player : "";
  const state =
    view.auto === "downed" ? "INCAPACITATED" : view.auto === "eva" ? "EVA" : armistice(view) ? "ARMISTICE" : "ON FOOT";
  renderMaker(ship?.maker);
  $("ship-name").textContent = ship?.name || player.toUpperCase() || "NO SHIP";
  $("ship-sub").textContent = ship
    ? [ship.maker, ship.role].filter((s) => s && s !== "—").join(" · ")
    : `CITIZEN · ${state}`;
  $("mode-name").textContent = ship?.mode === "STEALTH" ? "STLTH" : ship?.mode || "—";
  $("mode").dataset.spooled = String(ship?.spooled ?? true);
  $("mode").hidden = false;
  renderAtc(view);
  $("pin").textContent = view.pinned ? "PINNED" : "AUTO";
  $("pin").dataset.on = String(view.pinned);
  $("bar-auto").dataset.on = String(!view.pinned);
  setHtml($("volatile"), timerChip(view));
  renderPageName();

  // Maker color on brackets and title slashes; values and states keep their own colors.
  setSkin(ship && prefs().theme === "maker" ? ship.maker : "");
}

/** The page's name, or the open sheet's. A phone also says there which ship and seat you're in. */
export function renderPageName(): void {
  const status = document.body.dataset.status;
  const phone = isPhone();
  const settings = !$("settings").hidden;
  const logbook = !$("logbook").hidden;
  const picker = phone && !$("picker").hidden;
  $("page").textContent = settings
    ? "SETTINGS"
    : logbook
    ? "LOGBOOK"
    : picker
      ? "SHOW PAGE"
      : status === "offline"
        ? "OFFLINE"
        : status === "not_in_game"
          ? "NOT IN GAME"
          : (current?.page ?? "—").replace(/_/g, " ").toUpperCase();
  placeTimer();
  $("bar-pages").dataset.on = String(picker);
  $("bar-settings").dataset.on = String(settings);
  if (phone) $("phone-sub").textContent = settings ? "DEVICE AND SESSION" : logbook ? logbookSub() : picker ? "PICK A PAGE TO PIN IT" : phoneSub(current);
}

/** Keeps the volatile timer just left of the page's name, however long that is. */
function placeTimer(): void {
  const el = $("volatile");
  el.hidden = !el.dataset.html;
  document.body.dataset.volatile = String(!el.hidden);
  if (!el.hidden) el.style.setProperty("--title", `${$("page").offsetWidth}px`);
}

/** The header box: the ship maker's logo, its short code without one, or "UEE" on foot. */
function renderMaker(maker: string | undefined): void {
  const box = $("maker-code");
  const badge = maker === undefined ? { url: undefined, wide: false, code: "UEE" } : makerBadge(maker);
  box.dataset.logo = String(badge.url !== undefined);
  box.dataset.wide = String(badge.wide);
  box.setAttribute("aria-label", maker ?? "UEE");
  setHtml(box, badge.url ? `<i style="--logo:url('${badge.url}')"></i>` : esc(badge.code));
}

/** Clock values arrive as a moment; this device shows them as its own local "HH:MM". */
function localClocks(view: View): void {
  for (const panel of view.panels) {
    if (panel.kind !== "readouts") continue;
    for (const r of panel.items) {
      if (r.at === undefined) continue;
      const d = new Date(r.at);
      r.text = `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
      r.severity = "normal";
    }
  }
}

/** The header's ATC button (by design): request landing from any page, with press feedback. */
function renderAtc(view: View): void {
  const atc = view.header?.find((t) => t.id === "atc");
  const el = $("atc");
  const bar = $("bar-atc");
  el.hidden = !atc;
  bar.setAttribute("aria-disabled", String(!atc?.pressable));
  if (!atc) return;
  const look = pressLook(view.page, atc.id);
  el.textContent = look?.text ?? atc.button;
  el.dataset.pressable = String(atc.pressable);
  el.dataset.press = look?.look ?? "";
  bar.dataset.press = look?.look ?? "";
  bar.querySelector("span")!.textContent = look?.text ?? "ATC";
  el.setAttribute("aria-disabled", String(!atc.pressable));
}

/** Wires the ATC button: one tap asks the PC to fire the request. */
export function initAtc(): void {
  for (const id of ["atc", "bar-atc"]) {
    $(id).addEventListener("click", () => {
      const atc = current?.header?.find((t) => t.id === "atc");
      if (current && atc) tapButton(current, atc);
    });
  }
  // A window that crosses the phone width gets the other layout.
  onPhoneChange(() => {
    drawnPage = "";
    if (current) renderView(current);
    else renderPanels(undefined);
  });
}

function armistice(view: View): boolean {
  for (const p of view.panels) {
    if (p.kind === "readouts" && p.items.some((r) => r.id === "armistice_zone" && r.text === "ARMISTICE")) return true;
  }
  return false;
}

function renderStrip(view: View): void {
  if (isPhone()) {
    setHtml($("summary"), phoneSummary(view));
    setHtml($("lamps"), view.page === "mining" ? lampsHtml(view) : "");
    return;
  }
  // Mining keeps the strip for one line: all is well, or what isn't.
  if (view.page === "mining") {
    setHtml($("summary"), "");
    setHtml($("lamps"), lampsHtml(view));
    return;
  }
  const summary = view.panels.find((p) => p.id === "summary");
  const items = summary?.kind === "readouts" ? summary.items : [];
  const fig = FIGMA_PAGES.has(view.page);
  setHtml(
    $("summary"),
    items
      .filter((raw) => !(fig && noHeading(raw)))
      .map((raw) => {
        const r = fig ? worded(raw) : raw;
        // The frames show aUEC without its unit, and count the time down or out on EVA.
        const v = fig && DEVICE_VALUES.has(r.id)
          ? shown(r)
          : `${esc(r.text)}${fig && r.id === "uec" ? "" : unit(r)}`;
        const sev =
          fig && r.id === "session_time"
            ? "normal"
            : fig && r.id === "downed_for"
            ? "danger"
            : fig && (r.id === "session_rate" || (r.id === "master_mode" && r.text === "STEALTH"))
              ? "good"
              : r.severity;
        return `<span class="sum" data-sev="${sev}"><span class="k">${esc(r.label)}</span><span class="v">${v}</span>${shape(sev)}</span>`;
      })
      .join(""),
  );
  setHtml(
    $("lamps"),
    FIGMA_PAGES.has(view.page) && view.game === "connected" ? pageStatus(view) : lampsHtml(view),
  );
}

/** A shape beside a colored strip value, so the color is never the only sign. */
const shape = (sev: string) =>
  sev === "warning" ? mark("warning") : sev === "danger" || sev === "critical" ? mark("danger") : "";

/** Strip values the device works out itself (clocks, the session's aUEC per hour). */
const DEVICE_VALUES = new Set(["downed_for", "eva_time", "session_time", "session_rate"]);

function lampsHtml(view: View): string {
  if (view.game !== "connected") {
    return `<span class="lamp" data-sev="warning"><i></i>GAME NOT LINKED</span>`;
  }
  if (!view.ship) return "";
  const lit = view.annunciators.filter((a) => a.severity !== "normal" && a.severity !== "off" && lampCounts(view, a.id));
  const low = openProblem();
  if (lit.length === 0 && !low && summaryEmpty(view)) {
    return "";
  }
  if (lit.length === 0 && low) {
    return `<span class="lamp" data-sev="${low.severity}">${mark(low.severity === "danger" ? "danger" : "warning")}${esc(low.text)}</span>`;
  }
  if (lit.length === 0) {
    return `<span class="lamp" data-sev="good"><i></i>SYSTEMS NOMINAL</span>`;
  }
  return lit.map(lamp).join("");
}

/** The strip has no value at all, such as in a seat the game reports nothing for. */
function summaryEmpty(view: View): boolean {
  const summary = view.panels.find((p) => p.id === "summary");
  return summary?.kind === "readouts" && summary.items.length > 0 && summary.items.every((r) => r.severity === "no_data");
}

const lamp = (a: Annunciator) =>
  `<span class="lamp" data-sev="${a.severity}" data-flash="${a.flashing}"><i></i>${esc(a.label)} ${
    a.severity === "warning" ? "CAUTION" : "WARNING"
  }</span>`;

function setHtml(el: HTMLElement, html: string): void {
  if (el.dataset.html !== html) {
    swapHtml(el, html);
    el.dataset.html = html;
  }
}

/** Draws the panels again with the current view, for a button whose press look changed. */
export function redrawPanels(): void {
  if (current) renderAtc(current);
  if (current) renderPanels(current);
  else renderPanels(undefined);
}

function renderPanels(view: View | undefined): void {
  const host = $("panels");
  // No PC, no game or the menus: the status pages (Figma Offline, Not in game).
  const pcLost = document.body.dataset.link !== "live" && !frozen();
  const status = !view || pcLost ? "offline" : view.game !== "connected" || view.page === "offline" ? "offline" : view.page === "not_in_game" ? "not_in_game" : "";
  if (status || !view) {
    const page = status || "offline";
    if (drawnPage !== page) {
      host.innerHTML = "";
      delete host.dataset.html;
      drawn = new Map();
      drawnPage = page;
    }
    host.dataset.page = page;
    host.style.gridTemplateAreas = "";
    document.body.dataset.status = page;
    renderPageName();
    $("mode-name").textContent = "—";
    setHtml(host, page === "offline" ? offlineHtml(pcLost) : notInGameHtml());
    return;
  }
  if (document.body.dataset.status) {
    delete document.body.dataset.status;
    renderPageName();
  }
  if (drawnPage !== view.page) {
    // Each visit starts with fresh ticks (the list in a phone's block names its procedure).
    if (drawnPage) {
      for (const [id] of drawn) clearChecks(drawnPage, id);
      for (const el of host.querySelectorAll<HTMLElement>("[data-proc]")) clearChecks(drawnPage, el.dataset.proc!);
    }
    host.innerHTML = "";
    delete host.dataset.html;
    drawn = new Map();
    drawnPage = view.page;
    host.scrollTop = 0;
  }
  host.dataset.page = view.page;
  if (isPhone()) {
    renderPhone(host, view);
    return;
  }
  host.style.gridTemplateAreas = areas(view);

  const merged = MERGED[view.page] ?? {};
  const children = new Set(Object.values(merged).flat());
  const all = view.panels;
  const hidden = hiddenPanels(view);
  const panels = all.filter((p) => p.id !== "summary" && !children.has(p.id) && !hidden.has(p.id));
  const keep = new Set(panels.map((p) => p.id));
  // Go by what is on screen, not by `drawn`: a tap clears `drawn` to force a redraw, and a
  // procedure tab switch must still take the other procedure away.
  for (const el of host.querySelectorAll<HTMLElement>(":scope > section[data-id]")) {
    const id = el.dataset.id!;
    if (!keep.has(id)) {
      el.remove();
      drawn.delete(id);
      // A procedure that went away starts fresh next time (not one behind the other tab).
      if (!hidden.has(id)) clearChecks(view.page, id);
    }
  }

  let before: Element | null = null;
  for (const raw of panels) {
    const panel: Panel =
      raw.id === "buttons" && raw.kind === "toggles" ? { ...raw, items: localButtons(view, raw.items) } : raw;
    const extra = (merged[panel.id] ?? []).map((id) => all.find((p) => p.id === id)).filter((p): p is Panel => !!p);
    const html = view.page === "mining"
      ? miningPanel(view, panel)
      : panel.id === "location" && panel.kind === "readouts"
      ? FIGMA_PAGES.has(view.page)
        ? figmaLocationHtml(panel.items, view.contract)
        : locationHtml(panel.items, view.contract, view.page === "landed" || view.page === "quantum")
      : shipPanelHtml(view, panel, extra) ?? figmaHtml(view, panel, extra) ?? panelHtml(view.page, panel);
    let el = host.querySelector<HTMLElement>(`:scope > [data-id="${CSS.escape(panel.id)}"]`);
    if (!el) {
      el = document.createElement("section");
      el.dataset.id = panel.id;
      el.dataset.area = AREA_OF[panel.id] ?? panel.id;
      el.style.gridArea = el.dataset.area;
      host.insertBefore(el, before ? before.nextSibling : host.firstChild);
    }
    el.className = `panel panel-${panel.kind}${RAILS.has(panel.id) ? " rail" : ""}${FIGMA_PAGES.has(view.page) ? " fig" : ""}`;
    el.dataset.alert = alertOf(view, panel);
    if (drawn.get(panel.id) !== html) {
      replaceKeepingScroll(el, BRACKETS + html);
      drawn.set(panel.id, html);
    }
    before = el;
  }
}

/** The phone's own order and panels (src/phone.ts). */
function renderPhone(host: HTMLElement, view: View): void {
  host.style.gridTemplateAreas = "";
  // Their own ids, so the wide pages' panel rules in style.css don't reach them.
  const blocks = phoneBlocks(view).map((b) => ({ ...b, id: `p-${b.id}` }));
  const keep = new Set(blocks.map((b) => b.id));
  for (const el of host.querySelectorAll<HTMLElement>(":scope > section[data-id]")) if (!keep.has(el.dataset.id!)) el.remove();
  let before: Element | null = null;
  for (const b of blocks) {
    let el = host.querySelector<HTMLElement>(`:scope > [data-id="${CSS.escape(b.id)}"]`);
    if (!el) {
      el = document.createElement("section");
      el.dataset.id = b.id;
      drawn.delete(b.id);
      host.insertBefore(el, before ? before.nextSibling : host.firstChild);
    }
    el.className = blockClass(b);
    el.dataset.alert = b.tone ?? "";
    if (drawn.get(b.id) !== b.html) {
      swapHtml(el, b.bare ? b.html : BRACKETS + b.html);
      drawn.set(b.id, b.html);
    }
    before = el;
  }
}

/** A Figma page's own panel look; undefined keeps the generic one. */
function figmaHtml(view: View, panel: Panel, extra: Panel[]): string | undefined {
  if (!FIGMA_PAGES.has(view.page)) return undefined;
  if (panel.kind === "readouts") return figmaReadouts(view.page, panel, view, extra);
  if (panel.kind === "log") return recent(panel.title, panel.entries);
  if (panel.kind === "procedure") {
    if (panel.id === "readiness") return readiness(panel.rows);
    const sub = extra.find((p) => p.kind === "readouts");
    const subHtml = sub?.kind === "readouts" ? figmaReadouts(view.page, sub, view, []) ?? "" : "";
    const notes = PROC_NOTES[view.page] ? `<p class="fnote">${esc(PROC_NOTES[view.page])}</p>` : "";
    return procedureHtml(view.page, panel.id, panel.title, panel.code, panel.rows, true) + notes + subHtml;
  }
  return undefined;
}

/** Frames that light up with their content (Figma): a hazardous environment in amber. */
function alertOf(view: View, panel: Panel): string {
  if (view.page === "downed" && panel.id === "vitals") return "danger";
  if (!FIGMA_PAGES.has(view.page) || panel.id !== "air" || panel.kind !== "readouts") return "";
  const air = panel.items[0];
  return air && air.severity !== "no_data" && air.text !== "—" && air.text.toUpperCase() !== "BREATHABLE" && view.page === "eva"
    ? "warning"
    : "";
}

/** The two bright corner brackets of the panel frame (see .bracket in style.css). */
const BRACKETS = `<i class="bracket tl"></i><i class="bracket br"></i>`;

/** Replaces a panel's content but keeps where its lists were scrolled to, so a new value or a
 *  tick doesn't jump a long checklist back to the top. */
function replaceKeepingScroll(el: HTMLElement, html: string): void {
  const lists = () => [...el.querySelectorAll<HTMLElement>(".prows, .trows")];
  const scrolled = lists().map((list) => list.scrollTop);
  swapHtml(el, html);
  lists().forEach((list, i) => {
    if (scrolled[i]) list.scrollTop = scrolled[i];
  });
}

export function title(text: string): string {
  return text ? `<h2 class="ptitle"><b>//</b> ${esc(text.toUpperCase())}</h2>` : "";
}

export const unit = (r: Readout) => (r.unit ? `<span class="u">${esc(r.unit)}</span>` : "");

function panelHtml(page: string, panel: Panel): string {
  switch (panel.kind) {
    case "readouts":
      if (panel.id === "vsi") return title(panel.title) + vsiHtml(panel.items[0]);
      if (panel.id === "air") return title(panel.title) + airHtml(panel.items);
      return title(panel.title) + readoutsHtml(panel.items);
    case "toggles":
      return RAILS.has(panel.id)
        ? title(panel.title) + railHtml(page, panel.items)
        : title(panel.title) + togglesHtml(page, panel.items);
    case "procedure":
      return procedureHtml(page, panel.id, panel.title, panel.code, panel.rows);
    case "phases":
      return (
        title(panel.title) +
        `<ol class="phases">${panel.steps
          .map((s, i) => {
            const state = panel.current === null ? "" : i < panel.current ? "past" : i === panel.current ? "now" : "";
            return `<li data-state="${state}">${esc(s)}</li>`;
          })
          .join("")}</ol>`
      );
    case "guns":
      return title(panel.title) + gunList(panel.items);
    case "log":
      return title(panel.title) + recent("", panel.entries);
  }
}

function readoutsHtml(items: Readout[]): string {
  if (items.length === 0) return `<p class="empty">No entries yet</p>`;
  const bars = items.filter((r) => r.bar);
  const cells = items.filter((r) => !r.bar);
  return (
    bars.map(barHtml).join("") +
    (cells.length ? `<div class="cells">${cells.map(cellHtml).join("")}</div>` : "")
  );
}

/** Helmet verdict from the first item (breathable or not), then the other values as rows. */
function airHtml(items: Readout[]): string {
  const [air, ...rest] = items;
  if (!air) return "";
  const known = air.severity !== "no_data" && air.text !== "—";
  const ok = air.text === "BREATHABLE";
  const verdict = !known ? "—" : ok ? "AIR OK · HELMET OPTIONAL" : "HAZARDOUS · HELMET ON";
  const sev = !known ? "no_data" : ok ? "good" : "warning";
  return (
    `<div class="air-verdict" data-sev="${sev}"><i></i><span>${verdict}</span></div>` +
    `<div class="air-rows">${rest
      .map(
        (r) =>
          `<div class="air-row" data-sev="${r.severity}"><i></i><span class="k">${esc(r.label)}</span>` +
          `<span class="v">${esc(r.text)}${unit(r)}</span></div>`,
      )
      .join("")}</div>`
  );
}

/** Vertical-speed gauge: 0 to -12 m/s, smooth above -4, rough to -8, hard below (the grade lines). */
function vsiHtml(r: Readout | undefined): string {
  if (!r) return "";
  const n = Number.parseFloat(r.text);
  const known = Number.isFinite(n);
  // Strictly above the line, as the PC grades: -4.0 is already ROUGH.
  const verdict = !known ? "—" : n > -4 ? "SMOOTH" : n > -8 ? "ROUGH" : "HARD";
  const sev = !known ? "no_data" : n > -4 ? "good" : n > -8 ? "warning" : "danger";
  // Clamped to the scale: anything past -12 m/s sits at the bottom of the red band.
  const pos = known ? Math.min(12, Math.max(0, -n)) / 12 : 0;
  const ticks = [0, 2, 4, 6, 8, 10, 12].map((t) => `<span style="top:${(t / 12) * 100}%">${t ? -t : 0}</span>`).join("");
  return (
    `<div class="vsi" data-sev="${sev}"><div class="vsi-read">` +
    `<span class="v">${esc(r.text)}${unit(r)}</span><span class="verdict"><i></i>${verdict}</span></div>` +
    `<div class="vsi-scale"><div class="bands"><b></b><b></b><b></b>` +
    (known ? `<span class="pointer" style="top:${(pos * 100).toFixed(1)}%"></span>` : "") +
    `</div>` +
    `<div class="ticks">${ticks}</div>` +
    `<div class="zones"><span data-sev="good" style="top:16.7%">SMOOTH</span>` +
    `<span data-sev="warning" style="top:50%">ROUGH</span><span data-sev="danger" style="top:83.3%">HARD</span></div>` +
    `</div></div>`
  );
}

export function cellHtml(r: Readout): string {
  return (
    `<div class="cell size-${r.size}" data-sev="${r.severity}">` +
    `<span class="k${/[a-z]/.test(r.label) ? " nocase" : ""}">${esc(r.label)}</span>` +
    `<span class="v">${esc(r.text)}${unit(r)}</span></div>`
  );
}

const SEGMENTS = 20;

export function barHtml(r: Readout): string {
  // No bar comes with a value the game doesn't send: the segments stay dark.
  const b = r.bar ?? { value: 0, min: 0, max: 1 };
  const span = b.max - b.min || 1;
  const lit = Math.round(Math.min(1, Math.max(0, (b.value - b.min) / span)) * SEGMENTS);
  const segs = Array.from({ length: SEGMENTS }, (_, i) => `<i${i < lit ? ' class="lit"' : ""}></i>`).join("");
  return (
    `<div class="barrow" data-sev="${r.severity}"><span class="k">${esc(r.label)}</span>` +
    `<span class="segs">${segs}</span><span class="v">${esc(r.text)}${unit(r)}</span></div>`
  );
}

/** The state word next to a setting, or the press feedback while a press is under way. */
function stateDot(page: string, t: Toggle): string {
  const on = t.on === true;
  const look = pressLook(page as View["page"], t.id);
  // A button with no state (Request landing) shows only its press feedback.
  if (t.momentary && !look) return "";
  return (
    `<span class="tstate" data-on="${on}" data-sev="${t.severity}" data-press="${look?.look ?? ""}">` +
    `<i></i>${esc(look?.text ?? t.text)}</span>`
  );
}

/** A button's attributes: what it fires, whether a tap does anything, and its press look. */
function buttonAttrs(page: string, t: Toggle): string {
  const look = pressLook(page as View["page"], t.id);
  return (
    `class="tbtn" data-on="${t.on === true}" data-item="${esc(t.id)}" role="button" ` +
    `data-pressable="${t.pressable}" aria-disabled="${!t.pressable}" data-press="${look?.look ?? ""}"`
  );
}

function togglesHtml(page: string, items: Toggle[]): string {
  return `<div class="trows">${items
    .map(
      (t) =>
        `<div class="trow"><div class="tlabel"><span class="tname">${esc(t.label)}</span>${stateDot(page, t)}</div>` +
        `<div ${buttonAttrs(page, t)}>${esc(t.button)}</div></div>`,
    )
    .join("")}</div>`;
}

export function railHtml(page: string, items: Toggle[]): string {
  return `<div class="rail-row">${items
    .map((t) => {
      const look = pressLook(page as View["page"], t.id);
      return (
        `<div ${buttonAttrs(page, t)}>` +
        `<span>${esc(t.button)}</span><small>${esc(look?.text ?? t.text)}</small></div>`
      );
    })
    .join("")}</div>`;
}

/** "42:18", "3 h 05" or "2 d 4 h" until `ms` (UTC). Empty once it has passed. */
export function timeLeft(ms: number, now = Date.now()): string {
  const s = Math.floor((ms - now) / 1000);
  if (s <= 0) return "ENDED";
  const d = Math.floor(s / 86400);
  const h = Math.floor((s % 86400) / 3600);
  const m = Math.floor((s % 3600) / 60);
  if (d > 0) return `${d} d ${h} h`;
  return h > 0 ? `${h} h ${String(m).padStart(2, "0")}` : `${m}:${String(s % 60).padStart(2, "0")}`;
}

function contractHtml(c: Contract, short = false): string {
  const ends = c.ends_at_unix_ms;
  return (
    `<div class="contract"><span class="k"><b>//</b> ${short ? "CONTRACT" : "TRACKED CONTRACT"}</span>` +
    `<span class="c-title">${esc(c.title)}</span>` +
    (c.objective
      ? `<span class="c-obj">${short ? "NEXT" : `OBJECTIVE ${Math.min(c.done + 1, c.total || 1)} OF ${c.total || 1}`} · ${esc(c.objective)}</span>`
      : "") +
    `</div>` +
    (ends !== undefined
      ? `<div class="loc c-time"><span class="k">ENDS IN</span><span class="law" data-ends="${ends}">${timeLeft(ends)}</span></div>`
      : "")
  );
}

function locationHtml(items: Readout[], contract?: Contract, short = false): string {
  const get = (id: string) => items.find((r) => r.id === id);
  const place = get("location");
  const system = get("location_system");
  const law = get("jurisdiction");
  const arm = get("armistice_zone");
  const armOn = arm?.text === "ARMISTICE";
  return (
    `<div class="loc"><span class="k">LOCATION</span>` +
    `<span class="place">${esc((place?.text ?? "—").toUpperCase())}</span>` +
    `<span class="sys"><span class="k">SYSTEM</span> ${esc((system?.text ?? "—").toUpperCase())}</span></div>` +
    `<div class="loc"><span class="k">LAW</span><span class="law">${esc((law?.text ?? "—").toUpperCase())}</span></div>` +
    `<div class="arm" data-on="${armOn}"><i></i>ARM ZONE ${armOn ? "ON" : arm?.text === "—" || !arm ? "—" : "OFF"}</div>` +
    (contract ? contractHtml(contract, short) : "")
  );
}

/** Figma location row: place and system, arm zone, then law, CrimeStat and aUEC when listed. */
function figmaLocationHtml(items: Readout[], contract?: Contract): string {
  const get = (id: string) => items.find((r) => r.id === id);
  const text = (r?: Readout) => esc((r?.text ?? "—").toUpperCase());
  const arm = get("armistice_zone");
  const armOn = arm?.text === "ARMISTICE";
  const known = arm && arm.text !== "—";
  const cs = get("crime_stat");
  const uec = get("uec");
  const session = get("uec_session");
  const csLevel = cs && cs.text !== "—" && cs.text !== "0" ? "warning" : "good";
  return (
    `<div class="floc"><span class="k">LOCATION</span><span class="place">${text(get("location"))}</span>` +
    `<span class="sys">${text(get("location_system"))}</span></div><i class="vr"></i>` +
    `<div class="farm" data-on="${armOn}">${mark(armOn ? "good" : known ? "off" : "nodata")}ARM ZONE&nbsp;&nbsp;${armOn ? "ON" : known ? "OFF" : "—"}</div><i class="vr"></i>` +
    `<div class="floc"><span class="k">LAW</span><span class="val">${text(get("jurisdiction"))}</span></div>` +
    (cs ? `<div class="floc"><span class="k">CRIMESTAT</span><span class="val" data-l="${csLevel}">${esc(cs.text)}</span></div>` : "") +
    (uec
      ? `<i class="vr"></i><div class="floc"><span class="k">aUEC</span><span class="val">${esc(uec.text)}</span>` +
        `<span class="sys">${session && session.text !== "—" ? `+${esc(session.text)} THIS SESSION` : "— THIS SESSION"}</span></div>`
      : "") +
    (contract ? contractHtml(contract) : "")
  );
}

function procedureHtml(page: string, id: string, name: string, code: string, rows: Row[], compact = false): string {
  const ticked = (r: Row) => r.state === "check" && isTicked(page, id, r.id);
  const done = rows.filter((r) => r.state === "done" || ticked(r)).length;
  const rowsHtml = rows
    .map((r, i) => {
      const state = ticked(r) ? "ticked" : r.state;
      const right =
        r.state === "check"
          ? ticked(r) ? (page === "refuel" ? tickTime(page, id, r.id) : "") : "CHECK"
          : compact && r.state === "no_data" && !r.value ? "—" : esc(r.value ?? "");
      const attrs = r.state === "check" ? ` data-check="${esc(r.id)}" role="checkbox" aria-checked="${ticked(r)}"` : "";
      // An open row with a button on the page that fixes it shows that button (Figma).
      const fix = r.press && r.state === "open" ? pageToggle(r.press) : undefined;
      const end = fix ? `<div ${buttonAttrs(page, fix)}>${esc(fix.button)}</div>` : `<span class="val">${right}</span>`;
      return (
        `<li class="prow${fix ? " has-btn" : ""}" data-state="${state}"${attrs}><span class="n">${pad2(i)}</span>` +
        `<span class="icon"></span><span class="t">${esc(r.text)}</span>${end}</li>`
      );
    })
    .join("");
  if (compact) {
    // Figma On foot / EVA / Downed: "PROC 07 AWAY TEAM" on one line, the count at the right.
    return (
      `<div class="phead compact"><h2 class="pname"><span class="code">${esc(code)}</span> ${esc(name.toUpperCase())}</h2>` +
      (page === "on_foot" ? `<span class="count">${done} / ${rows.length}</span>` : "") +
      `</div><ol class="prows">${rowsHtml}</ol>`
    );
  }
  // Approach (Figma): a segmented progress line under the title.
  const progress =
    page === "approach"
      ? `<div class="pprog">${rows.map((_, i) => `<i${i < done ? ' class="lit"' : ""}></i>`).join("")}</div>`
      : "";
  return (
    (current ? procTabs(current, id) : "") +
    `<div class="phead"><div><span class="code">${esc(code)}</span><h2 class="pname">${esc(name.toUpperCase())}</h2></div>` +
    `<span class="count">${done} / ${rows.length}</span></div>${progress}<ol class="prows">${rowsHtml}</ol>`
  );
}

/** A button anywhere on the current page, by id. */
function pageToggle(id: string): Toggle | undefined {
  return current?.panels.flatMap((p) => (p.kind === "toggles" ? p.items : [])).find((t) => t.id === id);
}

/** Taps on panels. Tapping anywhere on a CHECK row ticks it on this device only (roleplay, not
 *  a game action); tapping a button asks the PC to fire its action (see presses.ts).
 *  The target is noted on pointerdown, because a new View can redraw the panel before the
 *  finger lifts; a drag (scrolling the list) doesn't count as a tap. */
export function initPanelTaps(): void {
  let down: { panel: string; row?: string; item?: string; local?: string; x: number; y: number } | undefined;
  $("panels").addEventListener("pointerdown", (event) => {
    const target = event.target as HTMLElement;
    if (target.closest("[data-retry]")) {
      retryNow();
      return;
    }
    const hold = target.closest<HTMLElement>("[data-hold]");
    if (hold) {
      startHold(hold);
      return;
    }
    const row = target.closest<HTMLElement>("[data-check]");
    const button = target.closest<HTMLElement>("[data-item]");
    const local = target.closest<HTMLElement>("[data-local]");
    const panel = (row ?? button ?? local)?.closest<HTMLElement>("[data-id]");
    down =
      panel && (row || button || local)
        ? {
            // A phone's checklist block names the procedure it shows.
            panel: row?.closest<HTMLElement>("[data-proc]")?.dataset.proc ?? panel.dataset.id!,
            row: row?.dataset.check,
            item: button?.dataset.item,
            local: local?.dataset.local,
            x: event.clientX,
            y: event.clientY,
          }
        : undefined;
  });
  // A finger that went further and came back isn't a tap either.
  window.addEventListener("pointermove", (event) => {
    if (down && Math.hypot(event.clientX - down.x, event.clientY - down.y) > 12) down = undefined;
  });
  window.addEventListener("pointerup", (event) => {
    endHold();
    const tap = down;
    down = undefined;
    if (!tap || !current) return;
    if (Math.hypot(event.clientX - tap.x, event.clientY - tap.y) > 12) return;
    if (tap.local || tap.item === "todo_mark") {
      // Tablet-only buttons: they never reach the game.
      if (tap.local === "timer") return tapTimer(current);
      if (tap.local === "reset") resetSession(current.page);
      else if (tap.local?.startsWith("tab:")) pickProcedure(current, tap.local.slice(4));
      else addMark(current);
      drawn.clear();
      renderPanels(current);
      return;
    }
    if (tap.item) {
      const panel = current.panels.find((p) => p.id === tap.panel);
      // A button in a procedure row repeats one of the page's buttons: look in every panel.
      const inPanel = panel?.kind === "toggles" ? panel.items.find((t) => t.id === tap.item) : undefined;
      const toggle =
        inPanel ??
        current.panels.flatMap((p) => (p.kind === "toggles" ? p.items : [])).find((t) => t.id === tap.item);
      if (toggle) tapButton(current, toggle);
      return;
    }
    if (!tap.row) return;
    toggleTick(current.page, tap.panel, tap.row);
    drawn.delete(isPhone() ? "p-procedure" : tap.panel);
    renderPanels(current);
  });
  window.addEventListener("pointercancel", () => {
    down = undefined;
    endHold(true);
  });
}

// ---- Hold to charge (Scanning ping): fills over 1.5 s; letting go when full sends the press ----

const CHARGE_MS = 1500;
let holding: { el: HTMLElement; start: number; frame: number } | undefined;

function startHold(el: HTMLElement): void {
  if (el.dataset.ready !== "true") return;
  const start = performance.now();
  const step = () => {
    if (!holding) return;
    const p = Math.min(100, ((performance.now() - start) / CHARGE_MS) * 100);
    // The panel may have been redrawn: find the ring again each frame.
    const ring = document.querySelector<HTMLElement>("[data-hold]");
    if (ring) {
      ring.style.setProperty("--p", String(p));
      ring.dataset.charging = "true";
      const b = ring.querySelector("b");
      if (b) b.textContent = String(Math.round(p));
    }
    holding.frame = requestAnimationFrame(step);
  };
  holding = { el, start, frame: requestAnimationFrame(step) };
}

function endHold(cancel = false): void {
  if (!holding) return;
  const { el, frame, start } = holding;
  const held = Math.round(performance.now() - start);
  holding = undefined;
  cancelAnimationFrame(frame);
  const ring = document.querySelector<HTMLElement>("[data-hold]");
  if (ring) {
    ring.style.setProperty("--p", "0");
    delete ring.dataset.charging;
  }
  // A short touch isn't a ping: it must be held at least a third of the way.
  if (cancel || held < CHARGE_MS / 3 || !current) return;
  const buttons = current.panels.find((p) => p.id === "buttons");
  const toggle = buttons?.kind === "toggles" ? buttons.items.find((t) => t.id === el.dataset.hold) : undefined;
  if (!toggle) return;
  // The game charges the ping while it's held: the PC holds it for as long as you did.
  tapButton(current, toggle, Math.min(held, 10_000));
  pinged();
  drawn.clear();
  renderPanels(current);
}

/** Keeps the header clock on local time. */
export function startClock(): void {
  const tick = () => {
    $("clock").textContent = new Date().toLocaleTimeString([], {
      hour: "2-digit",
      minute: "2-digit",
      hour12: false,
    });
  };
  tick();
  window.setInterval(tick, 10_000);
  // Contract countdowns tick here, so the PC doesn't resend the view every second.
  window.setInterval(() => {
    for (const el of document.querySelectorAll<HTMLElement>("[data-ends]")) {
      el.textContent = timeLeft(Number(el.dataset.ends));
    }
    for (const el of document.querySelectorAll<HTMLElement>("[data-since]")) {
      el.textContent = clock(Date.now() - Number(el.dataset.since), el.dataset.fmt);
    }
  }, 1000);
}

