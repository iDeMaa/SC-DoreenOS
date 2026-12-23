// The pages you can pick, in one fixed order: the picker's tiles and the swipe both use it.
// Alphabetical (by design). Downed is never picked by hand, Missiles shows the Combat page, and
// Salvage and Refuel are off for now.

import type { Page } from "./protocol";

export const PAGE_ORDER: [Page, string][] = [
  ["approach", "APPROACH"],
  ["combat", "COMBAT"],
  ["crew", "CREW"],
  ["eva", "EVA"],
  ["flight", "FLIGHT"],
  ["landed", "LANDED"],
  ["mining", "MINING"],
  ["on_foot", "ON FOOT"],
  ["quantum", "QUANTUM"],
  ["scanning", "SCANNING"],
  ["turret", "TURRET"],
];

/** The tile a page belongs to: Missiles is drawn on the Combat page. */
export const tileOf = (page: Page): Page => (page === "missiles" ? "combat" : page);
