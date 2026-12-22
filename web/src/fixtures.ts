// Dev-only preview: /?fixture=<name> draws a page from src/fixtures/pages.json without a PC.
// main.ts imports this file only when import.meta.env.DEV, so it isn't in the built app.

import type { View } from "./protocol";

/** The fixture view called `name`, or undefined. Lists the names in the console if unknown. */
export async function loadFixture(name: string): Promise<View | undefined> {
  const pages = (await import("./fixtures/pages.json")).default as unknown as Record<string, View>;
  if (!(name in pages)) {
    console.warn(`DoreenOS: no fixture "${name}". Try: ${Object.keys(pages).join(", ")}`);
  }
  const view = pages[name];
  // The saved pages come from the builder, which leaves every button unpressable (only the
  // live session knows the game's allowlist). Light them up so the preview looks live.
  for (const panel of view?.panels ?? []) {
    if (panel.kind === "toggles") for (const t of panel.items) t.pressable = true;
  }
  for (const t of view?.header ?? []) t.pressable = true;
  return view;
}
