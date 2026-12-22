// The passphrase box with its Paste button, for the first start and the Game link page.

import { button, el } from "./dom.js";

/** `say(text, look)` shows a line under the box; `submit` runs on Enter. */
export function passphraseBox(say, submit) {
  const input = el("input", {
    type: "password", placeholder: "Passphrase", "aria-label": "Passphrase", autocomplete: "off", spellcheck: "false", maxlength: "128",
    onkeydown: (event) => {
      if (event.key === "Enter") submit();
    },
  });
  const paste = button("Paste", async () => {
    try {
      input.value = (await navigator.clipboard.readText()).trim();
    } catch {
      say("Paste didn't work. Click the box and press Ctrl+V.", "danger");
    }
    input.focus();
  });
  /** The typed text, or `undefined` after asking for it. */
  const value = () => {
    const text = input.value.trim();
    if (text) return text;
    say("Paste the passphrase from the game first.", "danger");
    input.focus();
    return undefined;
  };
  return { node: el("div", { class: "passphrase" }, input, paste), input, value };
}

export const KEPT = "It's kept in Windows Credential Manager, never in a file or a log.";
