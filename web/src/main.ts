import "./style.css";
import "./logbook.css";
import "./mining.css";
import "./takeover.css";
import { startLink, type LinkState } from "./link";
import { initAlerts, noteAlertLink } from "./alerts";
import { initHaptics } from "./haptics";
import { initLogbook, onLogbookReply } from "./logbook";
import { initMotion, showView } from "./motion";
import { checkPairing } from "./pairing";
import { initPicker, onViewForPicker } from "./picker";
import { applyPrefs, initSettings, onSettingsReply } from "./settings";
import { initPresses, onPressResult } from "./presses";
import type { PcSettings } from "./protocol";
import { initAtc, initPanelTaps, redrawPanels, renderView, startClock } from "./render";
import { initSetup, pairWithCode, showCodeScreen } from "./setup";
import { initSwipe, noteViewForSwipe, onViewForSwipe } from "./swipe";
import { initTakeover, noteViewForTakeover } from "./takeover";
import { keepScreenOn } from "./wakelock";
import { bootLink, noteLink, startBoot } from "./status";

const linkEl = document.querySelector<HTMLElement>("#link")!;

const LINK_LABELS: Record<LinkState, string> = {
  connecting: "CONNECTING",
  live: "LINK",
  lost: "NO LINK",
};

/** Shows the live view and connects to the PC. */
function startApp(): void {
  document.body.dataset.screen = "app";
  startBoot();
  const send = startLink({
    onView(view) {
      noteViewForSwipe(view);
      noteViewForTakeover(view);
      showView(view);
    },
    onPressResult,
    onSettings: onSettingsReply,
    onLogbook: onLogbookReply,
    onLinkState(state) {
      linkEl.lastChild!.textContent = LINK_LABELS[state];
      document.body.dataset.link = state;
      noteLink(state);
      bootLink(state);
      noteAlertLink(state, redrawPanels);
      redrawPanels(); // the waiting screen says what it waits for
    },
    onUnpaired() {
      showCodeScreen("This device was unpaired on the PC");
    },
  });
  initPresses(send, redrawPanels);
  initPicker(send);
  initSwipe(send);
  initSettings(send);
  initLogbook(send);
}

initMotion((view) => {
  renderView(view);
  onViewForPicker(view);
  onViewForSwipe(view);
});
applyPrefs();
fitScreen();
window.addEventListener("resize", fitScreen);

/** Pages are drawn for 1280x800. A smaller tablet or window shows the same layout scaled down,
 *  so nothing clips; phones (700 px wide or less) keep their own one-column layout. */
function fitScreen(): void {
  const scale = innerWidth > 700 ? Math.min(1, innerWidth / 1280, innerHeight / 800) : 1;
  document.documentElement.style.zoom = scale < 1 ? String(scale) : "";
}
initPanelTaps();
initAlerts();
initTakeover();
initHaptics();
initAtc();
startClock();

// The screen stays on the whole time DoreenOS is open, on every screen.
keepScreenOn();
initSetup(startApp);

// Offline start for the installed app (public/sw.js). Only in the built app: during
// `npm run dev` a cached copy would hide the changes you just made.
if (import.meta.env.PROD && "serviceWorker" in navigator) {
  navigator.serviceWorker.register("/sw.js").catch((error) => {
    console.warn("DoreenOS: offline start is unavailable", error);
  });
}

// The PC's QR opens /#pair=123456 (typed links use plain /#pair). Read the code, then drop the
// hash at once so the code never stays in the address bar or the browser history.
const qrCode = /^#pair=(\d{6})$/.exec(location.hash)?.[1];
if (location.hash.startsWith("#pair")) {
  history.replaceState(null, "", location.pathname);
}

function demoUpdate(arg: string | null): PcSettings["update"] {
  return !arg ? { state: "on" } : arg === "off" ? { state: "off" } : { state: "available", version: arg };
}

// Dev only: /?fixture=flight draws a saved page without a PC (see src/fixtures.ts).
const fixture = import.meta.env.DEV ? new URLSearchParams(location.search).get("fixture") : null;

if (fixture !== null) {
  const view = await (await import("./fixtures")).loadFixture(fixture);
  // &volatile=522 runs the volatile timer since 522 seconds.
  const carried = new URLSearchParams(location.search).get("volatile");
  if (view && carried) view.volatile = Date.now() - Number(carried) * 1000;
  document.body.dataset.screen = "app";
  document.body.dataset.link = fixture === "offline" ? "lost" : "live";
  initPicker(() => false);
  // A pretend PC for the Settings page.
  const demo = {
    log_days: 0,
    safe_return: 40,
    // &update=0.3.1 shows the update line, &update=off the text without checks.
    update: demoUpdate(new URLSearchParams(location.search).get("update")),
    // &edited=0 to 9 lists changed by the player.
    checklists: { edited: Number(new URLSearchParams(location.search).get("edited") ?? 1), total: 9 },
  };
  initSettings((msg) => {
    if (msg.type !== "settings") return false;
    const ask = msg.ask;
    if (ask.do === "set_log_days") demo.log_days = ask.days;
    if (ask.do === "set_safe_return") demo.safe_return = ask.percent;
    const text = ask.do === "read" ? "" : "SAVED";
    window.setTimeout(() => onSettingsReply(msg.seq, { ok: true, text, state: { ...demo } }), 50);
    return true;
  });
  // A pretend logbook; &sessions=1000 makes a long one, 0 an empty one.
  const { demoLogbook } = await import("./fixtures/logbook");
  const answer = demoLogbook(new URLSearchParams(location.search).get("sessions"));
  initLogbook((msg) => {
    if (msg.type === "logbook") window.setTimeout(() => onLogbookReply(msg.seq, answer(msg.ask)), 20);
    return true;
  });
  if (fixture === "boot") {
    startBoot();
    bootLink("live");
  } else if (fixture === "offline" || fixture === "not_in_game") {
    const flight = await (await import("./fixtures")).loadFixture("landed_shutdown");
    if (flight) renderView({ ...flight, contract: { title: "Covalex delivery", objective: "next Seraphim Station", done: 1, total: 3, ends_at_unix_ms: Date.now() + 1_900_000 } });
    if (fixture === "not_in_game" && flight) renderView({ ...flight, rev: 2, page: "not_in_game", auto: "not_in_game", panels: [] });
    else redrawPanels();
  } else if (view) {
    renderView(view);
    onViewForPicker(view);
  }
} else {
  const pairing = await checkPairing();
  if (qrCode && pairing !== "paired") {
    // Scanned the QR: fill the code in and pair straight away. Offline ends on "Can't reach the PC".
    pairWithCode(qrCode);
  } else if (pairing === "unpaired") {
    showCodeScreen();
  } else {
    // Paired (a QR code is then ignored, so it isn't spent), or offline: the link keeps retrying
    // and finds out when the PC is back.
    startApp();
  }
}
