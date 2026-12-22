// Dev-only logbook for /?fixture=...: the Figma frames' own sessions, or a long generated one.

import type { LogbookAsk, LogbookLanding, LogbookReply, LogEntry, SessionHead, TrendPoint } from "../protocol";

interface DemoSession extends SessionHead {
  log: LogEntry[];
  landings: LogbookLanding[];
}

/** Times are local and count back from today, so the newest day reads TODAY. */
function at(daysAgo: number, time: string): number {
  const [h, m] = time.split(":").map(Number);
  const d = new Date();
  return new Date(d.getFullYear(), d.getMonth(), d.getDate() - daysAgo, h, m).getTime();
}

function grade(vsi: number): string {
  return Math.abs(vsi) < 4 ? "SMOOTH" : Math.abs(vsi) < 8 ? "ROUGH" : "HARD";
}

/** start, end, days ago, minutes played, flights, jumps, Gm, aUEC, then "time|kind|title|detail". */
type Row = [string, string, number, number, number, number, number, number, string[], number[]?];
const FIGMA: Row[] = [
  ["20:05", "21:47", 0, 102, 1, 1, 32, 18_400, [
    "21:02|departed|Departed Area18|ArcCorp",
    "20:52|landed|Landed Area18|SMOOTH · -2.2 m/s · 1.1 G",
    "20:44|jump|Quantum jump|CRU-L1 → ARC-L1 · 31.8 Gm · 3:12 · QT -11 %",
    "20:12|departed|Departed Seraphim Station|Crusader",
    "20:05|boarded|Boarded Cutlass Black|Seraphim Station",
  ]],
  ["21:10", "23:48", 1, 158, 2, 1, 22, 42_150, [
    "23:47|left_ship|Left Cutlass Black|Everus Harbor",
    "23:41|landed|Landed Everus Harbor|ROUGH · -5.6 m/s · 1.8 G",
    "23:18|jump|Quantum jump|CRU-L1 → HUR-L2 · 22.4 Gm · 2:31 · QT -9 %",
    "22:58|revived|Revived|Daymar",
    "22:50|downed|Incapacitated|Daymar",
    "22:31|landed|Landed Shubin SAL-5|SMOOTH · -1.4 m/s · 1.0 G",
    "21:16|contract|Contract accepted|Rescue at Shubin SAL-5 · 2 objectives",
  ]],
  ["14:02", "15:20", 1, 78, 2, 1, 28, -3200, [
    "15:18|landed|Landed Seraphim Station|SMOOTH · -0.9 m/s · 1.0 G",
    "14:29|landed|Landed Area18|SMOOTH · -3.9 m/s · 1.2 G",
  ]],
  ["19:30", "22:05", 2, 155, 4, 3, 92, 96_000, ["22:01|landed|Landed Area18|SMOOTH · -3.0 m/s · 1.1 G"]],
  // Past midnight.
  ["20:15", "00:40", 4, 205, 5, 2, 70, 61_300, [
    "+00:31|landed|Landed Port Tressler|ROUGH · -4.2 m/s · 1.4 G",
    "+00:02|departed|Departed Lorville|Hurston",
    "23:40|landed|Landed Lorville|ROUGH · -4.9 m/s · 1.5 G",
  ]],
  ["18:00", "20:24", 9, 144, 3, 2, 64, 38_000, ["20:20|landed|Landed Area18|SMOOTH · -3.9 m/s · 1.2 G"]],
  ["20:00", "21:36", 11, 96, 2, 1, 31, 12_000, ["21:30|landed|Landed Area18|ROUGH · -5.5 m/s"]],
  ["19:00", "22:00", 13, 180, 4, 3, 86, 55_000, ["21:50|landed|Landed GrimHEX|ROUGH · -4.6 m/s · 1.4 G"]],
  ["19:00", "19:48", 14, 48, 1, 0, 12, -8000, ["19:40|landed|Landed Area18|ROUGH · -6.8 m/s · 1.9 G"]],
  ["19:00", "21:06", 16, 126, 3, 1, 40, 24_000, ["21:00|landed|Landed New Babbage|ROUGH · -5.1 m/s · 1.6 G"]],
];

function figma(): DemoSession[] {
  return FIGMA.map(([from, to, ago, min, flights, jumps, gm, uec, rows], i) => {
    const time = (t: string) => (t.startsWith("+") ? at(ago - 1, t.slice(1)) : at(ago, t));
    const log = rows.map((r): LogEntry => {
      const [t, kind, title, detail] = r.split("|");
      return { at: time(t), kind: kind as LogEntry["kind"], title, detail };
    });
    return {
      started: at(ago, from), ended: to < from ? at(ago - 1, to) : at(ago, to), live: i === 0,
      play_s: min * 60, flights, jumps, distance_m: gm * 1e9, uec, log, landings: landingsOf(log, i === 2 ? "Avenger Titan" : "Cutlass Black"),
    };
  });
}

