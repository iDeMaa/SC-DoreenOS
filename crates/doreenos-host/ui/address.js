// The notice about this PC's network address, on Home and Devices: it changed, or there is none.

import { button, el, mark, onChange, panel } from "./dom.js";

export function addressNotice(app) {
  const title = el("div", { class: "label" });
  const text = el("p", { class: "dim" });
  const done = button("Got it", async () => {
    try {
      await app.invoke("dismiss_address_notice");
    } catch (error) {
      text.textContent = String(error);
    }
    app.refresh();
  });
  const node = panel("address-notice", mark("warning"), el("div", { class: "grow" }, title, text), done);
  node.dataset.tone = "warning";
  node.hidden = true;

  const update = onChange(({ url, moved, offline }) => {
    node.hidden = !moved && !offline;
    done.hidden = offline;
    title.textContent = offline ? "No network found" : "This PC has a new address";
    text.replaceChildren(...(offline
      ? ["Devices can't connect yet. DoreenOS goes on by itself when the network is back."]
      : ["Open ", el("span", { class: "copy" }, url), " on each device and pair it again. The certificate stays."]));
  });
  return { node, update };
}
