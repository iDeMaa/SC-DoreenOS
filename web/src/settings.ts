// Settings (Figma 1:128 Connection, 63:4186 Display). Pages, Procedures and Data follow the same
// row style. Connection, the safe-return point and the session log live on the PC (asked over
// the link); Display and Pages are this device's own choices, kept in localStorage.
// Left out (by design): Retry while waiting, Connect on launch, Screen layout, Monitor and the
// link's Hz, which DoreenOS can't support.

import community from "./made-by-the-community.png";
import { canVibrate } from "./haptics";
import { applyAmbient, knowsBattery } from "./motion";
import type { ClientMessage, PcSettings, SettingsAsk, SettingsReply, View } from "./protocol";

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const esc = (v: string) => v.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
const hhmm = (t: number) => new Date(t).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false });

// ---- This device's own choices ----

export interface Prefs {
  /** STEEL, MAKER AUTO (maker colours follow your ship) or HIGH CONTRAST. */
  theme: "steel" | "maker" | "contrast";
  /** 30–100 %. */
  brightness: number;
  reduceMotion: boolean;
  /** No background motion under 20 % battery. */
  batterySaver: boolean;
  /** Short vibration on button presses. */
  vibrate: boolean;
  /** The glyph line under the boot wordmark. */
  glyphs: boolean;
  /** "AUTO WOULD SHOW" while a page is pinned. */
  toast: boolean;
  /** Swipe sideways for the next or previous page. */
  swipe: boolean;
  /** The red missile frame, and the full screen for low oxygen and fuel. */
  takeover: boolean;
}

const PREFS = "dos-prefs";
const DEFAULTS: Prefs = { theme: "maker", brightness: 100, reduceMotion: false, batterySaver: true, vibrate: true, glyphs: true, toast: true, swipe: true, takeover: true };

export function prefs(): Prefs {
  try {
    return { ...DEFAULTS, ...(JSON.parse(localStorage.getItem(PREFS) ?? "{}") as Partial<Prefs>) };
  } catch {
    return { ...DEFAULTS };
  }
}

function setPref<K extends keyof Prefs>(key: K, value: Prefs[K]): void {
  localStorage.setItem(PREFS, JSON.stringify({ ...prefs(), [key]: value }));
  applyPrefs();
  noteSaved();
}

/** Puts the choices on the page: attributes the CSS reads. */
export function applyPrefs(): void {
  const p = prefs();
  const root = document.documentElement;
  root.dataset.contrast = String(p.theme === "contrast");
  if (p.theme !== "maker") delete root.dataset.skin;
  applyAmbient();
  root.dataset.glyphs = String(p.glyphs);
  root.style.setProperty("--dos-dim", String((100 - p.brightness) / 100));
}

// ---- The page ----

type Send = (msg: ClientMessage) => boolean;
let send: Send = () => false;
let seq = 0;
const waiting = new Map<number, string>();
let pc: PcSettings | undefined;
let section = "connection";
let view: View | undefined;
/** The last answer to show, per row, until it times out. */
const notes = new Map<string, { ok: boolean; text: string; until: number }>();
let savedAt: number | undefined;
let armed: string | undefined;
let armTimer: number | undefined;

const SECTIONS: [string, string][] = [
  ["connection", "CONNECTION"],
  ["display", "DISPLAY"],
  ["pages", "PAGES"],
  ["procedures", "PROCEDURES"],
  ["data", "DATA"],
  ["about", "ABOUT"],
];

/** Asks the PC; `row` says where its answer shows. */
function ask(a: SettingsAsk, row: string): void {
  seq += 1;
  if (!send({ type: "settings", seq, ask: a })) {
    notes.set(row, { ok: false, text: "PC NOT ANSWERING", until: Date.now() + 4000 });
    drawSettings();
    return;
  }
  waiting.set(seq, row);
  if (a.do !== "read") notes.set(row, { ok: true, text: "…", until: Date.now() + 15_000 });
  drawSettings();
}

