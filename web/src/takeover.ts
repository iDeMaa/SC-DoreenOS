// Warnings that go beyond the banner (Figma 201:21874, phones in 201:21877): a red frame around
// the page for a missile, and the full screen for low oxygen and fuel. The PC says what is on and
// when nothing may cover the page (a fight, say); this file draws it and remembers what this
// device has already shown.

import { buzz } from "./haptics";
import { motionOff } from "./motion";
import type { Critical, View } from "./protocol";
import { prefs } from "./settings";

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const esc = (v: string) => v.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);

/** How long the frame pulses, and how long the full screen stays. */
const SHOW_MS = 3000;
/** Two full screens never follow each other directly. */
const GAP_MS = 5000;
/** A finger that was just lifted may still be about to click what it touched. */
const LIFT_MS = 50;
const SHRINK_MS = 400;

const NAMES: Record<Critical["id"], string> = { oxygen: "OXYGEN", h2_fuel: "HYDROGEN", qt_fuel: "QUANTUM FUEL" };

let view: View | undefined;
const fingers = new Set<number>();
let liftedAt = 0;

/** Every view from the PC, before it is drawn: a page change may wait, a warning doesn't. */
export function noteViewForTakeover(next: View): void {
  view = next;
  check();
}

export function initTakeover(): void {
  const lift = (e: PointerEvent) => {
    fingers.delete(e.pointerId);
    liftedAt = Date.now();
  };
  window.addEventListener("pointerdown", (e) => {
    if (e.isPrimary) fingers.clear(); // a lift the browser never told us about
    fingers.add(e.pointerId);
  }, true);
  window.addEventListener("pointerup", lift, true);
  window.addEventListener("pointercancel", lift, true);
  window.addEventListener("blur", () => fingers.clear());
  // On the click, not the touch: the finger is up by then, so nothing underneath gets it.
  $("takeover").addEventListener("click", finish);
  document.addEventListener("keydown", (e) => {
    if (open && !shrinking && ["Escape", "Enter", " "].includes(e.key)) {
      e.preventDefault();
      e.stopImmediatePropagation();
      finish();
    }
  }, true);
  // For everything that isn't a new view: the clocks, a lifted finger, a lost link.
  window.setInterval(check, 250);
}

function check(): void {
  const on = live() && prefs().takeover;
  drawFrame(on ? view?.missile : undefined);
  drawFull(on ? view?.critical ?? [] : []);
}

const live = () =>
  view?.game === "connected" &&
  document.body.dataset.link === "live" &&
  document.body.dataset.screen === "app" &&
  $("boot").hidden;

// ---- The missile frame ----

/** The missile last framed (its start time), since when, and the one tapped away. */
let missile: number | undefined;
let framedAt = 0;
let dismissed: number | undefined;

function drawFrame(at: number | undefined): void {
  const el = $("missile-frame");
  el.hidden = at === undefined || at === dismissed;
  if (el.hidden) return;
  if (at !== missile) {
    missile = at;
    framedAt = Date.now();
    buzz("missile");
  }
  el.dataset.look = !motionOff() && Date.now() - framedAt < SHOW_MS ? "pulse" : "steady";
}

/** The banner was tapped: the frame goes too, until the next missile. */
export function dismissMissile(): void {
  dismissed = view?.missile;
  check();
}

// ---- The full screen ----

/** The warnings this device has shown. */
const shown = new Set<string>();
/** The warnings on screen. */
let open: Set<string> | undefined;
let closesAt = 0;
let closedAt = 0;
let shrinking = false;

const key = (c: Critical) => `${c.id}:${c.at}`;

function drawFull(critical: Critical[]): void {
  if (shrinking) return;
  // Switched off: what is low now doesn't pop up later, when it is switched on again.
  if (!prefs().takeover) for (const c of view?.critical ?? []) shown.add(key(c));
  const due = critical.filter((c) => !shown.has(key(c)));
  if (open) {
    // A fight began, the link broke, or the problem is gone: the page is back at once. What
    // hasn't had its time shows again later.
    if (!due.length) return hide();
    for (const c of due) open.add(key(c));
    draw(due);
    if (Date.now() >= closesAt && !fingers.size) finish();
    return;
  }
  const now = Date.now();
  if (!due.length || fingers.size || now - liftedAt < LIFT_MS || now - closedAt < GAP_MS || document.hidden) return;
  open = new Set(due.map(key));
  closesAt = now + SHOW_MS;
  draw(due);
  $("takeover").hidden = false;
  window.setTimeout(check, SHOW_MS);
}

/** The first one large, the others in one line each. */
function draw([main, ...rest]: Critical[]): void {
  const dot = `  ·  `;
  const title = `<b><i></i>LOW ${NAMES[main.id]}</b>`;
  const note = `<span class="tk-note">${esc((main.notes ?? []).join(dot))}</span>`;
  const value = `<span class="tk-value">${esc(main.text)}<small>%</small></span>`;
  const more = rest.map(
    (c) => `<span class="tk-more"><i></i>${esc([`${NAMES[c.id]} ${c.text} %`, ...(c.notes ?? []).slice(0, 1)].join(dot))}</span>`,
  );
  setHtml($("tk-full"), title + value + note + more.join(""));
  setHtml($("tk-small"), `<div>${title}${note}</div>${value}`);
}

function setHtml(el: HTMLElement, html: string): void {
  if (el.dataset.html === html) return;
  el.innerHTML = html;
  el.dataset.html = html;
}

function hide(): void {
  $("takeover").hidden = true;
  open = undefined;
  closedAt = Date.now();
}

/** Its time is over, or it was tapped: it shrinks into the banner. Until it is gone it keeps
 *  taking the touches, so a second tap doesn't land on a button. */
function finish(): void {
  if (!open || shrinking) return;
  for (const k of open) shown.add(k);
  const box = $("takeover");
  const from = box.getBoundingClientRect();
  const to = $("alert").getBoundingClientRect();
  if (motionOff() || !to.height || !from.height) return hide();
  // In shares of the screen, so the page's zoom doesn't matter.
  const x = (v: number) => `${(v / from.width) * 100}%`;
  const y = (v: number) => `${(v / from.height) * 100}%`;
  shrinking = true;
  box.dataset.shrink = "true";
  box.style.setProperty("--shrink", `${SHRINK_MS}ms`);
  const move = $("tk-card").animate(
    [
      { inset: "0%" },
      { inset: `${y(to.top - from.top)} ${x(from.right - to.right)} ${y(from.bottom - to.bottom)} ${x(to.left - from.left)}` },
    ],
    { duration: SHRINK_MS, easing: "ease-in-out", fill: "forwards" },
  );
  // A timer, not the animation's own end: that never comes while the page is hidden.
  window.setTimeout(() => {
    hide();
    move.cancel();
    delete box.dataset.shrink;
    shrinking = false;
  }, SHRINK_MS);
}
