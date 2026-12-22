// Motion: the page change, value easing and the ambient effects.
//
// Page change, 0.3 s: a thin line crosses the screen and leaves the new page behind it, while
// the old page stays in front of it, so the screen is never empty (style.css draws it).
// A page never changes under a finger: while the screen is touched, the switch waits.
// Reduce motion turns everything here off; the battery saver only stops the ambient part.

import type { View } from "./protocol";
import { prefs } from "./settings";

const TWEEN_MS = 100;
/** A value that jumps by more than this share is shown at once. */
const BIG_JUMP = 0.2;
const LOW_BATTERY = 0.2;
/** How far each background line shakes from its place, in CSS pixels. */
const SHAKE_PX = 0.25;
const SHAKE_FPS = 24;

const systemReduce = window.matchMedia("(prefers-reduced-motion: reduce)");

/** Reduce motion, from Settings or from the device itself. */
export const motionOff = () => prefs().reduceMotion || systemReduce.matches;

// ---- Page change ----

let draw: (view: View) => void = () => {};
let shown: string | undefined;
/** The newest view, while a page change is running or waiting for a finger to lift. */
let next: View | undefined;
let changing = false;
let touching = false;

/** Sets how a view is drawn, and starts watching touches and the battery. */
export function initMotion(drawView: (view: View) => void): void {
  draw = drawView;
  window.addEventListener("pointerdown", () => (touching = true), true);
  // Lifted, cancelled, or the page lost the touch. The short wait lets the tap finish first.
  const lifted = () => {
    touching = false;
    window.setTimeout(() => {
      if (next && !changing && !touching) showView(next);
    }, 30);
  };
  for (const event of ["pointerup", "pointercancel", "blur"]) window.addEventListener(event, lifted, true);
  systemReduce.addEventListener("change", applyAmbient);
  watchBattery();
  window.addEventListener("resize", sizeLines);
}

/** Draws a view, through the page change when it shows another page. */
export function showView(view: View): void {
  traveling = view.traveling === true;
  if (changing) {
    next = view;
    return;
  }
  if (shown === undefined || view.page === shown) {
    next = undefined;
    show(view);
    return;
  }
  if (touching) {
    next = view;
    return;
  }
  next = undefined;
  // Browsers without view transitions, and pages behind an open sheet, change at once.
  const covered = document.querySelector("#boot:not([hidden]), .overlay:not([hidden])");
  if (motionOff() || document.hidden || covered || !document.startViewTransition) {
    show(view);
    return;
  }
  changing = true;
  const top = document.querySelector(".strip")?.getBoundingClientRect().top ?? 0;
  const root = document.documentElement;
  root.style.setProperty("--wipe-top", `${top}px`);
  // The line's lengths are scaled with the page (main.ts fitScreen), so undo that for the far edge.
  root.style.setProperty("--wipe-right", `${window.innerWidth / (Number(root.style.zoom) || 1)}px`);
  const wipe = document.startViewTransition(() => {
    show(next ?? view);
    next = undefined;
  });
  wipe.ready.catch(() => {}); // skipped (the device was locked, say): the new page is drawn anyway
  wipe.finished.finally(() => {
    changing = false;
    if (next) showView(next);
  });
}

function show(view: View): void {
  shown = view.page;
  draw(view);
}

// ---- Values ----

const NUMBER = /^(\D*?)(\d[\d,]*)(\.\d+)?(\s*)$/;

function parse(text: string): { head: string; value: number; decimals: number; commas: boolean; tail: string } | undefined {
  const m = NUMBER.exec(text);
  if (!m) return undefined;
  return {
    head: m[1],
    value: Number(m[2].replace(/,/g, "") + (m[3] ?? "")),
    decimals: (m[3]?.length ?? 1) - 1,
    commas: m[2].includes(","),
    tail: m[4],
  };
}

const numbers = (el: HTMLElement) =>
  [...el.querySelectorAll<HTMLElement>(".v")].map((v) => (v.firstChild?.nodeType === Node.TEXT_NODE ? (v.firstChild as Text) : undefined));

/** Replaces what `el` shows; numbers that moved a little ease to their new value. */
export function swapHtml(el: HTMLElement, html: string): void {
  if (motionOff()) {
    el.innerHTML = html;
    return;
  }
  const before = numbers(el).map((t) => t?.data);
  el.innerHTML = html;
  const after = numbers(el);
  syncGlow(el);
  if (before.length !== after.length) return;
  after.forEach((node, i) => {
    const old = before[i];
    if (!node || old === undefined || old === node.data) return;
    const from = parse(old);
    const to = parse(node.data);
    if (!from || !to || from.head !== to.head) return;
    if (Math.abs(to.value - from.value) > Math.abs(from.value) * BIG_JUMP) return;
    ease(node, from.value, to);
  });
}