export function onSettingsReply(n: number, reply: SettingsReply): void {
  const row = waiting.get(n);
  waiting.delete(n);
  if (reply.state) pc = reply.state;
  if (row && row !== "read") {
    if (reply.text) notes.set(row, { ok: reply.ok, text: reply.text, until: Date.now() + 5000 });
    else notes.delete(row);
    if (reply.ok && ["safe", "days", "log"].includes(row)) noteSaved();
  }
  if (!$("settings").hidden) drawSettings();
}

function noteSaved(): void {
  savedAt = Date.now();
}

export function initSettings(sender: Send): void {
  send = sender;
  $("set-secs").addEventListener("click", (e) => {
    const b = (e.target as HTMLElement).closest<HTMLElement>("[data-sec]");
    if (!b) return;
    section = b.dataset.sec!;
    drawSettings();
  });
  const body = $("set-body");
  body.addEventListener("click", (e) => void act(e.target as HTMLElement));
  body.addEventListener("input", (e) => {
    const input = e.target as HTMLInputElement;
    if (input.id === "set-bright") {
      setPref("brightness", Number(input.value));
      const out = body.querySelector("#set-bright-v");
      if (out) out.textContent = `${input.value} %`;
    }
  });
  // Countdowns and answers that time out.
  window.setInterval(() => {
    if (!$("settings").hidden && notes.size) drawSettings();
  }, 1000);
}

/** Called when Settings opens and with each view. */
export function openSettings(next?: View): void {
  if (next) view = next;
  // On each opening too: a newer version may be out since the last one.
  if (next || !pc) ask({ do: "read" }, "read");
  drawSettings();
}

export function settingsView(next: View): void {
  view = next;
}

/** Two taps for anything that can't be undone: the first arms the button for 3 s. */
function confirmTap(id: string): boolean {
  if (armed === id) {
    armed = undefined;
    window.clearTimeout(armTimer);
    return true;
  }
  armed = id;
  window.clearTimeout(armTimer);
  armTimer = window.setTimeout(() => {
    armed = undefined;
    drawSettings();
  }, 3000);
  drawSettings();
  return false;
}

async function act(el: HTMLElement): Promise<void> {
  const b = el.closest<HTMLElement>("[data-act]");
  if (!b) return;
  const a = b.dataset.act!;
  const arg = b.dataset.arg ?? "";
  switch (a) {
    case "theme":
      setPref("theme", arg as Prefs["theme"]);
      drawSettings();
      break;
    case "takeover":
      setPref("takeover", !prefs().takeover);
      drawSettings();
      break;
    case "motion":
      setPref("reduceMotion", !prefs().reduceMotion);
      drawSettings();
      break;
    case "battery":
      setPref("batterySaver", !prefs().batterySaver);
      drawSettings();
      break;
    case "vibrate":
      setPref("vibrate", !prefs().vibrate);
      drawSettings();
      break;
    case "glyphs":
      setPref("glyphs", !prefs().glyphs);
      drawSettings();
      break;
    case "toast":
      setPref("toast", !prefs().toast);
      drawSettings();
      break;
    case "swipe":
      setPref("swipe", !prefs().swipe);
      drawSettings();
      break;
    case "follow":
      send({ type: "follow_auto" });
      notes.set("follow", { ok: true, text: "FOLLOWING AUTO", until: Date.now() + 3000 });
      drawSettings();
      break;
    case "safe":
      ask({ do: "set_safe_return", percent: Number(arg) }, "safe");
      break;
    case "ticks":
      if (confirmTap("ticks")) {
        clearKeys((k) => k.startsWith("dos-checks:"));
        notes.set("ticks", { ok: true, text: "CLEARED", until: Date.now() + 3000 });
        noteSaved();
        drawSettings();
      }
      break;
    case "days":
      // Entries that a shorter time drops can't come back, so it asks twice. 0 is forever.
      if (keeps(Number(arg)) >= keeps(pc?.log_days ?? 0) || confirmTap(`days-${arg}`)) {
        ask({ do: "set_log_days", days: Number(arg) }, "days");
      }
      break;
    case "clear-log":
      if (confirmTap("clear-log")) ask({ do: "clear_log" }, "log");
      break;
    case "device-data":
      if (confirmTap("device-data")) {
        clearKeys((k) => k.startsWith("dos-") && k !== PREFS);
        notes.set("device", { ok: true, text: "CLEARED", until: Date.now() + 3000 });
        noteSaved();
        drawSettings();
      }
      break;
  }
}

