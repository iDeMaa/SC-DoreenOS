// Theme switch. The CSS does the work; this only sets the attribute it reads.
// Nothing calls it yet: it is here so a future theme picker has one place to go.
// Maker skins are separate: see makers.ts.

/** Base colour sets defined in style.css. Add a name here when you add a theme block there. */
export type Theme = "steel";

/** Switches every base colour at once. */
export function setTheme(theme: Theme): void {
  document.documentElement.dataset.theme = theme;
}
