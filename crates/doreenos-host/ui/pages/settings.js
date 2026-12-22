// Settings for this PC: start with Windows, updates, the version and About.

import { busy, button, el, head, onChange, panel, toggle } from "../dom.js";

export function open(app) {
  /** One switch with its texts. `command` gets `{ on }`. */
  function setting(name, text, command) {
    const line = el("p", { class: "dim" }, text);
    const word = el("span", { class: "mono-xs" });
    const control = toggle(name, async (on) => {
      try {
        await app.invoke(command, { on });
        line.textContent = text;
        line.className = "dim";
      } catch (error) {
        line.textContent = String(error);
        line.className = "danger";
      }
      app.refresh();
    });
    return {
      node: el("div", { class: "setting" }, el("div", { class: "grow" }, el("div", { class: "label" }, name), line),
        el("div", { class: "state" }, word, control.node)),
      set(on) {
        word.textContent = on ? "ON" : "OFF";
        control.set(on);
      },
    };
  }
  const start = setting("Start with Windows", "DoreenOS waits in the tray after you sign in.", "set_start_with_windows");
  const checks = setting("Check for updates", "Asks GitHub once a day. Sends nothing about you or your game.", "set_update_checks");

  const version = el("div", { class: "mono-m" });
  const newest = el("p", { class: "dim" });
  const check = button("Check now", () =>
    // The answer, also a failed one, is in the next state.
    busy([check], "Checking…", () => app.invoke("check_for_update_now").catch(() => {}).then(app.refresh)));
  const whatsNew = button("What's new", () => app.show("update"), "primary");
  const drawVersion = onChange(({ installed, updates }) => {
    version.textContent = installed;
    newest.textContent = newestText(updates);
    whatsNew.hidden = !updates.available;
    check.hidden = Boolean(updates.available);
  });

  const problem = el("p", { class: "danger", hidden: true });
  const link = (label, name) => button(label, () =>
    app.invoke("open_link", { name }).then(
      () => (problem.hidden = true),
      (error) => {
        problem.textContent = String(error);
        problem.hidden = false;
      }));
  const about = panel("about", el("h2", {}, "About"),
    el("p", {}, "DoreenOS by DeMaa. Free, and made for the Star Citizen community."),
    el("p", { class: "dim" }, "This project is unofficial and independent. It is neither endorsed nor supported by Roberts Space Industries or Cloud Imperium Games."),
    el("div", { class: "actions" }, link("GitHub", "github"), link("Privacy", "privacy"), link("Licences", "licences")),
    problem);
  about.dataset.tone = "off";

  return {
    node: el("div", { class: "page" },
      head("Settings", "For this PC. Display, pages and data are in Settings on your device.").node,
      panel("settings-rows", el("div", { class: "rows" }, start.node, checks.node)),
      panel("", el("h2", {}, "Version"), el("div", { class: "version" }, el("div", { class: "grow" }, version, newest), check, whatsNew)),
      about),
    update(state) {
      start.set(state.start_with_windows);
      checks.set(state.updates.enabled);
      // `today` makes the text change at midnight.
      drawVersion({ installed: state.version, updates: state.updates, today: new Date().toDateString() });
    },
  };
}

function newestText({ available, checked_at, failed, enabled }) {
  if (available) return `Version ${available.version} is out.`;
  if (!checked_at) return enabled ? "Not checked yet since DoreenOS started." : "The daily check is off.";
  const at = new Date(checked_at * 1000);
  const time = at.toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });
  const today = at.toDateString() === new Date().toDateString();
  const when = today ? `today at ${time}` : `on ${at.toLocaleDateString("en-GB", { day: "numeric", month: "short" })} at ${time}`;
  return failed ? `GitHub didn't answer ${when}. Try again later.` : `Newest version. Checked ${when}.`;
}
