// Home: the live status, or the three steps of the first start until they are done.

import { button, busy, el, head, icon, mark, onChange, panel, state as stateMark, toggle } from "../dom.js";
import { addressNotice } from "../address.js";
import { KEPT, passphraseBox } from "../passphrase.js";

const PAGE_NAMES = {
  offline: "NOT IN GAME",
  not_in_game: "NOT IN GAME",
  missiles: "COMBAT",
  on_foot: "ON FOOT",
};
/** A page's name as devices show it. */
export const pageName = (page) => PAGE_NAMES[page] ?? page.toUpperCase();

/** Whether a device's page is pinned there or follows auto. */
export const pageTag = (pinned) => el("span", { class: `mono-xs page-tag ${pinned ? "pinned" : ""}` }, pinned ? "PINNED" : "AUTO");

/** Every paired device, and the VR panel while it is connected. */
export const allDevices = ({ devices, vr }) => (vr.panel.connected ? [...devices, vr.panel] : devices);

export function open(app) {
  const node = el("div", { class: "scroll-page" });
  let view;
  let shown;

  return {
    node,
    update(state) {
      const steps = setupSteps(state);
      const wanted = Object.values(steps).every(Boolean) ? "status" : "first-start";
      if (wanted !== shown) {
        shown = wanted;
        view = wanted === "status" ? status(app) : firstStart(app);
        node.replaceChildren(view.node);
      }
      view.update(state, steps);
    },
  };
}

/** Which steps of the first start are done. */
function setupSteps(state) {
  return {
    game: state.game.saved || state.game.link === "linked",
    device: state.devices.length > 0,
    start: state.start_chosen,
  };
}

// ---- Set up: the live status ----

