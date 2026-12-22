// Swiping between pages (Figma 201:21875, phone in 201:21877): left for the next page, right for
// the previous one, in the picker's order. The page follows the finger while a card slides in from
// the edge; once the card shows its page's name, lifting the finger opens that page.
//
// A swipe pins the page on the PC, like the picker, or turns AUTO back on when it lands on the page
// AUTO would show. The PC then sends the new page and motion.ts changes to it as usual.

import { PAGE_ORDER, tileOf } from "./pageorder";
import type { ClientMessage, Page, View } from "./protocol";
import { prefs } from "./settings";

/** A finger that moved less than this is a tap (render.ts has the same limit). */
const START_PX = 12;
/** From here the card shows the name, and lifting changes the page. */
const OPEN_PX = 80;
/** The name goes away again below this, so it doesn't flicker around the limit. */
const CLOSE_PX = 65;
/** Android keeps the screen's edges for its back gesture. */
const EDGE_PX = 24;
/** How far the first and last page give way. */
const END_PX = 36;
/** How long the card waits for the PC to send the new page. */
const ANSWER_MS = 1000;

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;

interface Drag {
  id: number;
  x: number;
  y: number;
  /** Where in the order the swipe starts. */
  from: number;
  /** 1 for the next page, -1 for the previous one, 0 until the finger has picked a direction. */
  step: number;
  open: boolean;
}

let send: (msg: ClientMessage) => boolean = () => false;
/** The newest view from the PC, which may not be on screen yet. */
let latest: View | undefined;
let drag: Drag | undefined;
/** The page asked for last, until the PC shows it: a second quick swipe goes on from there. */
let asked: Page | undefined;
let askedTimer: number | undefined;
/** Pages swiped to and not drawn yet, with the way the finger went. */
const swiped = new Map<Page, "left" | "right">();
let drawn: Page | undefined;
const fingers = new Set<number>();

const place = (page: Page | undefined) => PAGE_ORDER.findIndex(([p]) => page !== undefined && p === tileOf(page));

/** Wires the swipe to the link and starts watching fingers. */
export function initSwipe(sender: (msg: ClientMessage) => boolean): void {
  send = sender;
  $("swipe-ticks").innerHTML = "<i></i>".repeat(PAGE_ORDER.length);
  window.addEventListener("pointerdown", down, true);
  window.addEventListener("pointermove", move, true);
  window.addEventListener("pointerup", (e) => lift(e, true), true);
  window.addEventListener("pointercancel", (e) => lift(e, false), true);
  window.addEventListener("blur", () => {
    fingers.clear();
    stop();
  });
}

/** Every view from the PC, before it is drawn. */
export function noteViewForSwipe(view: View): void {
  latest = view;
  if (asked && tileOf(view.page) === asked) asked = undefined;
  if (!drag) return;
  // Downed and the menus take over, also in the middle of a swipe.
  if (place(view.page) < 0) stop();
  else if (drag.step) draw(drag);
}

/** A view was drawn: the page the card named has taken over, so the card goes. The line of the
 *  page change then moves the way the finger went (style.css reads data-wipe). */
export function onViewForSwipe(view: View): void {
  if (view.page !== drawn) {
    drawn = view.page;
    const page = tileOf(view.page);
    document.documentElement.dataset.wipe = swiped.get(page) ?? "right";
    swiped.delete(page);
  }
  if (!drag && document.body.dataset.swipe && view.page !== document.body.dataset.swipeFrom) clear();
}

/** Nothing lies over the page, and there is a PC to ask. */
function allowed(): boolean {
  return (
    prefs().swipe &&
    document.body.dataset.link === "live" &&
    !document.querySelector("#boot:not([hidden]), .overlay:not([hidden])")
  );
}

