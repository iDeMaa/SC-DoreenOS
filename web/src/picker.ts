// Page picker, pinned toast and Settings (Figma 1:128).
//
// The picker opens from the page name or the AUTO/PINNED chip. Tapping a page pins it on the PC
// (the PC keeps it until FOLLOW AUTO, or until you get out of the seat). Urgent pages, such as
// Downed, still take over while pinned.

import { PAGE_ORDER, tileOf } from "./pageorder";
import { closeLogbook, openLogbook } from "./logbook";
import type { ClientMessage, Page, View } from "./protocol";
import { renderPageName } from "./render";
import { openSettings, prefs, settingsView } from "./settings";

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;

const pageName = (page: Page) => page.replace(/_/g, " ").toUpperCase();

let send: (msg: ClientMessage) => boolean = () => false;
let view: View | undefined;
/** The auto page the "AUTO WOULD SHOW" toast was dismissed for. */
let dismissedFor: Page | undefined;

/** Wires the picker to the link and its buttons. */
export function initPicker(sender: (msg: ClientMessage) => boolean): void {
  send = sender;
  $("page").addEventListener("click", () => open("picker"));
  $("page").addEventListener("keydown", (e) => {
    if (e.key === "Enter" || e.key === " ") open("picker");
  });
  $("pin").addEventListener("click", () => {
    // The chip toggles: AUTO pins the page on screen, PINNED goes back to auto.
    if (!view) return;
    if (view.pinned) send({ type: "follow_auto" });
    else send({ type: "pin", page: view.page });
  });
  $("follow-auto").addEventListener("click", () => {
    send({ type: "follow_auto" });
    close("picker");
  });
  $("picker-close").addEventListener("click", () => close("picker"));
  $("cog").addEventListener("click", () => open("settings"));
  $("settings-close").addEventListener("click", () => close("settings"));
  $("logbook-close").addEventListener("click", () => close("logbook"));
  // ALL ENTRIES on Flight's travel log.
  $("panels").addEventListener("click", (e) => {
    if ((e.target as HTMLElement).closest("[data-logbook]")) open("logbook");
  });
  $("toast-switch").addEventListener("click", () => send({ type: "follow_auto" }));
  // Dismissed until the PC would pick yet another page.
  $("toast-close").addEventListener("click", () => {
    dismissedFor = view?.auto;
    $("pin-toast").hidden = true;
  });
  $("tiles").addEventListener("click", (e) => {
    const tile = (e.target as HTMLElement).closest<HTMLElement>("[data-page]");
    if (!tile) return;
    if (tile.dataset.page === "settings" || tile.dataset.page === "logbook") {
      close("picker");
      open(tile.dataset.page);
      return;
    }
    send({ type: "pin", page: tile.dataset.page as Page });
    close("picker");
  });
  // The phone's bar: each one opens its sheet, or closes it again. AUTO works like the header chip.
  $("bar-pages").addEventListener("click", () => toggle("picker"));
  $("bar-settings").addEventListener("click", () => toggle("settings"));
  $("bar-auto").addEventListener("click", () => {
    $("pin").click();
    closeAll();
  });
  // A tap on the dimmed backdrop closes the sheet.
  for (const id of ["picker", "settings"]) {
    $(id).addEventListener("click", (e) => {
      if (e.target === e.currentTarget) close(id);
    });
  }
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape") closeAll();
  });
}

/** Keeps the tiles, the toast and Settings in step with the newest view. */
export function onViewForPicker(next: View): void {
  view = next;
  const pinned = next.pinned && next.auto !== next.page;
  if (next.auto !== dismissedFor) dismissedFor = undefined;
  $("pin-toast").hidden = !pinned || dismissedFor === next.auto || !prefs().toast;
  if (pinned) {
    $("toast-auto").textContent = pageName(next.auto);
    $("toast-sub").textContent = `You pinned ${pageName(next.page)}`;
  }
  if (!$("picker").hidden) drawTiles();
  settingsView(next);
  if (!$("settings").hidden) openSettings();
}

const SHEETS = ["picker", "settings", "logbook"];

function closeAll(): void {
  for (const id of SHEETS) if (!$(id).hidden) close(id);
}

function toggle(id: string): void {
  const opens = $(id).hidden;
  closeAll();
  if (opens) open(id);
}

function open(id: string): void {
  closeAll();
  $(id).hidden = false;
  renderPageName();
  if (id === "picker") drawTiles();
  if (id === "settings") openSettings(view);
  if (id === "logbook") openLogbook();
}

function close(id: string): void {
  $(id).hidden = true;
  if (id === "logbook") closeLogbook();
  renderPageName();
}

function drawTiles(): void {
  const tiles = PAGE_ORDER.map(([page, label]) => {
    const auto = view !== undefined && tileOf(view.auto) === page;
    const pinned = view?.pinned && view.page === page;
    const note = pinned ? "PINNED" : auto ? "AUTO NOW" : "";
    const state = pinned ? "pinned" : auto ? "auto" : "";
    return (
      `<button class="tile" type="button" data-page="${page}" data-state="${state}">` +
      `<span class="t-label">${label}</span><span class="t-note">${note}</span></button>`
    );
  });
  // These two open over the page and never pin one, so they aren't in PAGE_ORDER.
  const sheet = (id: string, label: string) =>
    `<button class="tile" type="button" data-page="${id}"><span class="t-label">${label}</span><span class="t-note"></span></button>`;
  tiles.splice(PAGE_ORDER.findIndex(([, label]) => label > "LOGBOOK"), 0, sheet("logbook", "LOGBOOK"));
  tiles.push(sheet("settings", "SETTINGS"));
  const html = tiles.join("");
  const host = $("tiles");
  if (host.dataset.html !== html) {
    host.innerHTML = html;
    host.dataset.html = html;
  }
}