function ease(node: Text, from: number, to: NonNullable<ReturnType<typeof parse>>): void {
  const final = node.data;
  const start = performance.now();
  const format = (n: number) =>
    to.head + n.toLocaleString("en-US", { minimumFractionDigits: to.decimals, maximumFractionDigits: to.decimals, useGrouping: to.commas }) + to.tail;
  const step = (now: number) => {
    if (!node.isConnected) return;
    const t = Math.min(1, Math.max(0, (now - start) / TWEEN_MS));
    node.data = t < 1 ? format(from + (to.value - from) * t) : final;
    if (t < 1) requestAnimationFrame(step);
  };
  node.data = format(from);
  requestAnimationFrame(step);
}

/** Panels are redrawn often, which restarts their CSS animations. This puts the glow of every
 *  value back on one shared clock, so it keeps breathing instead of starting over. */
function syncGlow(el: HTMLElement): void {
  if (document.documentElement.dataset.ambient !== "on") return;
  for (const a of el.getAnimations({ subtree: true })) {
    if ((a as CSSAnimation).animationName === "dos-live") a.startTime = 0;
  }
}

// ---- Ambient: the background lines and the live glow ----

interface Battery extends EventTarget {
  level: number;
}
let battery: Battery | undefined;

/** Whether this browser tells the battery level (Chrome on Android does, over HTTPS). */
export const knowsBattery = () => "getBattery" in navigator;

async function watchBattery(): Promise<void> {
  if (knowsBattery()) {
    try {
      battery = await (navigator as unknown as { getBattery(): Promise<Battery> }).getBattery();
      battery.addEventListener("levelchange", applyAmbient);
    } catch {
      battery = undefined; // not allowed here: treat it as full
    }
  }
  applyAmbient();
}

/** Turns the ambient effects on or off; the CSS reads data-ambient and data-motion. */
export function applyAmbient(): void {
  const low = prefs().batterySaver && battery !== undefined && battery.level < LOW_BATTERY;
  const root = document.documentElement;
  root.dataset.motion = motionOff() ? "reduce" : "full";
  const ambient = !motionOff() && !low;
  root.dataset.ambient = ambient ? "on" : "off";
  if (ambient !== (lineTimer !== undefined)) runLines(ambient);
}

// The scanlines, each shaking around its own place at its own pace (4 to 9 times a second), so
// no line seems to travel. At rest the canvas is one pixel wide and stretched by the CSS, which
// keeps a frame down to a few hundred tiny rectangles.
//
// In a quantum jump the lines bend toward the middle of the screen, and
// a few brighter ones carry light slowly outward. They straighten again at drop-out.
const LINE_GAP = 3;
/** How far the lines bend: 0 is straight, 1 would pull every line onto the middle. */
const BEND = 0.25;
const BEND_MS = 5000;
const STRAIGHTEN_MS = 4000;
/** Pixels across while bent: the lines are nearly level, so the CSS can stretch them. */
const BENT_WIDTH = 640;
/** The brighter lines: their distance, and in how many groups their light moves. */
const STREAK_GAP = 22;
const STREAK_GROUPS = 5;
const lines: { pace: number; phase: number }[] = [];
let lineTimer: number | undefined;
let traveling = false;
const bend = { now: 0, from: 0, to: 0, since: 0 };

/** Moves the bend one frame on, and returns it. */
function nextBend(now: number): number {
  const to = traveling && document.body.dataset.link === "live" ? BEND : 0;
  if (to !== bend.to) Object.assign(bend, { from: bend.now, to, since: now });
  const t = Math.min(1, (now - bend.since) / (to ? BEND_MS : STRAIGHTEN_MS));
  bend.now = bend.from + (to - bend.from) * t * t * (3 - 2 * t);
  return bend.now;
}

function sizeLines(): void {
  // Lines from beyond the top and bottom move in during a jump, so the middle never runs empty.
  const count = Math.ceil(window.innerHeight / (1 - BEND) / LINE_GAP) + 2;
  while (lines.length < count) lines.push({ pace: 4 + Math.random() * 5, phase: Math.random() });
  lines.length = count;
  drawLines();
}