const keeps = (days: number) => days || Infinity;

function clearKeys(keep: (k: string) => boolean): void {
  const keys: string[] = [];
  for (let i = 0; i < localStorage.length; i++) {
    const k = localStorage.key(i);
    if (k && keep(k)) keys.push(k);
  }
  for (const k of keys) localStorage.removeItem(k);
}

// ---- Drawing ----

function row(name: string, help: string, control: string, id = "", kind = ""): string {
  const n = id ? notes.get(id) : undefined;
  const note =
    n && n.until > Date.now() ? `<span class="set-note" data-l="${n.ok ? "good" : "danger"}">${esc(n.text)}</span>` : "";
  return (
    `<div class="set-row${kind ? ` ${kind}` : ""}"><div class="set-k"><span class="n">${name}</span><span class="h">${help}</span></div>` +
    `<div class="set-v">${note}${control}</div></div>`
  );
}

const btn = (act: string, label: string, arg = "") =>
  `<div class="tbtn fbtn set-btn" data-act="${act}"${arg ? ` data-arg="${arg}"` : ""} data-on="false" data-pressable="true"` +
  `${armed === (arg ? `${act}-${arg}` : act) ? ' data-press="armed"' : ""} role="button">` +
  `${armed === (arg ? `${act}-${arg}` : act) ? "TAP AGAIN" : label}</div>`;

const seg = (act: string, options: [string, string][], on: string) =>
  `<div class="set-segs">${options
    .map(([arg, label]) => {
      const asks = armed === `${act}-${arg}`;
      return `<button type="button" class="set-seg" data-act="${act}" data-arg="${arg}" data-on="${arg === on}"${asks ? ' data-press="armed"' : ""}>${asks ? "TAP AGAIN" : label}</button>`;
    })
    .join("")}</div>`;

const toggle = (act: string, on: boolean) =>
  `<button type="button" class="set-toggle" data-act="${act}" data-on="${on}"><i></i><span>${on ? "ON" : "OFF"}</span></button>`;

function connection(): string {
  const link = document.body.dataset.link ?? "connecting";
  const game = view?.game === "connected";
  const actions =
    view?.panels.reduce((n, p) => n + (p.kind === "toggles" ? p.items.filter((t) => t.pressable).length : 0), 0) ?? 0;
  const status =
    link !== "live"
      ? `<span class="set-status" data-l="danger"><i class="sev" data-l="danger"></i>PC NOT ANSWERING</span>`
      : game
        ? `<span class="set-status" data-l="good"><i class="sev" data-l="good"></i>LINKED · ${actions} buttons ready</span>`
        : `<span class="set-status" data-l="warning"><i class="sev" data-l="warning"></i>GAME NOT LINKED</span>`;
  return (
    `<h2 class="set-title" id="set-title"><b>//</b> CONNECTION</h2>` +
    `<p class="set-text">How DoreenOS talks to the game. Set on the PC.</p>` +
    row("LINK STATUS", "Live state of the telemetry link.", status)
  );
}

