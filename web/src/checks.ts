// Roleplay ticks on procedure CHECK rows. They live on this device only and never reach the
// game. A procedure's ticks are cleared when it leaves the screen, so each approach starts fresh.
// Ticks go by the step's permanent id, so a step moved on the PC keeps its tick.
// Each tick keeps the time it was made (Refuel shows it).

const key = (page: string, panel: string) => `dos-checks:${page}:${panel}`;

function read(page: string, panel: string): Map<string, number> {
  try {
    const raw = JSON.parse(localStorage.getItem(key(page, panel)) ?? "{}") as unknown;
    // Older versions kept a plain list of rows.
    if (Array.isArray(raw)) return new Map(raw.map((row) => [String(row), 0]));
    return new Map(Object.entries(raw as Record<string, number>));
  } catch {
    return new Map();
  }
}

export function isTicked(page: string, panel: string, row: string): boolean {
  return read(page, panel).has(row);
}

/** When the row was ticked, as HH:MM, or "" when it is not (or the time is unknown). */
export function tickTime(page: string, panel: string, row: string): string {
  const t = read(page, panel).get(row);
  return t ? new Date(t).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false }) : "";
}

export function toggleTick(page: string, panel: string, row: string): void {
  const ticks = read(page, panel);
  if (!ticks.delete(row)) ticks.set(row, Date.now());
  localStorage.setItem(key(page, panel), JSON.stringify(Object.fromEntries(ticks)));
}

export function clearChecks(page: string, panel: string): void {
  localStorage.removeItem(key(page, panel));
}