const landingsOf = (log: LogEntry[], ship: string) =>
  log
    .filter((e) => e.kind === "landed")
    .map((e): LogbookLanding => {
      const [, speed, g] = (e.detail ?? "").split(" · ");
      const vsi = Number.parseFloat(speed);
      return { at: e.at, place: e.title.replace("Landed ", ""), ship, grade: grade(vsi), vsi, g: g ? Number.parseFloat(g) : undefined };
    });

function generated(count: number): DemoSession[] {
  const noise = (n: number) => Math.abs(Math.sin(n * 12.9898) * 43758.5453) % 1;
  return Array.from({ length: count }, (_, i) => {
    const started = at(Math.floor(i / 2), i % 2 ? "14:00" : "20:00");
    const log: LogEntry[] = [];
    for (let k = 14; k >= 0; k--) {
      const vsi = -(0.5 + noise(i * 20 + k) * 8.5);
      const t = started + k * 600_000;
      if (k % 3 === 2) log.push({ at: t, kind: "landed", title: "Landed Area18", detail: `${grade(vsi)} · ${vsi.toFixed(1)} m/s · 1.2 G` });
      else if (k % 3 === 1) log.push({ at: t, kind: "jump", title: "Quantum jump", detail: "CRU-L1 → ARC-L1 · 31.8 Gm · 3:12 · QT -11 %" });
      else log.push({ at: t, kind: "departed", title: "Departed Seraphim Station", detail: "Crusader" });
    }
    return {
      started, ended: started + 9_000_000, live: i === 0, play_s: 3000 + noise(i) * 9000, flights: 5, jumps: 5,
      distance_m: noise(i + 0.5) * 1e11, uec: Math.round((noise(i + 0.3) - 0.2) * 1e5), log, landings: landingsOf(log, "Cutlass Black"),
    };
  });
}

const head = ({ log: _, landings: __, ...h }: DemoSession): SessionHead => h;
const mean = (all: number[]) => (all.length ? all.reduce((a, b) => a + b, 0) / all.length : undefined);

/** Answers like the PC does (crates/doreenos-core/src/logbook.rs). */
export function demoLogbook(sessions: string | null): (ask: LogbookAsk) => LogbookReply {
  const n = Number(sessions);
  const all = sessions === null ? figma() : n > 2 ? generated(n) : figma().slice(0, n);
  const landings = all.flatMap((s) => s.landings);
  const page = <T,>(items: T[], size: number): [T[], boolean] => [items.slice(0, size), items.length > size];
  return (ask) => {
    if (ask.what === "sessions") {
      const [some, more] = page(all.filter((s) => s.started < (ask.before ?? Infinity)), 50);
      return { what: "sessions", total: all.length, since: all[all.length - 1]?.started, sessions: some.map(head), more };
    }
    if (ask.what === "session") {
      const one = all.find((s) => s.started === ask.started);
      return one ? { what: "session", head: head(one), log: one.log } : { what: "failed", text: "SESSION NOT FOUND" };
    }
    if (ask.what === "landings") {
      const [some, more] = page(landings.filter((l) => l.at < (ask.before ?? Infinity)), 100);
      const vsi = landings.map((l) => l.vsi);
      const graded = (g: string) => landings.filter((l) => l.grade === g).length;
      const summary = { total: landings.length, smooth: graded("SMOOTH"), rough: graded("ROUGH"), hard: graded("HARD"), softest: Math.max(...vsi), average: mean(vsi), hardest: Math.min(...vsi) };
      return { what: "landings", summary, landings: some, more };
    }
    const last = (ask.last ? all.slice(0, ask.last) : all).slice().reverse();
    const points = last.map((s): TrendPoint => ({
      started: s.started, play_s: s.play_s, flights: s.flights, jumps: s.jumps, distance_m: s.distance_m, uec: s.uec, vsi: mean(s.landings.map((l) => l.vsi)),
    }));
    const sum = (f: (p: TrendPoint) => number) => points.reduce((a, p) => a + f(p), 0);
    const uec = sum((p) => p.uec ?? 0);
    return {
      what: "trends", points,
      total: { started: points[0]?.started ?? 0, play_s: sum((p) => p.play_s), flights: sum((p) => p.flights), jumps: sum((p) => p.jumps), distance_m: sum((p) => p.distance_m), uec, vsi: mean(last.flatMap((s) => s.landings.map((l) => l.vsi))) },
      average: { play_s: sum((p) => p.play_s) / (points.length || 1), distance_m: sum((p) => p.distance_m) / (points.length || 1), uec: uec / (points.length || 1) },
    };
  };
}