function drawLines(): void {
  const canvas = document.querySelector<HTMLCanvasElement>("#lines")!;
  const pen = canvas.getContext("2d")!;
  const now = performance.now();
  const bent = nextBend(now);
  const width = bent ? BENT_WIDTH : 1;
  const height = window.innerHeight;
  const pixels = Math.round(height * devicePixelRatio);
  if (canvas.width !== width || canvas.height !== pixels) {
    canvas.width = width;
    canvas.height = pixels;
  }
  pen.setTransform(1, 0, 0, devicePixelRatio, 0, 0);
  pen.clearRect(0, 0, width, height);
  const color = getComputedStyle(canvas).color;
  const shake = ({ pace, phase }: { pace: number; phase: number }) => SHAKE_PX * Math.sin(((now / 1000) * pace + phase) * 2 * Math.PI);
  if (bent) {
    drawJump(pen, height, bent, now / 1000, color, shake);
    return;
  }
  pen.fillStyle = color;
  for (let i = 0; i * LINE_GAP < height; i++) pen.fillRect(0, i * LINE_GAP + shake(lines[i]), 1, 1);
}

/** Draws the left half and mirrors it, which halves the work. */
function drawJump(
  pen: CanvasRenderingContext2D, height: number, bent: number, seconds: number, color: string,
  shake: (line: { pace: number; phase: number }) => number,
): void {
  const middle = height / 2;
  const cx = BENT_WIDTH / 2;
  /** One line, from the left edge to the middle; `tight` shapes its curve. */
  const curve = (edge: number, center: number, tight: number) => {
    pen.moveTo(0, edge);
    pen.bezierCurveTo(cx * 0.5, edge, cx * tight, center, cx, center);
  };
  const holo = (alpha: number) => `rgba(221, 230, 240, ${alpha.toFixed(3)})`;
  pen.save();
  pen.beginPath();
  pen.rect(0, 0, cx, height);
  pen.clip();

  // The scanlines, a little brighter toward the middle: drawn in one color, then tinted, because
  // stroking hundreds of lines with a gradient is slow.
  pen.strokeStyle = "#fff";
  pen.lineWidth = 1;
  pen.beginPath();
  const spare = Math.floor((lines.length - Math.ceil(height / LINE_GAP)) / 2);
  lines.forEach((line, i) => {
    const edge = (i - spare) * LINE_GAP + shake(line) + 0.5;
    curve(edge, middle + (edge - middle) * (1 - bent), 0.5);
  });
  pen.stroke();
  const base = pen.createLinearGradient(0, 0, cx, 0);
  base.addColorStop(0, color);
  base.addColorStop(1, holo(0.07 + 0.08 * bent));
  pen.globalCompositeOperation = "source-in";
  pen.fillStyle = base;
  pen.fillRect(0, 0, cx, height);
  pen.globalCompositeOperation = "source-over";

  const strength = bent / BEND;
  const pull = 1 - 0.78 * strength;
  const reach = Math.ceil(middle / pull / STREAK_GAP);
  pen.lineWidth = 1.5;
  for (let group = 0; group < STREAK_GROUPS; group++) {
    const light = pen.createLinearGradient(0, 0, cx, 0);
    for (let n = 0; n <= 20; n++) {
      const wave = Math.max(0, Math.sin(((1 - n / 20) * 1.6 - seconds * 0.16 + group * 0.37) * 2 * Math.PI)) ** 2;
      light.addColorStop(n / 20, holo(strength * (0.07 + 0.2 * wave)));
    }
    pen.strokeStyle = light;
    pen.beginPath();
    for (let i = -reach; i <= reach; i++) {
      if ((((i * 7) % STREAK_GROUPS) + STREAK_GROUPS) % STREAK_GROUPS !== group) continue;
      const edge = middle + (i + 0.5) * STREAK_GAP;
      curve(edge, middle + (edge - middle) * pull, 0.6);
    }
    pen.stroke();
  }
  pen.restore();

  const canvas = pen.canvas;
  pen.setTransform(-1, 0, 0, 1, canvas.width, 0);
  pen.drawImage(canvas, 0, 0, cx, canvas.height, 0, 0, cx, canvas.height);
}

function runLines(on: boolean): void {
  window.clearInterval(lineTimer);
  lineTimer = undefined;
  if (!on) return;
  sizeLines();
  lineTimer = window.setInterval(() => {
    if (!document.hidden) drawLines();
  }, 1000 / SHAKE_FPS);
}
