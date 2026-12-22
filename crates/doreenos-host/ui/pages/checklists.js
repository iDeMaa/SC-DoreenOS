// Checklists: add, reword, delete, move and hide steps. Every change is saved at once and shows
// on every device. What is allowed is decided on the PC (doreenos-core's checklists.rs); the
// limits here only keep you from starting something it would refuse.

import { button, el, head, mark, onChange, panel, state as stateMark } from "../dom.js";

/** The most characters in a step, and the most steps a list shows. As in checklists.rs. */
const MAX_CHARS = 32;
const MAX_SHOWN = 12;
/** How long Reset waits for its second click. */
const ARMED_MS = 3000;
/** How long Undo stays after a delete. */
const UNDO_MS = 10000;
/** How far the mouse goes before a press on a step becomes a move. */
const DRAG_PX = 4;
/** Closer than this to the top or bottom of the steps, a moved step scrolls them. */
const SCROLL_EDGE_PX = 24;

// The names devices use for the pages, where they differ from the id.
const PAGE_NAMES = { on_foot: "ON FOOT" };
const pageName = (page) => PAGE_NAMES[page] ?? page.toUpperCase();

/** The words as they are saved: on one line, without spare spaces. */
const clean = (text) => text.trim().replace(/\s+/g, " ");
const length = (text) => [...clean(text)].length;
const twoDigits = (n) => String(n).padStart(2, "0");
const shownSteps = (list) => list.steps.filter((step) => !step.hidden).length;

/** "SAVED · 21:47", or the day when that wasn't today. */
function savedText(at) {
  const time = new Date(at);
  const today = time.toDateString() === new Date().toDateString();
  return `SAVED · ${today
    ? time.toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" })
    : time.toLocaleDateString("en-GB", { day: "numeric", month: "short" }).toUpperCase()}`;
}

let selected; // the id of the open list; stays while you visit other pages

