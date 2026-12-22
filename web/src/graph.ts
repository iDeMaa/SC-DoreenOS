/** A value over time: grid lines with their values, the trace with a soft fill, a dot at the newest value.
 *  Used by the altitude graph on Approach and the heart rate on On foot. */

export type Point = { t: number; v: number };

export interface Graph {
  points: Point[];
  /** Values of the level lines, lowest first; the first and last are the graph's edges. */
  levels: number[];
  /** Time lines in seconds before now, oldest first; the first is the graph's left edge. */
  times: number[];
  now: number;
  /** Written after the top value, such as " m". */
  unit?: string;
  /** Labelled points on the trace. */
  marks?: { p: Point; label: string }[];
}

/** The SVG stretches with the panel, so everything that must keep its shape (dots, values, labels)
 *  is HTML placed in percent on top of it. */
export function graphHtml({ points, levels, times, now, unit = "", marks = [] }: Graph): string {
  const low = levels[0];
  const top = levels[levels.length - 1];
  const span = times[0] * 1000;
  const x = (t: number) => Math.max(0, 100 - ((now - t) / span) * 100);
  const y = (v: number) => 100 - ((Math.max(low, v) - low) / (top - low)) * 100;
  const at = (p: Point) => `left:${x(p.t).toFixed(1)}%;top:${y(p.v).toFixed(1)}%`;
  const column = (s: number) => 100 - (s / times[0]) * 100;

  const rows = levels.map((v) => `<line x1="0" x2="100" y1="${y(v)}" y2="${y(v)}" class="${v === low ? "gx ground" : "gx"}"/>`).join("");
  const cols = times.map((s) => `<line x1="${column(s)}" x2="${column(s)}" y1="0" y2="100" class="gx"/>`).join("");

  const last = points[points.length - 1];
  const line = points.map((p) => `${x(p.t).toFixed(2)},${y(p.v).toFixed(2)}`).join(" ");
  const drawn = last
    ? `<polygon points="${x(points[0].t).toFixed(2)},100 ${line} ${x(last.t).toFixed(2)},100" class="ga"/><polyline points="${line}" class="gp"/>`
    : "";
  const labelled = marks.map(({ p, label }, i) => {
    // A label with no room before the next mark is left out; near NOW it ends at the graph's edge.
    const next = marks[i + 1]?.p;
    const crowded = next && x(next.t) - x(p.t) < 20 && y(next.v) - y(p.v) < 16;
    const place = x(p.t) > 80 ? `right:0;top:${y(p.v).toFixed(1)}%` : at(p);
    return `<i class="gm" style="${at(p)}"></i>` + (crowded ? "" : `<span class="gl" style="${place}">${label}</span>`);
  }).join("");
  return (
    `<div class="pgraph"><div class="ya">${levels.map((v) => `<span style="top:${y(v)}%">${v}${v === top ? unit : ""}</span>`).join("")}</div>` +
    `<div class="plot"><svg viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">${cols}${rows}${drawn}</svg>` +
    `${labelled}${last ? `<i class="gd" style="${at(last)}"></i>` : ""}</div>` +
    `<div class="xa">${times.map((s) => `<span style="left:${column(s)}%">${s ? `-${s} s` : "NOW"}</span>`).join("")}</div></div>`
  );
}