function down(e: PointerEvent): void {
  if (e.pointerType !== "touch") return;
  if (e.isPrimary) fingers.clear(); // a lift the browser never told us about
  fingers.add(e.pointerId);
  if (fingers.size > 1) return stop();
  const target = e.target as Element;
  const from = place(asked ?? latest?.page);
  if (from < 0 || place(latest?.page) < 0 || !allowed()) return;
  // While a page change runs, a touch lands on the root element instead of the page.
  const changing = target === document.documentElement && e.clientY > $("panels").getBoundingClientRect().top;
  if (!changing && (!target.closest(".strip, .panels") || target.closest("[data-hold]"))) return;
  if (e.clientX < EDGE_PX || e.clientX > document.documentElement.getBoundingClientRect().right - EDGE_PX) return;
  drag = { id: e.pointerId, x: e.clientX, y: e.clientY, from, step: 0, open: false };
}

function move(e: PointerEvent): void {
  if (!drag || e.pointerId !== drag.id) return;
  const dx = e.clientX - drag.x;
  const wide = Math.abs(dx);
  const tall = Math.abs(e.clientY - drag.y);
  if (!drag.step) {
    if (Math.max(wide, tall) < START_PX) return;
    if (wide < tall * 2) {
      if (tall >= START_PX) drag = undefined; // scrolling, or no clear direction
      return;
    }
    clear(); // the card of the swipe before this one makes way
  }
  drag.step = dx < 0 ? 1 : -1;
  drag.open = target(drag) !== undefined && wide >= (drag.open ? CLOSE_PX : OPEN_PX) && wide >= tall * 2;
  // At the first and last page it gives way less and less.
  const shift = target(drag) ? Math.min(wide, OPEN_PX) : END_PX * (1 - Math.exp(-wide / 60));
  $("app").style.setProperty("--swipe-shift", `${shift.toFixed(1)}px`);
  draw(drag);
}

/** The page this swipe leads to; nothing past the first and last one. */
const target = (d: Drag): [Page, string] | undefined => PAGE_ORDER[d.from + d.step];

/** Whether AUTO would show this page, so that going there turns AUTO on. */
const isAuto = (page: Page) => latest !== undefined && tileOf(latest.auto) === page;

function draw(d: Drag): void {
  const to = target(d);
  const body = document.body;
  body.dataset.swipe = to ? (d.open ? "open" : "started") : "end";
  body.dataset.swipeTo = d.step > 0 ? "next" : "previous";
  $("swipe-name").textContent = to?.[1] ?? "";
  $("swipe-auto").hidden = !to || !isAuto(to[0]);
  [...$("swipe-ticks").children].forEach((tick, i) => tick.classList.toggle("on", i === d.from));
}

function lift(e: PointerEvent, done: boolean): void {
  fingers.delete(e.pointerId);
  if (!drag || e.pointerId !== drag.id) return;
  const to = done && drag.open ? target(drag)?.[0] : undefined;
  if (!to || !allowed()) return stop();
  if (!send(isAuto(to) ? { type: "follow_auto" } : { type: "pin", page: to })) return stop();
  // The card stays until the new page is drawn. Without an answer, the old page slides back.
  asked = to;
  swiped.set(to, drag.step > 0 ? "left" : "right");
  drag = undefined;
  document.body.dataset.swipeFrom = latest?.page;
  window.clearTimeout(askedTimer);
  askedTimer = window.setTimeout(() => {
    asked = undefined;
    swiped.clear();
    if (!drag) back();
  }, ANSWER_MS);
}

/** Ends the swipe without a page change. */
function stop(): void {
  if (!drag) return;
  const moved = drag.step !== 0;
  drag = undefined;
  if (moved) back();
}

/** Slides the page back into place. */
function back(): void {
  if (!document.body.dataset.swipe) return;
  document.body.dataset.swipe = "back";
  window.setTimeout(() => {
    if (document.body.dataset.swipe === "back") clear();
  }, 160);
}

function clear(): void {
  delete document.body.dataset.swipe;
  delete document.body.dataset.swipeTo;
  delete document.body.dataset.swipeFrom;
}
