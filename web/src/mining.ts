// The Mining page (Figma 223:25579, phone 224:28111) and the volatile cargo timer in the header of
// every other page (224:29568, 228:28014). The page's one line for problems is the strip, see
// render.ts and alerts.ts.
//
// The timer lives on the PC, so every device shows the same one: a view carries when it started,
// and the device counts on from there.

import { clock, esc, ftitle } from "./pages";
import type { Block } from "./phone";
import { pressLook, TIMER } from "./presses";
import type { Panel, Readout, Toggle, View } from "./protocol";

const NO = "—";
const BRACKETS = `<i class="bracket tl"></i><i class="bracket br"></i>`;

const number = (r: Readout | undefined) => (r && r.severity !== "no_data" ? Number.parseFloat(r.text.replace(/,/g, "")) : NaN);
const whole = (n: number) => Math.round(n).toLocaleString("en-US");

const value = (label: string, id: string, text: string, unit: string) =>
  `<div class="mi-val" data-v="${id}"><span class="k">${label}</span><span class="v">${text}<small>${text === NO ? "" : unit}</small></span></div>`;

/** Speed with its drift bar (0 to 5 m/s), and the height above ground. */
function hold(view: View, items: Readout[], segments: number): string {
  const speed = items.find((r) => r.id === "speed");
  const n = number(speed);
  const height = number(items.find((r) => r.id === "radar_alt"));
  const lit = Number.isFinite(n) ? Math.round(Math.min(1, n / (speed?.bar?.max ?? 5)) * segments) : 0;
  // The game reads 0 in space: no ground, so no height.
  const ground = height > 0 || !view.ship;
  return (
    `<div class="mi-vals">${value("SPEED", "speed", !Number.isFinite(n) ? NO : n < 9.95 ? n.toFixed(1) : whole(n), "m/s")}` +
    `${ground ? value("HEIGHT", "height", Number.isFinite(height) ? whole(height) : NO, "m") : ""}</div>` +
    `<div class="mi-drift"><div class="mi-bar">${Array.from({ length: segments }, (_, i) => `<i${i < lit ? ' class="lit"' : ""}></i>`).join("")}</div>` +
    `<div class="mi-scale"><span>0</span><span>5 m/s</span></div></div>`
  );
}

/** A button for an action the game reports no state for (Figma HUD/Action button 224:26196): the
 *  small line says what happened to a press, else `note`. */
function action(attrs: string, word: string, note: string, press?: { look: string; text: string }): string {
  const small = press?.text ?? note;
  return (
    `<div class="panel act" role="button" ${attrs} data-press="${press?.look ?? ""}">${BRACKETS}` +
    `<span>${esc(word)}</span>${small ? `<small>${esc(small)}</small>` : ""}</div>`
  );
}

const gameButton = (view: View, t: Toggle) =>
  action(
    `data-item="${esc(t.id)}" data-pressable="${t.pressable}" aria-disabled="${!t.pressable}"`,
    t.button,
    t.label === t.button ? "" : t.label,
    pressLook(view.page, t.id),
  );

const buttons = (view: View, items: Toggle[]) => `<div class="mi-btns">${items.map((t) => gameButton(view, t)).join("")}</div>`;

/** How long the volatile cargo is on board, START or STOP TIMER, and JETTISON. */
function volatile(view: View, items: Toggle[]): string {
  const since = view.volatile;
  const running = since !== undefined;
  const look = pressLook(view.page, TIMER);
  const at = running ? new Date(since).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false }) : "";
  return (
    `<div class="mi-timer" data-running="${running}"><span class="k">CARRIED FOR</span>` +
    `<span class="v">${running ? ticking(since) : "0:00"}</span>${running ? `<span class="since">SINCE ${at}</span>` : ""}</div>` +
    `<div class="mi-btns">` +
    // Another device may have stopped it between the two taps.
    action(`data-local="timer" data-pressable="true"`, running ? "STOP TIMER" : "START TIMER", "", look?.look === "armed" && !running ? undefined : look) +
    `${items.map((t) => gameButton(view, t)).join("")}</div>`
  );
}

const ticking = (since: number) => `<span data-since="${since}">${clock(Date.now() - since)}</span>`;

/** One panel's content. */
function content(view: View, panel: Panel, segments: number): string {
  if (panel.kind === "readouts") return hold(view, panel.items, segments);
  if (panel.kind !== "toggles") return "";
  return panel.id === "volatile" ? volatile(view, panel.items) : buttons(view, panel.items);
}

/** A panel on a large device. */
export const miningPanel = (view: View, panel: Panel) => ftitle(panel.title) + content(view, panel, 50);

/** The same panels on a phone; the mining buttons stand on the page without a frame. */
export function miningBlocks(view: View): Block[] {
  return view.panels
    .filter((p) => p.id !== "summary")
    .map((p) => ({ id: p.id, html: ftitle(p.title) + content(view, p, 30), bare: p.id.startsWith("controls") }));
}

/** The running timer in the header, on every page but Mining, which shows it large. */
export const timerChip = (view: View) =>
  view.volatile === undefined || view.page === "mining" ? "" : `<span class="k">VOLATILE</span><span class="v">${ticking(view.volatile)}</span>`;