export function open(app) {
  const saved = el("div", { class: "saved" });
  const damaged = panel("damaged", mark("warning"),
    el("p", { class: "grow" }, "Checklist file damaged: the originals are in use. The old file is kept."),
    button("OK", async () => tell(await change("dismiss_damaged_checklists")), "small"));
  damaged.dataset.tone = "warning";
  damaged.hidden = true;
  const lists = panel("lists");
  const title = el("h2", { class: "title grow cut" });
  const count = el("span", { class: "mono-s" });
  const shownOn = el("span", { class: "mono-xs" });
  const steps = el("div", { class: "steps scroll" });
  const footer = el("div", { class: "footer" });
  const editor = panel("editor",
    el("div", { class: "editor-head" }, title, count),
    el("div", { class: "legend" },
      el("i", { class: "box" }), el("span", { class: "mono-xs" }, "YOU TICK"),
      mark("good"), el("span", { class: "mono-xs" }, "THE GAME TICKS"),
      shownOn),
    steps, footer);
  editor.dataset.tone = "active";
  const node = el("div", { class: "page checklists" },
    head("Checklists", "Changes show on every device at once.", saved).node,
    damaged, el("div", { class: "columns" }, lists, editor));

  let page; // the newest ChecklistsPage from the PC
  let list; // the open list in it
  let typing; // the open field: { step (none for a new one), text, problem }
  let notice; // the bar in the footer: { text, problem, label, press }
  let armed = false; // Reset waits for its second click
  let drag; // the step being moved
  let stale = false; // something newer arrived during a move
  let changes = 0; // counts changes, so an answer from before one is dropped
  let noticeTimer;
  let armedTimer;

  // ---- Talking to the PC ----

  /** Asks for the lists. Runs every second, because the file can also be changed by hand. */
  async function load() {
    const before = changes;
    try {
      const newest = await app.invoke("checklists");
      if (before === changes) take(newest);
    } catch (error) {
      if (!page) steps.replaceChildren(el("p", { class: "empty" }, String(error)));
    }
  }

  /** Runs a command that changes the lists. Gives the error's text, or nothing when it worked. */
  async function change(command, details) {
    changes += 1;
    const mine = changes;
    try {
      const newest = await app.invoke(command, details);
      if (mine === changes) take(newest);
      return undefined;
    } catch (error) {
      return String(error);
    }
  }

  const edit = (what, details = {}) => change("edit_checklist", { edit: { do: what, list: list.id, ...details } });

  /** Like `edit`, for changes without a field of their own to show an error in. */
  async function press(what, details) {
    setNotice(undefined);
    tell(await edit(what, details));
  }

  /** Shows a problem in the footer, if there is one. */
  function tell(problem) {
    if (problem) setNotice({ text: problem, problem: true, label: "OK", press: () => setNotice(undefined) });
  }

  // ---- Drawing ----

  const take = onChange((newest) => {
    page = newest;
    if (drag) stale = true;
    else draw();
  });

  function draw() {
    stale = false;
    list = page.lists.find((one) => one.id === selected) ?? page.lists[0];
    if (!list) {
      steps.replaceChildren(el("p", { class: "empty" }, "There are no checklists to change."));
      return;
    }
    selected = list.id;
    if (typing?.step && !list.steps.some((step) => step.id === typing.step)) typing = undefined;

    keepFocus(() => {
      saved.replaceChildren(...(page.damaged
        ? [stateMark("warning", "ORIGINALS IN USE")]
        : page.saved_at ? [stateMark("good", savedText(page.saved_at))] : []));
      damaged.hidden = !page.damaged;
      lists.replaceChildren(lists.firstChild, ...page.lists.map(listEntry));
      const shown = shownSteps(list);
      title.textContent = list.title;
      count.textContent = `${shown} / ${MAX_SHOWN}`;
      count.classList.toggle("warning", shown >= MAX_SHOWN);
      shownOn.textContent = `SHOWN ON ${pageName(list.page)}`;
      let number = 0;
      steps.replaceChildren(...list.steps.map((step) => {
        if (!step.hidden) number += 1;
        return step.id === typing?.step ? field() : row(step, number, shown);
      }));
      if (typing && !typing.step) steps.append(field());
      drawFooter();
    });
  }

  /** Runs `redraw`, then puts the scroll position, keyboard focus and text cursor back. */
  function keepFocus(redraw) {
    const active = node.contains(document.activeElement) ? document.activeElement : undefined;
    const key = active?.dataset.key;
    const cursor = active?.matches("input") ? [active.selectionStart, active.selectionEnd] : undefined;
    const top = steps.scrollTop;
    redraw();
    steps.scrollTop = top;
    if (key) focus(key, cursor);
  }

  /** Focuses the element with this key. `cursor`: where the text cursor or selection goes. */
  function focus(key, cursor) {
    const target = node.querySelector(`[data-key="${CSS.escape(key)}"]`);
    target?.focus({ preventScroll: true });
    if (cursor) target?.setSelectionRange(...cursor);
    target?.closest(".step, .field")?.scrollIntoView({ block: "nearest" });
  }

  /** Names an element, so `focus` finds it again after a redraw. */
  function keyed(key, element) {
    element.dataset.key = key;
    return element;
  }

  function listEntry(one) {
    const shown = shownSteps(one);
    const facts = `${shown} ${shown === 1 ? "STEP" : "STEPS"}${one.edited ? " · EDITED" : ""}`;
    const entry = keyed(`list ${one.id}`, el("button", { type: "button", onclick: () => openList(one.id) },
      el("span", { class: "label-s cut" }, one.title),
      el("span", { class: `mono-xs ${one.edited ? "edited" : ""}` }, facts)));
    if (one.id === list.id) entry.setAttribute("aria-current", "true");
    return entry;
  }

  function openList(id) {
    if (id === list.id) return;
    selected = id;
    typing = undefined;
    steps.scrollTop = 0;
    draw();
    setNotice(undefined);
  }

  function row(step, number, shown) {
    const yours = step.ticked_by === "you";
    const grip = keyed(`grip ${step.id}`, el("button", {
      type: "button", class: "grip", "aria-label": `Move ${step.text}`, title: "Drag, or press Alt and an arrow key",
    }));
    let action;
    if (step.hidden) {
      action = button("Show", () => press("set_hidden", { step: step.id, hidden: false }), "small");
      action.disabled = shown >= MAX_SHOWN;
    } else if (yours) {
      action = button("Edit", () => startTyping(step), "small");
    } else {
      action = button("Hide", () => press("set_hidden", { step: step.id, hidden: true }), "small");
      action.disabled = shown === 1;
    }
    const line = el("div", {
      class: `step ${step.hidden ? "off" : ""}`,
      onpointerdown: (event) => pickUp(event, step, line),
      onkeydown: (event) => moveByKey(event, step),
    },
      grip,
      el("span", { class: "mono-xs number" }, step.hidden ? "–" : twoDigits(number)),
      step.hidden ? mark("off") : yours ? el("i", { class: "box" }) : mark("good"),
      el("span", { class: "grow cut" }, step.text),
      step.hidden ? el("span", { class: "mono-xs" }, "HIDDEN") : null,
      keyed(`action ${step.id}`, action));
    return line;
  }

  // ---- Adding, rewording and deleting ----

  /** Opens the field for `step`, or for a new one. */
  function startTyping(step) {
    typing = { step: step?.id, text: step?.text ?? "" };
    setNotice(undefined);
    draw();
    focus("field", [typing.text.length, typing.text.length]);
  }

  /** Closes the field and goes back to the button that opened it. */
  function stopTyping() {
    const back = typing?.step ? `action ${typing.step}` : "add";
    typing = undefined;
    draw();
    focus(back);
  }

  function field() {
    const mine = typing;
    const adding = !mine.step;
    const step = list.steps.find((one) => one.id === mine.step);
    const last = !adding && !step.hidden && shownSteps(list) === 1;
    const counter = el("span", { class: "mono-xs" });
    const hint = el("span", { class: "dim grow cut" });
    const save = keyed("save", button(adding ? "Add" : "Save", () => submit(), "primary"));
    const show = () => {
      const used = length(mine.text);
      counter.textContent = `${used} / ${MAX_CHARS}`;
      counter.classList.toggle("danger", used > MAX_CHARS);
      save.disabled = used === 0 || used > MAX_CHARS;
      hint.textContent = mine.problem ?? (adding ? "Enter adds it" : last ? "Last step stays" : "Esc cancels");
      hint.classList.toggle("danger", Boolean(mine.problem));
    };
    const submit = async () => {
      if (save.disabled) return;
      if (clean(mine.text) === step?.text) {
        stopTyping();
        return;
      }
      const from = list.id;
      save.disabled = true;
      typing = undefined; // so the answer is drawn with the field closed
      const problem = await (adding
        ? edit("add", { text: mine.text })
        : edit("reword", { step: mine.step, text: mine.text }));
      if (list.id !== from) {
        tell(problem);
        return;
      }
      if (problem) {
        typing = { ...mine, problem };
        draw();
        focus("field");
      } else {
        draw();
        focus(adding ? "add" : `action ${mine.step}`);
      }
    };
    const input = keyed("field", el("input", {
      type: "text", value: mine.text, spellcheck: "false", autocomplete: "off",
      "aria-label": adding ? "New step" : "Words of the step",
      oninput: () => {
        mine.text = input.value;
        mine.problem = undefined;
        show();
      },
      onkeydown: (event) => {
        if (event.isComposing) return;
        if (event.key === "Enter") {
          event.preventDefault(); // or it also presses the button that gets the focus next
          submit();
        }
        if (event.key === "Escape") stopTyping();
      },
    }));
    const remove = adding ? null : keyed("delete", button("Delete", () => deleteStep(step), "armed"));
    if (remove) remove.disabled = last;
    show();
    return el("div", { class: "field" },
      el("div", { class: "words" }, input, counter),
      el("div", { class: "row" }, save, keyed("cancel", button("Cancel", stopTyping)), hint, remove));
  }

  async function deleteStep(step) {
    const from = list.id;
    const place = list.steps.indexOf(step);
    const problem = await edit("delete", { step: step.id });
    if (problem || list.id !== from) {
      tell(problem);
      return;
    }
    setNotice({
      text: `“${step.text}” deleted`,
      label: "Undo",
      press: async () => {
        await press("restore", { step: step.id, text: step.text, to: place });
        focus(`action ${step.id}`);
      },
    });
    focus("notice");
    noticeTimer = setTimeout(() => setNotice(undefined), UNDO_MS);
  }

  // ---- The footer: add and reset, or a notice ----

  function setNotice(next) {
    clearTimeout(noticeTimer);
    disarm();
    notice = next;
    keepFocus(drawFooter);
  }

  function disarm() {
    clearTimeout(armedTimer);
    armed = false;
  }

  function drawFooter() {
    if (notice) {
      footer.replaceChildren(el("div", { class: `notice ${notice.problem ? "danger" : ""}`, role: "status" },
        el("span", { class: "grow cut" }, notice.text),
        keyed("notice", button(notice.label, notice.press, "primary"))));
      return;
    }
    const full = shownSteps(list) >= MAX_SHOWN;
    const add = keyed("add", button(full ? `${MAX_SHOWN} steps is the most` : "Add a step", () => startTyping(), "primary"));
    add.disabled = full || Boolean(typing && !typing.step);
    const reset = keyed("reset", button(armed ? "Click again to reset" : "Reset to original", pressReset, armed ? "armed" : ""));
    reset.disabled = !list.edited;
    footer.replaceChildren(add, reset);
  }

  function pressReset() {
    if (armed) {
      typing = undefined;
      press("reset");
      return;
    }
    armed = true;
    armedTimer = setTimeout(() => {
      disarm();
      keepFocus(drawFooter);
    }, ARMED_MS);
    keepFocus(drawFooter);
  }

  // ---- Moving ----

  function moveByKey(event, step) {
    const by = { ArrowUp: -1, ArrowDown: 1 }[event.key];
    if (!event.altKey || !by) return;
    event.preventDefault();
    const to = list.steps.indexOf(step) + by;
    if (to >= 0 && to < list.steps.length) press("move", { step: step.id, to });
  }

  const LISTENERS = [
    ["pointermove", dragged], ["pointerup", drop], ["pointercancel", cancelDrag], ["blur", cancelDrag], ["keydown", dragKey],
  ];

  /** A press on a step. It becomes a move once the mouse has gone a little way. */
  function pickUp(event, step, line) {
    if (event.button !== 0 || drag || event.target.closest(".btn")) return;
    drag = { step, line, pointer: event.pointerId, startY: event.clientY, y: event.clientY };
    for (const [name, listener] of LISTENERS) window.addEventListener(name, listener);
  }

  function dragged(event) {
    if (event.pointerId !== drag.pointer) return;
    drag.y = event.clientY;
    if (!drag.copy) {
      if (Math.abs(drag.y - drag.startY) < DRAG_PX) return;
      lift();
    }
    follow();
  }

  /** Makes a copy that follows the mouse. The step itself becomes the gap it will drop into. */
  function lift() {
    steps.setPointerCapture(drag.pointer);
    drag.grabbed = drag.startY - drag.line.getBoundingClientRect().top;
    drag.copy = drag.line.cloneNode(true);
    drag.copy.classList.add("lifted");
    drag.copy.querySelector(".btn").replaceWith(el("span", { class: "mono-xs" }, "MOVING"));
    drag.line.classList.add("gap");
    editor.append(drag.copy);
    drag.scroll = setInterval(scrollAtEdge, 16);
  }

  /** Puts the copy at the mouse, and the gap where the step would land. */
  function follow() {
    const { line, copy } = drag;
    const area = steps.getBoundingClientRect();
    // One pixel of room, so it can go past the middle of the first and the last step.
    const top = Math.min(Math.max(drag.y - drag.grabbed, area.top - 1), area.bottom - line.offsetHeight + 1);
    copy.style.top = `${top - editor.getBoundingClientRect().top}px`;
    const middle = top + line.offsetHeight / 2;
    // The first one below the copy. The field for a new step always stays last.
    const below = [...steps.children].find((one) => {
      if (one === line) return false;
      const box = one.getBoundingClientRect();
      return isNewField(one) || middle < box.top + box.height / 2;
    }) ?? null;
    if (line.nextElementSibling !== below) steps.insertBefore(line, below);
    renumber();
  }

  const isNewField = (one) => one.classList.contains("field") && !typing?.step;

  function renumber() {
    let number = 0;
    for (const one of steps.children) {
      if (one.classList.contains("off") || isNewField(one)) continue;
      number += 1; // a step that is being reworded shows none, but counts
      for (const place of [one, one === drag.line ? drag.copy : undefined]) {
        const text = place?.querySelector(".number");
        if (text) text.textContent = twoDigits(number);
      }
    }
  }

  function scrollAtEdge() {
    const area = steps.getBoundingClientRect();
    const before = steps.scrollTop;
    if (drag.y < area.top + SCROLL_EDGE_PX) steps.scrollTop -= 4;
    if (drag.y > area.bottom - SCROLL_EDGE_PX) steps.scrollTop += 4;
    if (steps.scrollTop !== before) follow();
  }

  /** Forgets the move and gives what it was. */
  function endDrag() {
    const ended = drag;
    drag = undefined;
    clearInterval(ended.scroll);
    ended.copy?.remove();
    for (const [name, listener] of LISTENERS) window.removeEventListener(name, listener);
    return ended;
  }

  async function drop(event) {
    if (event.pointerId !== drag.pointer) return;
    const { step, line, copy } = endDrag();
    if (copy) {
      const to = [...steps.children].indexOf(line);
      line.classList.remove("gap"); // it stays here until the PC answers
      if (to !== list.steps.indexOf(step)) await press("move", { step: step.id, to });
    }
    if ((copy || stale) && !drag) draw();
  }

  function cancelDrag() {
    if (endDrag().copy || stale) draw();
  }

  function dragKey(event) {
    if (event.key === "Escape") cancelDrag();
  }

  return {
    node,
    update: load,
    close() {
      if (drag) endDrag();
      clearTimeout(noticeTimer);
      clearTimeout(armedTimer);
    },
  };
}
