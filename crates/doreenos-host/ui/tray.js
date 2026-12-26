// The tray panel: the status and the most used buttons, at the tray icon. It opens hidden;
// `fit_tray_panel` shows it once it is drawn. It closes when you click elsewhere (tray.rs).

import { button, el, icon, mark, onChange, state as stateMark } from "./dom.js";
import { allDevices, pageName } from "./pages/home.js";

const { invoke } = window.__TAURI__.core;

const tray = document.getElementById("tray");
const update = document.getElementById("update");
const status = document.getElementById("status");

const openPage = (page) => () => invoke("open_page", { page });
const close = () => invoke("close_tray_panel");

// Both are the first button; `draw` shows the one that is needed.
const pair = button("Pair a device", openPage("pair"), "primary");
const fixLink = button("Fix the game link", openPage("game"), "primary");
fixLink.hidden = true;
const problem = el("p", { class: "danger", hidden: true });
const openHere = button("Open on this PC", async () => {
  try {
    await invoke("open_on_this_pc", { pair: false });
    close();
  } catch (error) {
    problem.textContent = String(error);
    problem.hidden = false;
    fit();
  }
});
document.getElementById("buttons").append(pair, fixLink, openHere, problem, button("Checklists", openPage("checklists")));
document.getElementById("footer").append(
  el("button", { type: "button", onclick: openPage("home") }, "Open DoreenOS"),
  el("button", { type: "button", class: "dim", onclick: () => invoke("quit") }, "Quit"));
update.addEventListener("click", openPage("update"));
document.addEventListener("keydown", (event) => {
  if (event.key === "Escape") close();
});

/** Makes the window as tall as the content and shows it. */
function fit() {
  tray.classList.add("measure");
  const height = tray.offsetHeight;
  tray.classList.remove("measure");
  return invoke("fit_tray_panel", { height });
}

const day = (seconds) =>
  new Date(seconds * 1000).toLocaleDateString("en-GB", { day: "numeric", month: "short" }).toUpperCase();

const row = (look, picture, name, line, ...right) =>
  el("div", { class: `row ${look}` }, icon(picture, 22),
    el("div", { class: "grow" }, el("div", { class: "label cut" }, name), el("div", { class: "mono-xs cut" }, line)), ...right);

/** The ship and the place, as far as known. */
const nowLine = ({ in_game, ship, place }) =>
  in_game ? [ship, place].filter(Boolean).join(" · ").toUpperCase() || "IN GAME" : "NOT IN GAME";

function gameRow({ link, saved }, now) {
  if (link === "linked") return row("", "game", "Star Citizen", nowLine(now), stateMark("good", "LINKED"));
  if (link === "refused") return row("refused", "game", "Star Citizen", "PASSPHRASE NOT ACCEPTED", stateMark("danger", "REFUSED"));
  return row("off", "game", "Star Citizen", saved ? "NOT RUNNING" : "NO PASSPHRASE YET", stateMark("nodata", "WAITING"));
}

const deviceRow = ({ name, paired_at, connected, page, pinned }) =>
  row(connected ? "" : "off", "device", name,
    page ? `${pageName(page)} · ${pinned ? "PINNED" : "AUTO"}` : `PAIRED ${day(paired_at)}`,
    connected ? stateMark("good", "CONNECTED") : stateMark("off", "NOT CONNECTED"));

/** Draws the state, or that DoreenOS is restarting when there is none. */
const draw = onChange((shown) => {
  if (!shown) {
    status.replaceChildren(row("off", "game", "DoreenOS", "BACK IN A MOMENT", stateMark("nodata", "RESTARTING")));
    fit();
    return;
  }
  const { version, news, game, now, devices, full } = shown;
  document.getElementById("version").textContent = version;
  update.hidden = !news;
  update.replaceChildren(mark("ring"), el("span", { class: "label grow" }, `Version ${news} is out`), el("span", { class: "label-s" }, "See  ›"));
  // Connected ones first; the rest keep their order.
  const sorted = [...devices].sort((a, b) => Number(b.connected) - Number(a.connected));
  status.replaceChildren(gameRow(game, now), ...(sorted.length
    ? sorted.map(deviceRow)
    : [row("off", "device", "No device", "PAIR ONE TO START")]));
  fixLink.hidden = game.link !== "refused";
  pair.hidden = !fixLink.hidden;
  pair.disabled = full;
  fit();
});

(async function poll() {
  try {
    const state = await invoke("window_state");
    draw({
      version: state.version,
      news: state.updates.available?.version,
      game: { link: state.game.link, saved: state.game.saved },
      now: state.now,
      devices: allDevices(state),
      full: state.devices.length >= state.max_devices,
    });
  } catch {
    draw(null);
  }
  setTimeout(poll, 1000);
})();