function display(): string {
  const p = prefs();
  return (
    `<h2 class="set-title" id="set-title"><b>//</b> DISPLAY</h2>` +
    `<p class="set-text">How DoreenOS looks on this device.</p>` +
    row(
      "THEME",
      "Maker colours follow the ship you sit in.",
      seg("theme", [["steel", "STEEL"], ["maker", "MAKER AUTO"], ["contrast", "HIGH CONTRAST"]], p.theme),
    ) +
    row(
      "BRIGHTNESS",
      "",
      `<input class="set-range" id="set-bright" type="range" min="30" max="100" step="5" value="${p.brightness}"/><span class="set-range-v" id="set-bright-v">${p.brightness} %</span>`,
    ) +
    row("ALERT TAKEOVER", "A red frame for missiles, a full screen for low oxygen and fuel.", toggle("takeover", p.takeover)) +
    row("REDUCE MOTION", "No fades, tweens or boot animation.", toggle("motion", p.reduceMotion)) +
    row(
      "BATTERY SAVER",
      knowsBattery() ? "Stops background motion under 20 % battery." : "This browser doesn't tell the battery level.",
      toggle("battery", p.batterySaver),
    ) +
    row(
      "VIBRATION",
      canVibrate() ? "A short tick on every button press." : "This device or browser can't vibrate.",
      toggle("vibrate", p.vibrate),
    ) +
    row("BOOT GLYPH LINE", "Decorative glyphs under the wordmark.", toggle("glyphs", p.glyphs))
  );
}

function pages(): string {
  const p = prefs();
  const pinned = !!view?.pinned;
  return (
    `<h2 class="set-title" id="set-title"><b>//</b> PAGES</h2>` +
    `<p class="set-text">DoreenOS picks the page from what you do in game. Pick one by hand from the page name.</p>` +
    row("AUTO WOULD SHOW", "A note while a pinned page hides the one auto would pick.", toggle("toast", p.toast)) +
    row("SWIPE BETWEEN PAGES", "Left for the next page, right for the previous one.", toggle("swipe", p.swipe)) +
    row(
      "PINNED PAGE",
      pinned ? `${(view?.page ?? "").replace(/_/g, " ").toUpperCase()} is pinned until you leave the seat.` : "Nothing pinned: auto is in charge.",
      pinned ? btn("follow", "FOLLOW AUTO") : `<span class="set-field dim">AUTO</span>`,
      "follow",
    )
  );
}

function procedures(): string {
  const safe = String(pc?.safe_return ?? 40);
  const lists = pc?.checklists;
  return (
    `<h2 class="set-title" id="set-title"><b>//</b> PROCEDURES</h2>` +
    `<p class="set-text">Checklists on Landed, EVA, Downed and the other pages.</p>` +
    row(
      "YOUR CHECKLISTS",
      "Write, move and hide steps in DoreenOS on your PC, under Checklists.",
      !lists
        ? ""
        : lists.edited
          ? `<span class="set-status count" data-l="good"><i class="sev" data-l="good"></i>${lists.edited} OF ${lists.total} EDITED</span>`
          : `<span class="set-status count">NONE EDITED</span>`,
    ) +
    row(
      "SAFE RETURN",
      "EVA oxygen to turn back at. The EVA page, its checklist and the oxygen warning follow it.",
      seg("safe", [["30", "30 %"], ["40", "40 %"], ["50", "50 %"], ["60", "60 %"]], safe),
      "safe",
    ) +
    row("CHECK TICKS", "Rows you ticked by hand on this device (asks twice).", btn("ticks", "CLEAR TICKS"), "ticks")
  );
}

function data(): string {
  const days = String(pc?.log_days ?? 0);
  return (
    `<h2 class="set-title" id="set-title"><b>//</b> DATA</h2>` +
    `<p class="set-text">The logbook is kept on the PC, in the DoreenOS settings folder.</p>` +
    row(
      "KEEP TRAVEL LOG",
      "Older entries are removed at start and can't come back; landings and totals stay (a shorter time asks twice).",
      seg("days", [["1", "1 DAY"], ["7", "7 DAYS"], ["30", "30 DAYS"], ["0", "FOREVER"]], days),
      "days",
    ) +
    row("LOGBOOK", "Erase the whole logbook on the PC: every session, landing and total, and your last ship (asks twice).", btn("clear-log", "CLEAR LOG"), "log") +
    row(
      "THIS DEVICE",
      "Forget what this device keeps: last known values, ticks, marks, session copies (asks twice).",
      btn("device-data", "CLEAR"),
      "device",
    )
  );
}

