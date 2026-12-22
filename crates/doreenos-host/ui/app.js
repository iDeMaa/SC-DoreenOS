// The DoreenOS window: the side list, the page that is open, and the state behind both.
//
// A page is a file in pages/ with `open(app, options)`. It returns its element (`node`) and
// `update(state)`, which runs at once and then every second with the newest state from the PC
// (WindowState in window.rs). `close()` is optional.

import { el, icon, mark, onChange, state as stateMark } from "./dom.js";
import * as checklists from "./pages/checklists.js";
import * as devices from "./pages/devices.js";
import * as game from "./pages/game.js";
import * as home from "./pages/home.js";
import * as pair from "./pages/pair.js";
import * as settings from "./pages/settings.js";
import * as update from "./pages/update.js";

const { invoke } = window.__TAURI__.core;

const PAGES = { home, devices, pair, checklists, game, settings, update };

// The side list: page, icon, name.
const LIST = [
  ["home", "home", "Home"],
  ["devices", "device", "Devices"],
  ["checklists", "check", "Checklists"],
  ["game", "link", "Game link"],
  ["settings", "settings", "Settings"],
];

const root = document.getElementById("page");
const tag = document.getElementById("update-tag");
let state; // the newest WindowState
let current; // the open page

/** What a page can use. */
const app = { invoke, show, refresh };

const entries = LIST.map(([page, picture, name]) => {
  const entry = el("button", { type: "button", class: "label", onclick: () => show(page) }, icon(picture, 20), name);
  return [page, entry];
});
document.getElementById("nav").append(...entries.map(([, entry]) => entry));
tag.addEventListener("click", () => show("update"));

function show(name, options = {}) {
  const page = PAGES[name] ? name : "home";
  current?.close?.();
  current = PAGES[page].open(app, options);
  root.replaceChildren(current.node);
  root.scrollTop = 0;
  const listed = page === "pair" ? "devices" : page;
  for (const [entryPage, entry] of entries) {
    if (entryPage === listed) entry.setAttribute("aria-current", "page");
    else entry.removeAttribute("aria-current");
  }
  if (state) current.update(state);
}

const FOOTER = {
  linked: ["good", "GAME LINKED"],
  waiting: ["nodata", "WAITING FOR GAME"],
  refused: ["danger", "GAME LINK REFUSED"],
  restarting: ["nodata", "RESTARTING"],
};
const drawLink = onChange((link) => {
  document.getElementById("game-state").replaceChildren(stateMark(...FOOTER[link]));
});
const drawVersion = onChange((version) => {
  document.getElementById("version").textContent = `VERSION ${version}`;
});
const drawTag = onChange((version) => {
  tag.hidden = !version;
  tag.replaceChildren(mark("ring"), `${version} is out`);
});

/** Asks for the newest state now, for example right after a change. */
async function refresh() {
  try {
    state = await invoke("window_state");
  } catch {
    drawLink("restarting"); // the page keeps what it showed
    return;
  }
  drawLink(state.game.link);
  drawVersion(state.version);
  drawTag(state.updates.available?.version ?? "");
  current.update(state);
}

show(location.hash.slice(1));
window.__TAURI__.event.listen("show-page", (event) => show(event.payload));
// One ask at a time: the next starts a second after the last one's answer.
(async function poll() {
  await refresh();
  setTimeout(poll, 1000);
})();
