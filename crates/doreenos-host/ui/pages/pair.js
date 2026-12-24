// Pairing: first the certificate, then the code, then the name of the device that paired.
// A code is made only when the second step opens.

import { button, el, head, icon, mark, onChange, panel, state as stateMark } from "../dom.js";

/** How long a code lasts (CODE_LIFETIME in pairing.rs), for the bar. */
const CODE_SECS = 300;
const BARS = 20;

const clock = (seconds) => `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;

export function open(app) {
  const title = head("Pair a device", "");
  const back = button("‹  Devices", () => app.show("devices"));
  back.className = "back";
  title.node.firstChild.prepend(back);
  title.node.querySelector(".sub").remove();

  const tabs = el("div", { class: "tabs" });
  const body = el("div", { class: "stack fill" });
  let step = "certificate";
  let known; // the ids paired before this page opened
  let paired; // the id of the device that paired here
  let newest; // the newest state
  let url; // where devices open DoreenOS
  let watch = () => {};
  let closed = false;

  function go(next) {
    step = next;
    watch = () => {};
    drawTabs();
    if (step === "certificate") certificateStep();
    if (step === "code") codeStep();
    if (step === "paired") pairedStep();
  }

  function drawTabs() {
    const tab = (number, name, target) => {
      const now = step === target;
      const done = step === "paired" || (step === "code" && target === "certificate");
      return el("button", { type: "button", disabled: step === "paired" || now, "aria-current": now ? "step" : undefined, onclick: () => go(target) },
        done ? mark("good") : el("span", { class: "mono-s" }, number),
        name,
        done ? el("span", { class: "mono-xs good" }, "DONE") : null);
    };
    tabs.replaceChildren(tab("1", "Certificate", "certificate"), tab("2", "Pair", "code"));
  }

  const address = (label, text) =>
    el("div", { class: "address" }, el("span", { class: "label-s dim" }, label), el("span", { class: "mono-s copy" }, text));

  /** The drawing comes from our own Rust code and our own address, so it may go in as markup. */
  function qr(drawing) {
    const box = el("div", { class: "qr" });
    box.innerHTML = drawing;
    return box;
  }

  function problem(error) {
    const again = button("Try again", () => go(step), "primary");
    body.replaceChildren(panel("paired", el("p", { class: "danger" }, String(error)), el("div", { class: "actions" }, again)));
  }

  async function certificateStep() {
    let info;
    try {
      info = await app.invoke("certificate_info");
    } catch (error) {
      if (!closed && step === "certificate") problem(error);
      return;
    }
    if (closed || step !== "certificate") return;
    body.replaceChildren(panel("pairing", qr(info.qr_svg), el("div", { class: "text" },
      el("h1", {}, "Scan this first"),
      el("p", {}, "The first time only, a device needs a certificate, so its link to this PC is encrypted."),
      el("p", {}, "Scan the code with the camera and follow the steps on the device. Already installed? Go on to Pair."),
      address("Or open", info.url),
      button("Next: Pair", () => go("code"), "primary wide"))));
  }

  async function codeStep() {
    let info;
    try {
      info = await app.invoke("new_pairing_code");
    } catch (error) {
      if (!closed && step === "code") problem(error);
      return;
    }
    if (closed || step !== "code") return;
    const drawing = qr(info.qr_svg);
    const digits = el("div", { class: "digits mono-m" }, ...[...info.code].map((digit) => el("span", {}, digit)));
    const bars = Array.from({ length: BARS }, () => el("i"));
    const left = el("div", { class: "mono-xs" });
    const again = button("New code", () => go("code"), "wide");
    const page = panel("pairing", drawing, el("div", { class: "text" },
      el("h1", {}, "Scan to pair"),
      el("p", {}, "The code fills itself in. No camera? Open the address on the device and type the code."),
      digits,
      el("div", { class: "bar", "aria-hidden": "true" }, ...bars),
      left,
      address("Address", info.url.replace(/\/#pair$/, "")),
      again));
    page.dataset.tone = "active";
    body.replaceChildren(page);

    const draw = onChange((pairing) => {
      const open = pairing.state === "open";
      const locked = pairing.state === "locked";
      const seconds = open ? pairing.expires_in_secs : 0;
      bars.forEach((bar, i) => (bar.dataset.on = String(i < Math.ceil((seconds / CODE_SECS) * BARS))));
      left.textContent = open
        ? `VALID FOR ${clock(seconds)}`
        : locked ? `TOO MANY WRONG CODES. WAIT ${clock(pairing.for_secs)}` : "EXPIRED. MAKE A NEW CODE.";
      left.classList.toggle("danger", !open);
      drawing.dataset.old = digits.dataset.old = String(!open);
      again.classList.toggle("primary", !open);
    });
    draw({ state: "open", expires_in_secs: info.expires_in_secs });
    // The state already on its way may be older than this code, so the first one is skipped.
    let first = true;
    watch = (state) => {
      if (!first) draw(state.pairing);
      first = false;
    };
  }

  function pairedStep() {
    const connection = el("div");
    const name = el("div", { class: "name cut" });
    const page = panel("paired", icon("device", 66), connection, name,
      el("p", { class: "dim" }, "Tip: add DoreenOS to the device's home screen to use it as an app."),
      el("div", { class: "actions" },
        button("Done", () => app.show("home"), "primary"),
        button("Rename", () => app.show("devices", { rename: paired }))));
    page.dataset.tone = "active";
    body.replaceChildren(page);
    const draw = onChange((device) => {
      name.textContent = device.name;
      connection.replaceChildren(stateMark("good", device.connected ? "PAIRED AND CONNECTED" : "PAIRED"));
    });
    watch = (state) => {
      const device = state.devices.find(({ id }) => id === paired);
      if (device) draw(device);
      else app.show("devices"); // forgotten again
    };
    watch(newest);
  }

  go("certificate");
  return {
    node: el("div", { class: "page pair" }, title.node, tabs, body),
    update(state) {
      newest = state;
      known ??= new Set(state.devices.map(({ id }) => id));
      const fresh = state.devices.find(({ id }) => !known.has(id));
      if (fresh && step !== "paired") {
        paired = fresh.id;
        go("paired");
        return;
      }
      // The codes on screen hold the old address.
      const moved = url !== undefined && url !== state.address.url;
      url = state.address.url;
      if (moved && step !== "paired") go(step);
      else watch(state);
    },
    close: () => (closed = true),
  };
}