function status(app) {
  const notice = addressNotice(app);
  const title = head("", "");
  const chain = el("div", { class: "chain" });
  const link = panel("link", el("h2", {}, "Link"), chain);

  const now = el("p", { class: "now dim cut" });
  const problem = el("p", { class: "danger", hidden: true });
  const openHere = button("Open on this PC", async () => {
    try {
      await app.invoke("open_on_this_pc", { pair: false });
      problem.hidden = true;
    } catch (error) {
      problem.textContent = String(error);
      problem.hidden = false;
    }
  }, "wide");
  const list = el("div", { class: "home-devices rows scroll" });
  const pairButton = button("Pair a device", () => app.show("pair"), "primary wide");
  const devices = panel("on-screen", el("div", { class: "on-screen-head" }, el("h2", {}, "Devices"), now), list, problem,
    el("div", { class: "actions" }, openHere, pairButton));

  const last = panel("last row");
  last.dataset.tone = "off";

  const drawLink = onChange(({ game, connected }) => {
    const linked = game.link === "linked";
    const refused = game.link === "refused";
    title.set(...headline(game.link, connected));
    link.dataset.tone = linked && connected ? "active" : refused ? "danger" : "";
    const gameState = linked
      ? stateMark("good", `${game.actions ?? 0} ACTIONS`)
      : refused ? stateMark("danger", "REFUSED") : stateMark("nodata", "NOT RUNNING");
    const count = connected === 0 ? "NO DEVICE" : connected === 1 ? "1 DEVICE" : `${connected} DEVICES`;
    chain.replaceChildren(
      station("game", "STAR CITIZEN", gameState, linked, refused),
      wire(linked),
      station("pc", "THIS PC", stateMark("good", "RUNNING"), true),
      wire(connected > 0),
      station("device", count, connected ? stateMark("good", "CONNECTED") : stateMark("off", "NOT CONNECTED"), connected > 0),
    );
  });
  const drawNow = onChange(({ now: { in_game, ship, place, system }, linked }) => {
    now.textContent = in_game
      ? [ship, [place, system].filter(Boolean).join(", ")].filter(Boolean).join("  ·  ")
      : linked ? "The page changes when you enter the universe." : "The page changes when the game starts.";
  });
  const drawDevices = onChange((all) => {
    // Connected ones first; the rest keep their order.
    const sorted = [...all].sort((a, b) => Number(b.connected) - Number(a.connected));
    list.replaceChildren(...sorted.map((device) =>
      el("div", { class: `row ${device.connected ? "" : "dim"}` },
        icon("device", 20),
        el("span", { class: "label cut" }, device.name),
        el("span", { class: `mono-s page-name ${inGame(device.page) ? "" : "dim"}` }, device.page ? pageName(device.page) : ""),
        el("span", {}, device.page ? pageTag(device.pinned) : ""),
        device.connected ? stateMark("good", "CONNECTED") : stateMark("off", "NOT CONNECTED"))));
  });
  const drawLast = onChange((press) => {
    const frame = last.firstElementChild;
    last.replaceChildren(frame, el("span", { class: "label-s dim" }, "Last press"),
      ...(press
        ? [
            el("span", { class: "label" }, press.button),
            el("span", { class: "dim grow cut" }, press.device),
            el("span", { class: "mono-xs" }, new Date(press.at * 1000).toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" })),
            stateMark(press.sent ? "good" : "danger", press.outcome.toUpperCase()),
          ]
        : [el("span", { class: "label dim" }, "—")]));
  });

  return {
    node: el("div", { class: "page home" }, title.node, notice.node, link, devices, last),
    update(state) {
      notice.update(state.address);
      const devices = allDevices(state);
      const connected = devices.filter((device) => device.connected).length;
      drawLink({ game: state.game, connected });
      drawNow({ now: state.now, linked: state.game.link === "linked" });
      drawDevices(devices);
      drawLast(state.presses[0] ?? null);
      pairButton.disabled = state.devices.length >= state.max_devices;
    },
  };
}

const inGame = (page) => page !== "offline" && page !== "not_in_game";

function headline(link, connected) {
  if (link === "refused") return ["The game refused the passphrase", "Copy it again from the game and paste it under Game link."];
  if (link === "waiting") return ["Waiting for the game", "Start Star Citizen. DoreenOS links on its own."];
  if (connected === 0) return ["The game is linked", "Open DoreenOS on a device you paired."];
  return ["Everything is linked", "You can close this window. DoreenOS keeps running in the tray."];
}

const wire = (on) => el("div", { class: "wire", "data-on": String(on) });

const station = (picture, name, mark, on, refused = false) =>
  el("div", { class: "node", "data-on": String(on), "data-refused": String(refused) }, icon(picture, 28), el("span", { class: "label" }, name), mark);

// ---- First start: three steps ----

function firstStart(app) {
  const notice = addressNotice(app);
  const count = el("div", { class: "mono-m" });
  const title = head("First start", "Three steps, about five minutes. You can stop and come back.", count);
  const start = toggle("Start with Windows", choose);
  const slots = el("div", { class: "stack" });
  // Kept across redraws, so a half-typed passphrase stays.
  const game = gameStep(app);
  const device = deviceStep(app);
  const windows = windowsStep(choose);

  async function choose(on) {
    try {
      await app.invoke("set_start_with_windows", { on });
      windows.say("");
    } catch (error) {
      windows.say(String(error));
    }
    app.refresh();
  }

  const draw = onChange(({ steps, full, saved }) => {
    const done = Object.values(steps).filter(Boolean).length;
    count.textContent = `${done} / 3`;
    const now = Object.keys(steps).find((step) => !steps[step]);
    slots.replaceChildren(
      now === "game" ? step("01", "Link the game", "now", ...game.nodes)
        : step("01", "Link the game", steps.game, saved ? "The passphrase is saved. DoreenOS links when the game runs." : "The game is linked."),
      now === "device" ? step("02", "Pair a device", "now", ...device.nodes)
        : step("02", "Pair a device", steps.device, steps.device ? "Add or remove devices under Devices." : "On the same network. Or use this PC.",
          ...(steps.device ? [] : device.short)),
      now === "start" ? step("03", "Start with Windows", "now", ...windows.nodes)
        : step("03", "Start with Windows", steps.start, "DoreenOS waits in the tray, ready before the game.", start.node),
    );
    device.setFull(full);
  });

  return {
    node: el("div", { class: "page" }, title.node, notice.node, slots),
    update(state, steps) {
      notice.update(state.address);
      draw({ steps, saved: state.game.saved, full: state.devices.length >= state.max_devices });
      start.set(state.start_with_windows);
      game.update(state);
    },
  };
}

/** One step. `progress`: "now" for the open one, otherwise whether it is done. */
function step(number, name, progress, ...content) {
  const num = el("span", { class: "mono-xs" }, number);
  if (progress === "now") {
    const open = panel("setup-step now", el("div", { class: "step-head" }, num, mark("warning"), el("h1", {}, name)), ...content);
    open.dataset.tone = "active";
    return open;
  }
  const [text, ...right] = content;
  const closed = panel("setup-step", el("div", { class: "step-head" }, num, mark(progress ? "good" : "off"),
    el("div", { class: "grow" }, el("div", { class: "label" }, name), el("p", { class: "dim" }, text)), ...right));
  closed.dataset.tone = "off";
  return closed;
}

function gameStep(app) {
  const note = el("p", { class: "note" }, KEPT);
  const say = (text, look = "") => {
    note.textContent = text;
    note.className = `note ${look}`;
  };
  const link = button("Link the game", save, "primary");
  link.style.width = "200px";
  const box = passphraseBox(say, save);

  function save() {
    const passphrase = box.value();
    if (!passphrase || link.disabled) return;
    busy([link], "Linking…", async () => {
      try {
        await app.invoke("save_passphrase", { passphrase });
        box.input.value = "";
        say(KEPT);
      } catch (error) {
        say(String(error), "danger");
      }
      await app.refresh();
    });
  }

  const instructions = ["In Star Citizen, open Options › Comms, FOIP, VR & Head Tracking.", "Turn telemetry on and copy the passphrase.", "Paste it here."];
  return {
    nodes: [howto(instructions), box.node, el("div", { class: "actions" }, link), note],
    update: () => {},
  };
}

export const howto = (lines) =>
  el("ol", { class: "howto" }, ...lines.map((line, i) => el("li", {}, el("b", {}, String(i + 1)), el("span", {}, line))));

function deviceStep(app) {
  const note = el("p", { class: "note" });
  const useThisPc = async () => {
    try {
      await app.invoke("open_on_this_pc", { pair: true });
      note.textContent = "Your browser opens with the code filled in. If it warns about the certificate, choose Advanced and continue.";
      note.className = "note";
    } catch (error) {
      note.textContent = String(error);
      note.className = "note danger";
    }
  };
  const pairButtons = [button("Pair", () => app.show("pair")), button("Pair a device", () => app.show("pair"), "primary")];
  return {
    nodes: [
      howto(["Take a phone or another device on the same network.", "Scan two codes: one for the certificate, one to pair.", "No other device? Use the browser on this PC."]),
      el("div", { class: "actions" }, pairButtons[1], button("Use this PC", useThisPc)),
      note,
    ],
    short: [el("div", { class: "actions" }, button("Use this PC", useThisPc), pairButtons[0])],
    setFull: (full) => pairButtons.forEach((b) => (b.disabled = full)),
  };
}

function windowsStep(choose) {
  const note = el("p", { class: "note danger" });
  return {
    nodes: [
      el("p", { class: "note" }, "DoreenOS waits in the tray after you sign in, ready before the game. You can change this under Settings."),
      el("div", { class: "actions" }, button("Start with Windows", () => choose(true), "primary"), button("Not now", () => choose(false))),
      note,
    ],
    say: (text) => (note.textContent = text),
  };
}
