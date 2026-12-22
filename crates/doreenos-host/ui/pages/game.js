// Game link: how the link is doing, and the passphrase with Save and Test.

import { busy, button, el, head, icon, onChange, panel, state as stateMark } from "../dom.js";
import { KEPT, passphraseBox } from "../passphrase.js";
import { howto } from "./home.js";

export function open(app) {
  const status = panel("status");
  const note = el("p", { class: "note" }, KEPT);
  const say = (text, look = "") => {
    note.textContent = text;
    note.className = `note ${look}`;
  };
  const box = passphraseBox(say, () => save.click());

  const save = button("Save and link", () => {
    const passphrase = box.value();
    if (!passphrase) return;
    busy([save, test], "Linking…", async () => {
      try {
        await app.invoke("save_passphrase", { passphrase });
        box.input.value = "";
        say("Saved. Your devices reconnect on their own.", "good");
      } catch (error) {
        say(String(error), "danger");
      }
      await app.refresh();
    });
  }, "primary");
  const test = button("Test only", () => {
    const passphrase = box.value();
    if (!passphrase) return;
    busy([test, save], "Testing…", async () => {
      try {
        say(await app.invoke("test_passphrase", { passphrase }), "good");
      } catch (error) {
        say(String(error), "danger");
      }
    });
  });
  save.style.width = "180px";
  test.style.width = "140px";

  const draw = onChange(({ link, actions, saved }) => {
    const [tone, mark, word, title, text] = {
      linked: ["", "good", "LINKED", "Connected to the game", `${actions ?? 0} actions allowed. ${saved ? "Passphrase saved on this PC." : ""}`],
      waiting: ["", "nodata", "WAITING", "Waiting for the game", saved ? "Start Star Citizen. DoreenOS links on its own." : "No passphrase saved yet. Paste it below."],
      refused: ["danger", "danger", "REFUSED", "The game refused the passphrase", "It changed in the game, or it was copied only partly. Copy it again."],
    }[link];
    status.dataset.tone = tone;
    status.replaceChildren(status.firstElementChild, el("div", { class: "row" },
      el("span", { class: link === "waiting" ? "dim" : mark }, icon("game", 32)),
      el("div", { class: "grow" }, el("div", { class: `label ${link === "refused" ? "danger" : ""}` }, title), el("p", { class: "dim" }, text)),
      stateMark(mark, word)));
    box.input.setAttribute("aria-invalid", String(link === "refused"));
    box.input.placeholder = saved ? "Paste a new one to replace the saved one" : "Passphrase";
  });

  const where = panel("", el("h2", {}, "Where to find it"), howto([
    "In Star Citizen, open Options › Comms, FOIP, VR & Head Tracking.",
    "Check that telemetry is on, and copy the passphrase.",
    "Paste it above, then choose Save and link.",
    "Leave Local Services Access on Local Only. DoreenOS needs no more.",
  ]));
  where.dataset.tone = "off";

  return {
    node: el("div", { class: "page game" },
      head("Game link", "How DoreenOS reads the game on this PC.").node,
      status,
      panel("", el("h2", {}, "Passphrase"), box.node, note, el("div", { class: "actions" }, save, test)),
      where),
    update: (state) => draw(state.game),
  };
}
