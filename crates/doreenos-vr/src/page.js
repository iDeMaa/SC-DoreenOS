// Runs in the DoreenOS page, only on the VR panel, before the page's own scripts.
(() => {
  if (window.top !== window) return;

  // To spare the game: no shaking background lines and no wipe between pages. Everything else
  // moves as on any device. The page stops its lines by itself when the battery is low, and
  // changes pages at once in a browser without view transitions.
  Navigator.prototype.getBattery = async () => Object.assign(new EventTarget(), { level: 0 });
  document.startViewTransition = undefined;

  const tell = (text) => window.chrome?.webview?.postMessage(text);
  const name = (target) => {
    const it = target?.closest?.("[data-item], [data-hold], [data-check], button, [role=button]");
    if (!it) return "nothing";
    const { item, hold, check } = it.dataset;
    return item ?? hold ?? check ?? it.textContent.trim().replace(/\s+/g, " ").slice(0, 30);
  };
  for (const type of ["pointerdown", "pointerup", "pointercancel", "click"]) {
    const report = (e) => tell(`${type} ${Math.round(e.clientX)},${Math.round(e.clientY)} on ${name(e.target)}`);
    window.addEventListener(type, report, { capture: true, passive: true });
  }
  window.addEventListener("scrollend", () => tell("scrolled"), { capture: true, passive: true });

  // The second way to touch: the events a finger causes, made here. Nothing outside the page is
  // involved, so this can never take the keyboard or the mouse from the game.
  const SLOP = 12;
  let finger;
  const send = (type, on, x, y, pressed) =>
    on.dispatchEvent(
      new PointerEvent(type, {
        bubbles: true, cancelable: true, composed: true, view: window,
        pointerId: 77, pointerType: "touch", isPrimary: true, width: 20, height: 20,
        clientX: x, clientY: y, button: type === "pointermove" ? -1 : 0,
        buttons: pressed ? 1 : 0, pressure: pressed ? 0.5 : 0,
      }),
    );
  const at = (x, y) => document.elementFromPoint(x, y) ?? document.documentElement;
  const scrollable = (from) => {
    for (let el = from; el instanceof Element; el = el.parentElement) {
      if (el.scrollHeight > el.clientHeight + 1 && /auto|scroll/.test(getComputedStyle(el).overflowY)) return el;
    }
  };
  // A redraw may have taken away what was touched.
  const touched = () => (finger.on.isConnected ? finger.on : document.documentElement);

  const touch = {
    down(x, y) {
      if (finger) touch.cancel();
      const on = at(x, y);
      finger = { on, x, y, lastY: y, moved: false, list: undefined };
      send("pointerdown", on, x, y, true);
    },
    move(x, y) {
      if (!finger) return;
      const [wide, tall] = [Math.abs(x - finger.x), Math.abs(y - finger.y)];
      if (!finger.moved && Math.max(wide, tall) > SLOP) {
        finger.moved = true;
        finger.list = tall > wide ? scrollable(finger.on) : undefined;
        // As in a browser: once it scrolls, the page has nothing more to do with the finger.
        if (finger.list) send("pointercancel", touched(), x, y, false);
      }
      if (finger.list) finger.list.scrollTop -= y - finger.lastY;
      else send("pointermove", touched(), x, y, true);
      finger.lastY = y;
    },
    up(x, y) {
      if (!finger) return;
      const { moved, list } = finger;
      if (!list) send("pointerup", touched(), x, y, false);
      finger = undefined;
      if (moved) return;
      const init = { bubbles: true, cancelable: true, composed: true, view: window, detail: 1, clientX: x, clientY: y };
      at(x, y).dispatchEvent(new MouseEvent("click", init));
    },
    cancel() {
      if (!finger) return;
      if (!finger.list) send("pointercancel", touched(), finger.x, finger.y, false);
      finger = undefined;
    },
    // Before a real touch is taken back: the page lets go of whatever it held.
    letGo() {
      send("pointercancel", document.documentElement, 0, 0, false);
    },
  };
  Object.defineProperty(window, "doreenosVr", { value: touch });
})();