/** The notice the Star Citizen Fankit Agreement asks for, word for word. */
const FANKIT_NOTICE =
  "This site is not endorsed by or affiliated with the Cloud Imperium or Roberts Space Industries group of companies. " +
  "All game content and materials are copyright Cloud Imperium Rights LLC and Cloud Imperium Rights Ltd.. " +
  "Star Citizen®, Squadron 42®, Roberts Space Industries®, and Cloud Imperium® are registered trademarks of Cloud Imperium Rights LLC. All rights reserved.";

function about(): string {
  const update = pc?.update;
  // Drawn only when there is one (Figma 198:21187).
  const line =
    update?.state === "available"
      ? row("UPDATE", "Install it from the DoreenOS window on your PC.", `<span class="set-new">${esc(update.version)} AVAILABLE</span>`, "", "update")
      : "";
  const internet = !update
    ? ""
    : update.state === "off"
      ? "DoreenOS isn't looking for updates, so it sends nothing to the internet."
      : "Once a day, the PC asks GitHub for the newest version. That request holds no telemetry, player name or device name. " +
        "GitHub sees your internet address, as with any website. Turn it off with Check for updates in the DoreenOS window on your PC, under Settings.";
  return (
    `<h2 class="set-title" id="set-title"><b>//</b> ABOUT</h2>` +
    `<p class="set-text">DoreenOS 0.4.0 by DeMaa.</p>` +
    `<p class="set-text">This project is unofficial and independent. It is neither endorsed nor supported by Roberts Space Industries or Cloud Imperium Games. ` +
    `It reads the game's local telemetry and sends actions only when you tap a button.</p>` +
    line +
    `<h3 class="set-sub">PRIVACY</h3>` +
    `<p class="set-text">Your game data stays on your local network. DoreenOS has no account, no server, no ads and no usage tracking.</p>` +
    (internet ? `<p class="set-text">${internet}</p>` : "") +
    `<p class="set-text">Questions? Open an issue at github.com/iDeMaa/SC-DoreenOS.</p>` +
    `<h3 class="set-sub">LEGAL</h3>` +
    `<div class="set-legal"><img src="${community}" alt="Star Citizen: Made by the Community"><p class="set-text">${FANKIT_NOTICE}</p></div>` +
    `<p class="set-text">DoreenOS's own code is under the MIT licence. The Star Citizen SDK, the libraries and the fonts have their own licences. ` +
    `They are all in the DoreenOS program folder on your PC.</p>`
  );
}

export function drawSettings(): void {
  $("set-secs").innerHTML = SECTIONS.map(
    ([id, label]) => `<button class="set-sec" type="button" data-sec="${id}" data-on="${id === section}">${label}</button>`,
  ).join("");
  const saved = $("set-saved-t");
  if (saved) saved.textContent = savedAt ? `SAVED · ${hhmm(savedAt)}` : "CHANGES SAVE ON THEIR OWN";
  const body =
    section === "connection"
      ? connection()
      : section === "display"
        ? display()
        : section === "pages"
          ? pages()
          : section === "procedures"
            ? procedures()
            : section === "data"
              ? data()
              : about();
  const host = $("set-body");
  if (host.dataset.html === body) return;
  // Keep focus and caret in a field being typed in.
  const focused = document.activeElement as HTMLInputElement | null;
  const focusId = focused && host.contains(focused) ? focused.id : "";
  const caret = focusId && focused?.type !== "number" ? focused?.selectionStart : null;
  host.innerHTML = body;
  host.dataset.html = body;
  if (focusId) {
    const again = document.getElementById(focusId) as HTMLInputElement | null;
    again?.focus();
    if (again && caret != null) again.setSelectionRange(caret, caret);
  }
}
