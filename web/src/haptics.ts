// Vibration on press (Figma Spec/press feedback 91:1562): a tick when the finger lands, then a
// different pattern for armed, blocked and refused. Phones and Android devices only.

import type { PressOutcome } from "./protocol";
import { prefs } from "./settings";

export const canVibrate = () => "vibrate" in navigator;

const PATTERNS = {
  touch: 10,
  armed: 20,
  refused: 40,
  blocked: [40, 60, 40],
  missile: [200, 100, 200, 100, 200],
};

export function buzz(kind: keyof typeof PATTERNS): void {
  if (canVibrate() && prefs().vibrate) navigator.vibrate(PATTERNS[kind]);
}

/** A tick on touch-down, on everything that takes a tap. */
export function initHaptics(): void {
  window.addEventListener("pointerdown", (event) => {
    const el = (event.target as Element).closest('button, [data-pressable], [data-check], [data-act], [role="button"]');
    if (el && el.getAttribute("data-pressable") !== "false") buzz("touch");
  });
}

/** The PC's or the game's answer; a press that worked stays silent. */
export function buzzOutcome(outcome: PressOutcome): void {
  if (outcome !== "sent") buzz(outcome === "blocked" ? "blocked" : "refused");
}
