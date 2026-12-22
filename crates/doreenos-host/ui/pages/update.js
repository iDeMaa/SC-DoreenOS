// The update page: what's new in the newer version, and the way to its installer.

import { button, el, head, mark, onChange, panel } from "../dom.js";

/** "2027-01-18T18:30:00Z" as "18 JAN 2027". Anything that isn't a date is shown as it is. */
function day(text) {
  const date = new Date(text);
  if (Number.isNaN(date.getTime())) return text;
  return date.toLocaleDateString("en-GB", { day: "numeric", month: "short", year: "numeric", timeZone: "UTC" }).toUpperCase();
}

export function open(app) {
  const title = head("", "Your logbook, checklists and settings stay as they are.");
  const line = title.node.querySelector(".sub");
  const installed = el("span", { class: "mono-s" });
  const released = el("span", { class: "mono-s" });
  const facts = panel("facts",
    el("div", {}, el("span", { class: "label-s dim" }, "You have"), installed),
    el("div", {}, el("span", { class: "label-s dim" }, "Released"), released));
  const list = el("ul", { class: "scroll" });
  const news = panel("news fill", el("h2", {}, "What's new"), list);
  const get = button("Get the installer", async () => {
    try {
      await app.invoke("get_installer");
    } catch (error) {
      line.textContent = String(error);
      line.classList.add("danger");
    }
  }, "primary");

  const draw = onChange((update) => {
    title.node.querySelector("h1").textContent = `Version ${update.version} is out`;
    installed.textContent = update.installed;
    released.textContent = day(update.date);
    // A release without notes: no heading above an empty list.
    news.hidden = update.news.length === 0;
    list.replaceChildren(...update.news.map((text) => el("li", {}, mark("ring"), text)));
  });
  return {
    node: el("div", { class: "page update" }, title.node, facts, news, el("div", { class: "actions" }, get, button("Later", () => app.show("home")))),
    update(state) {
      if (state.updates.available) draw(state.updates.available);
      else app.show("home"); // checks were turned off, or the version was taken back
    },
  };
}
