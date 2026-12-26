// Small helpers to build the window's pages. Text always goes in as text, never as markup: a
// device picks its own name.

/** An element: el("p", { class: "dim", onclick: fn, hidden: true }, "text", child). */
export function el(tag, attributes = {}, ...children) {
  const node = document.createElement(tag);
  for (const [name, value] of Object.entries(attributes)) {
    if (name.startsWith("on")) node.addEventListener(name.slice(2), value);
    else if (value === true) node.setAttribute(name, "");
    else if (value !== false && value !== undefined) node.setAttribute(name, value);
  }
  node.append(...children.filter((child) => child !== null && child !== undefined));
  return node;
}

export function button(label, onclick, look = "") {
  return el("button", { type: "button", class: `btn ${look}`, onclick }, label);
}

/** A panel with cut corners. Tone: default, active, danger or off. */
export function panel(look, ...children) {
  const frame = el("div", { class: "frame" }, el("i", { class: "bracket" }), el("i", { class: "bracket" }));
  return el("section", { class: `panel ${look}` }, frame, ...children);
}

/** A page's title with the line under it, and what stands at the right. */
export function head(title, sub, ...right) {
  const heading = el("h1", {}, title);
  const line = el("p", { class: "sub" }, sub);
  const node = el("div", { class: "head" }, el("div", { class: "grow" }, heading, line), ...right);
  const set = (newTitle, newSub) => {
    heading.textContent = newTitle;
    line.textContent = newSub;
  };
  return { node, set };
}

/** A state mark: good, warning, danger, off, nodata or ring. */
export const mark = (kind) => el("span", { class: "mark", "data-mark": kind });

/** A state mark with its word, such as "CONNECTED". */
export const state = (kind, text) =>
  el("span", { class: "state", "data-mark": kind }, mark(kind), el("span", { class: "mono-xs" }, text));

// The Figma icons (24 px grid).
const ICONS = {
  home: "M4 11L12 4L20 11M6 10V20H18V10M10 20V14H14V20",
  device: "M10 16.5H14M4 5H20V19H4V5Z",
  pc: "M12 16V20M8 20H16M3 5H21V16H3V5Z",
  game: "M12 3L15 11L21 16L15 15L12 21L9 15L3 16L9 11L12 3Z",
  check: "M4 12L9 17L20 6",
  headset: "M3 9L5 7L19 7L21 9L21 16L19 18L15 18L13 15L11 15L9 18L5 18L3 16Z",
  link: "M2 12H6L9 6L15 18L18 12H22",
  settings:
    "M7.78 18.32L10.52 19.45L10.82 21.93H13.18L13.48 19.45L16.22 18.32L18.19 19.85L19.85 18.19L18.32 16.22L19.45 13.48L21.93 13.18V10.82L19.45 10.52L18.32 7.78L19.85 5.81L18.19 4.15L16.22 5.68L13.48 4.55L13.18 2.07H10.82L10.52 4.55L7.78 5.68L5.81 4.15L4.15 5.81L5.68 7.78L4.55 10.52L2.07 10.82V13.18L4.55 13.48L5.68 16.22L4.15 18.19L5.81 19.85L7.78 18.32ZM9.4 12A2.6 2.6 0 1 0 14.6 12A2.6 2.6 0 1 0 9.4 12Z",
};

export function icon(name, size) {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  for (const [key, value] of Object.entries({ class: "icon", viewBox: "0 0 24 24", width: size, height: size, "aria-hidden": "true" }))
    svg.setAttribute(key, value);
  const path = document.createElementNS("http://www.w3.org/2000/svg", "path");
  path.setAttribute("d", ICONS[name]);
  svg.append(path);
  return svg;
}

/** An on/off switch. `change(on)` runs on a press; `set(on)` shows a value. */
export function toggle(label, change) {
  const node = el("button", {
    type: "button", class: "switch", role: "switch", "aria-label": label, "aria-checked": "false",
    onclick: () => change(node.getAttribute("aria-checked") !== "true"),
  });
  return { node, set: (on) => node.setAttribute("aria-checked", String(on)) };
}

/** Runs `draw(value)` only when `value` differs from the last time, so a page that is asked to
 * update every second keeps its focus, scroll position and hover. */
export function onChange(draw) {
  let last;
  return (value) => {
    const now = JSON.stringify(value);
    if (now === last) return;
    last = now;
    draw(value);
  };
}

/** Disables `buttons` and shows `label` on the first one while `work` runs. */
export async function busy(buttons, label, work) {
  const before = buttons[0].textContent;
  for (const b of buttons) b.disabled = true;
  buttons[0].textContent = label;
  try {
    await work();
  } finally {
    buttons[0].textContent = before;
    for (const b of buttons) b.disabled = false;
  }
}
