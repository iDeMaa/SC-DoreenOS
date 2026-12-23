// Button presses: tap (or tap twice for buttons that arm), send to the PC, and show what happened.
//
// A button goes through these looks, kept here per page + field:
//   armed    first tap on a button that arms; a second tap within 3 s sends it
//   sending  waiting for the PC's answer
//   waiting  the game took it; waiting up to 3 s (10 s for power) for telemetry to show it
//   refused  the PC or the game said no (the reason shows for 2.5 s)
//   noeffect the game took it, but the state didn't change in time
// Momentary buttons (no state, such as Request landing) show SENT for 1.5 s and never NO EFFECT.
// Only the PC can fire an action: this file only asks.

import { buzz, buzzOutcome } from "./haptics";
import type { ClientMessage, Page, PressOutcome, Toggle, View } from "./protocol";

export type PressLook = "armed" | "sending" | "waiting" | "refused" | "noeffect";

interface PressState {
  look: PressLook;
  /** What the button says while in this look. */
  text: string;
  /** When this look ends on its own (ms since page load). */
  until: number;
  /** `on` when the action went out, to spot the change. */
  baseline?: boolean | null;
  /** A button with no state: nothing to wait for after SENT. */
  momentary?: boolean;
}

const ARM_MS = 3000;
const ANSWER_MS = 5000;
/** How long the new state may take to show before NO EFFECT. Power takes seconds to spool
 *  up or down in game; switches like lights flip at once. */
const CHANGE_MS = 3000;
const POWER_CHANGE_MS = 10000;
const NOEFFECT_MS = 2500;
const MOMENTARY_SENT_MS = 1500;
const REFUSED_MS = 2500;

const changeMs = (k: string) => (k.split(":")[1]?.startsWith("pwr_") ? POWER_CHANGE_MS : CHANGE_MS);

const REASONS: Record<Exclude<PressOutcome, "sent">, string> = {
  not_allowed: "NOT ALLOWED",
  stale_page: "PAGE CHANGED",
  game_offline: "GAME OFFLINE",
  too_fast: "TOO FAST",
  blocked: "BLOCKED",
  game_error: "GAME ERROR",
};

const states = new Map<string, PressState>();
const pending = new Map<number, string>();
let nextSeq = 1;
let send: (msg: ClientMessage) => boolean = () => false;
let redraw: () => void = () => {};
let timer: number | undefined;

const key = (page: Page, item: string) => `${page}:${item}`;

/** Wires presses to the link (how to send) and the renderer (how to redraw). */
export function initPresses(sender: (msg: ClientMessage) => boolean, redrawPanels: () => void): void {
  send = sender;
  redraw = redrawPanels;
}

/** The look of a button right now, if it has one. */
export function pressLook(page: Page, item: string): PressState | undefined {
  return states.get(key(page, item));
}

/** A tap on a button. */
export function tapButton(view: View, toggle: Toggle, holdMs?: number): void {
  if (!toggle.pressable || view.game !== "connected") return;
  const k = key(view.page, toggle.id);
  const now = performance.now();
  const state = states.get(k);
  if (state && state.look !== "armed" && state.look !== "refused" && state.look !== "noeffect") {
    return; // already on its way
  }
  if (toggle.arm && state?.look !== "armed") {
    buzz("armed");
    set(k, { look: "armed", text: "TAP AGAIN", until: now + ARM_MS });
    return;
  }
  const seq = nextSeq++;
  const press: ClientMessage = { type: "press", seq, page: view.page, item: toggle.id };
  if (holdMs) press.hold_ms = holdMs;
  if (!send(press)) {
    buzz("refused");
    set(k, { look: "refused", text: "NO LINK", until: now + REFUSED_MS });
    return;
  }
  pending.set(seq, k);
  set(k, { look: "sending", text: "SENDING", until: now + ANSWER_MS, baseline: toggle.on, momentary: toggle.momentary });
}

/** The volatile timer's button, among the looks above. */
export const TIMER = "volatile_timer";

/** A tap on START TIMER, or on STOP TIMER, which needs two. The timer lives on the PC; the game is
 *  not touched. */
export function tapTimer(view: View): void {
  const k = key(view.page, TIMER);
  const running = view.volatile !== undefined;
  const now = performance.now();
  if (running && states.get(k)?.look !== "armed") {
    buzz("armed");
    set(k, { look: "armed", text: "TAP AGAIN", until: now + ARM_MS });
    return;
  }
  if (!send({ type: "volatile_timer", run: !running })) {
    buzz("refused");
    set(k, { look: "refused", text: "NO LINK", until: now + REFUSED_MS });
    return;
  }
  states.delete(k);
  redraw();
}

/** The PC's answer to one press. */
export function onPressResult(seq: number, outcome: PressOutcome): void {
  const k = pending.get(seq);
  pending.delete(seq);
  const state = k ? states.get(k) : undefined;
  if (!k || !state) return;
  const now = performance.now();
  buzzOutcome(outcome);
  if (outcome === "sent" && state.momentary) {
    set(k, { look: "waiting", text: "SENT", until: now + MOMENTARY_SENT_MS, baseline: state.baseline, momentary: true });
  } else if (outcome === "sent") {
    set(k, { look: "waiting", text: "SENT", until: now + changeMs(k), baseline: state.baseline });
  } else {
    set(k, { look: "refused", text: REASONS[outcome], until: now + REFUSED_MS });
  }
}

/** A new view: a button whose state changed is done. */
export function onViewForPresses(view: View): void {
  let changed = false;
  for (const panel of view.panels) {
    if (panel.kind !== "toggles") continue;
    for (const toggle of panel.items) {
      const k = key(view.page, toggle.id);
      const state = states.get(k);
      if (state && (state.look === "waiting" || state.look === "sending") && toggle.on !== state.baseline) {
        states.delete(k);
        changed = true;
      }
    }
  }
  if (changed) schedule();
}

function set(k: string, state: PressState): void {
  states.set(k, state);
  schedule();
  redraw();
}

/** Ends looks whose time is up, then waits for the next one. */
function schedule(): void {
  window.clearTimeout(timer);
  const now = performance.now();
  let expired = false;
  for (const [k, state] of states) {
    if (state.until > now) continue;
    expired = true;
    if (state.look === "waiting" && !state.momentary) {
      states.set(k, { look: "noeffect", text: "NO EFFECT", until: now + NOEFFECT_MS });
    } else {
      states.delete(k);
    }
  }
  if (expired) redraw();
  const next = Math.min(...[...states.values()].map((s) => s.until));
  if (Number.isFinite(next)) timer = window.setTimeout(schedule, Math.max(0, next - now) + 10);
}
