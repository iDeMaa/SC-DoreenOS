// Devices: every paired device with the page it shows, Rename and Forget, the VR panel while its
// switch is on, and the newest button presses.

import { button, el, head, icon, onChange, panel, state as stateMark } from "../dom.js";
import { addressNotice } from "../address.js";
import { pageName, pageTag } from "./home.js";

/** The VR panel's id (`PANEL` in pairing.rs). */
const PANEL = 0;

/** How long Forget waits for its second click. */
const ARMED_MS = 3000;

const day = (seconds) =>
  new Date(seconds * 1000).toLocaleDateString("en-GB", { day: "numeric", month: "short", year: "numeric" }).toUpperCase();

/** `options.rename`: the id of a device whose name opens for editing. */
export function open(app, options) {
  const pairButton = button("Pair a device", () => app.show("pair"), "primary");
  const title = head("Devices", "", pairButton);
  const notice = addressNotice(app);
  const list = panel("device-list");
  const rows = el("div", { class: "rows scroll" });
  list.append(rows);
  const pressRows = el("div", { class: "rows scroll" });
  const presses = panel("presses fill", el("h2", {}, "Recent presses"), pressRows);
  presses.dataset.tone = "off";

  let devices = [];
  let shown = []; // the page of each device, which changes far more often
  let renaming = options.rename; // the device whose name is being edited
  let armed; // the device whose Forget waits for a second click
  let disarm;

  const drawRows = () => {
    rows.replaceChildren(...(devices.length
      ? devices.map((device) => (device.id === PANEL ? panelRow(device) : device.id === renaming ? renameRow(device) : row(device)))
      : [el("p", { class: "empty" }, "No devices paired yet.")]));
    fillPages();
    if (armed !== undefined) arm(undefined);
    rows.querySelector("input")?.select();
  };

  /** Changes only the page names, so a new page doesn't disturb a click or a name being typed. */
  function fillPages() {
    for (const slot of rows.querySelectorAll(".device-page")) {
      const { page, pinned } = shown.find((device) => device.id === Number(slot.dataset.device)) ?? {};
      slot.hidden = !page;
      slot.replaceChildren(...(page ? [el("div", { class: "mono-s cut" }, pageName(page)), pageTag(pinned)] : []));
    }
  }

  /** Changes only the Forget buttons, so a name being typed in another row stays. */
  function arm(id) {
    clearTimeout(disarm);
    armed = id;
    for (const forget of rows.querySelectorAll(".forget")) {
      const on = Number(forget.dataset.device) === armed;
      forget.textContent = on ? "Click again" : "Forget";
      forget.classList.toggle("armed", on);
    }
  }

  function row(device) {
    const rename = button("Rename", () => {
      renaming = device.id;
      drawRows();
    });
    const forget = button("Forget", async () => {
      if (armed === device.id) {
        arm(undefined);
        await app.invoke("forget_device", { id: device.id }).catch(() => {});
        app.refresh();
        return;
      }
      arm(device.id);
      disarm = setTimeout(() => arm(undefined), ARMED_MS);
    }, "forget");
    forget.dataset.device = device.id;
    return el("div", { class: `row ${device.connected ? "" : "away"}` },
      ...facts("device", "NOT CONNECTED", device, el("span", { class: "mono-xs" }, `PAIRED ${day(device.paired_at)}`)), rename, forget);
  }

  /** What every row starts with: the icon, the name, and what the device does now. */
  const facts = (picture, away, device, ...more) => [
    icon(picture, 26),
    el("div", { class: "grow" },
      el("div", { class: "label cut" }, device.name),
      el("div", { class: "device-facts" },
        device.connected ? stateMark("good", "CONNECTED") : stateMark("off", away), ...more)),
    el("div", { class: "device-page", "data-device": device.id }),
  ];

  /** The VR panel isn't paired, so there is nothing to rename or forget: its switch is in Settings. */
  const panelRow = (device) =>
    el("div", { class: `row vr-row ${device.connected ? "" : "away"}` },
      ...facts("headset", device.waiting ? "WAITING FOR STEAMVR" : "NOT CONNECTED", device,
        device.connected ? el("span", { class: "mono-xs" }, "IN YOUR HEADSET") : null));

  function renameRow(device) {
    const hint = el("div", { class: "mono-xs" }, "Enter saves, Esc cancels");
    const input = el("input", {
      type: "text", maxlength: "32", "aria-label": "New name", value: device.name, spellcheck: "false",
      onkeydown: (event) => {
        if (event.key === "Enter") save();
        if (event.key === "Escape") stop();
      },
    });
    const stop = () => {
      renaming = undefined;
      drawRows();
    };
    const save = async () => {
      try {
        await app.invoke("rename_device", { id: device.id, name: input.value });
        renaming = undefined;
        await app.refresh();
        drawRows();
      } catch (error) {
        hint.textContent = String(error);
        hint.classList.add("danger");
        input.focus();
      }
    };
    return el("div", { class: "row renaming" }, icon("device", 26), el("div", { class: "grow" }, input, hint),
      button("Save", save, "primary"), button("Cancel", stop));
  }

  const drawList = onChange((newest) => {
    devices = newest;
    if (!devices.some((device) => device.id === renaming)) renaming = undefined;
    // While a name is being edited, a redraw would throw the typing away. Saving or cancelling
    // draws the newest list.
    if (renaming === undefined || !rows.querySelector("input")) drawRows();
  });
  const drawPages = onChange((newest) => {
    shown = newest;
    fillPages();
  });
  const drawPresses = onChange((all) => {
    pressRows.replaceChildren(...(all.length
      ? all.map((press) => el("div", { class: "press" },
          el("span", { class: "mono-xs" }, new Date(press.at * 1000).toLocaleTimeString("en-GB")),
          el("span", { class: "label cut" }, press.button),
          el("span", { class: "dim grow cut" }, press.device),
          stateMark(press.sent ? "good" : "danger", press.outcome.toUpperCase())))
      : [el("p", { class: "empty" }, "No buttons pressed yet.")]));
  });

  return {
    node: el("div", { class: "page devices" }, title.node, notice.node, list, presses),
    update(state) {
      notice.update(state.address);
      const full = state.devices.length >= state.max_devices;
      title.set("Devices", `${state.devices.length} of ${state.max_devices} paired${full ? ". Forget one to pair another." : ""}`);
      pairButton.disabled = full;
      const all = state.vr.on ? [...state.devices, state.vr.panel] : state.devices;
      drawPages(all.map(({ id, page, pinned }) => ({ id, page, pinned })));
      const waiting = state.vr.state.name === "waiting";
      drawList(all.map(({ id, name, paired_at, connected }) => ({ id, name, paired_at, connected, waiting: id === PANEL && waiting })));
      drawPresses(state.presses);
    },
    close: () => clearTimeout(disarm),
  };
}
