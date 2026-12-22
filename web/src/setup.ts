// The setup screens a device sees before it's paired: enter the code, a problem, paired.
// Which screen shows is <body data-screen="...">; style.css hides the others.

import { guessDeviceName, pair, pairStatus, type PairResult, type PairStatus } from "./pairing";

/** The setup screens. "app" (the live view) is handled in main.ts. */
export type SetupScreen = "code" | "problem" | "paired";

/** How a line under the code boxes is coloured. */
type Tone = "warning" | "danger";

const CODE_LENGTH = 6;
/** How long a wrong code stays on screen (red, shaking) before the boxes empty. */
const WRONG_SHOWN_MS = 700;
/** How often the code screen asks the PC for its pairing state. */
const STATUS_POLL_MS = 5000;
/** The countdown turns amber when this little time is left. */
const CODE_LOW_SECS = 30;

const $ = <T extends HTMLElement>(selector: string) => document.querySelector<T>(selector)!;
const status = $("#setup-status");
const boxes = $("#code-boxes");
const digitEls = [...boxes.querySelectorAll<HTMLElement>(".digit")];
const codeMsg = $("#code-msg");
const codeTimer = $("#code-timer");
const pcNameEls = [...document.querySelectorAll<HTMLElement>(".pc-name")];
const keypad = $("#keypad");
const pairButton = $<HTMLButtonElement>("#pair-button");
const problemTitle = $("#problem-title");
const problemText = $("#problem-text");
const retryButton = $<HTMLButtonElement>("#retry-button");
const pairedText = $("#paired-text");
const installTip = $("#install-tip");
const openButton = $<HTMLButtonElement>("#open-button");

let digits = "";
/** True while a code is on its way to the PC, or a wrong code is still showing. */
let busy = false;
let lockTimer: number | undefined;
/** What OPEN DOREENOS does. main.ts sets it. */
let openApp: () => void = () => {};
/** Asks the PC for its pairing state every few seconds while the code screen shows. */
let pollTimer: number | undefined;
/** Ticks the code countdown once a second. */
let countdownTimer: number | undefined;
/** The PC's name from /pair/status, empty until it has answered once. */
let pcName = "";
/** True once this screen has seen an active code, so a later "closed" reads as expired. */
let sawCode = false;

function show(screen: SetupScreen): void {
  document.body.dataset.screen = screen;
  status.textContent = screen === "paired" ? "PAIRED" : "PAIR THIS DEVICE";
  if (screen === "code") startPolling();
  else stopPolling();
}

/** "DESKTOP-4F2K9" wherever the screens name the PC. Text only, never HTML. */
function setPcName(name: string): void {
  pcName = name.trim();
  for (const el of pcNameEls) el.textContent = pcName || "your PC";
}

function setTimerLine(text: string, tone: Tone | "" = ""): void {
  codeTimer.textContent = text;
  codeTimer.dataset.tone = tone;
}

/** 241 becomes "4:01". */
function minutes(secs: number): string {
  return `${Math.floor(secs / 60)}:${String(secs % 60).padStart(2, "0")}`;
}

/** Shows what the PC said: a countdown, "no code yet", or the locked screen. */
function applyStatus(result: PairStatus | null): void {
  window.clearInterval(countdownTimer);
  if (!result) {
    setTimerLine(""); // PC not answering: say nothing until it does, PAIR still reports it
    return;
  }
  setPcName(result.pc_name);
  switch (result.state) {
    case "open": {
      sawCode = true;
      const ends = Date.now() + result.expires_in_secs * 1000;
      const tick = () => {
        const left = Math.max(0, Math.ceil((ends - Date.now()) / 1000));
        if (left > 0) {
          setTimerLine(`Code valid · ${minutes(left)}`, left <= CODE_LOW_SECS ? "warning" : "");
        } else {
          setTimerLine("Code expired · tap New code on PC", "warning");
          window.clearInterval(countdownTimer);
        }
      };
      tick();
      countdownTimer = window.setInterval(tick, 1000);
      break;
    }
    case "closed":
      // The PC says "closed" both before a code exists and after one ran out.
      if (sawCode) setTimerLine("Code expired · tap New code on PC", "warning");
      else setTimerLine("No code yet · start pairing on PC");
      break;
    case "locked":
      if (!busy) showProblem({ ok: false, reason: "locked", for_secs: result.for_secs });
      break;
  }
}

async function refreshStatus(): Promise<void> {
  const result = await pairStatus();
  // The user may have left the code screen while the request was on its way.
  if (document.body.dataset.screen === "code") {
    applyStatus(result);
  } else {
    stopPolling(); // main.ts switched to the live view without going through show()
    if (result) setPcName(result.pc_name);
  }
}

function startPolling(): void {
  if (pollTimer !== undefined) return;
  void refreshStatus();
  pollTimer = window.setInterval(() => void refreshStatus(), STATUS_POLL_MS);
}

function stopPolling(): void {
  window.clearInterval(pollTimer);
  window.clearInterval(countdownTimer);
  pollTimer = undefined;
}

/** Draws the six boxes: filled ones, the one you type into next, and empty ones. */
function renderDigits(): void {
  digitEls.forEach((el, i) => {
    el.textContent = digits[i] ?? "";
    el.classList.toggle("filled", i < digits.length);
    el.classList.toggle("active", i === digits.length);
  });
  boxes.setAttribute("aria-label", `Code, ${digits.length} of ${CODE_LENGTH} digits`);
  pairButton.disabled = busy || digits.length < CODE_LENGTH;
}

function setCodeMessage(text: string, tone: Tone = "warning"): void {
  codeMsg.textContent = text;
  codeMsg.dataset.tone = tone;
}

function press(key: string): void {
  if (busy) return;
  if (key === "del") {
    digits = digits.slice(0, -1);
  } else if (key === "clear") {
    digits = "";
  } else if (/^[0-9]$/.test(key) && digits.length < CODE_LENGTH) {
    digits += key;
  }
  if (digits.length > 0) setCodeMessage(""); // typing again clears an old message
  renderDigits();
}

/** Shows the enter-code screen, empty, with an optional line under the boxes. */
export function showCodeScreen(message = "", tone: Tone = "warning"): void {
  window.clearInterval(lockTimer);
  digits = "";
  busy = false;
  boxes.classList.remove("wrong");
  setCodeMessage(message, tone);
  renderDigits();
  show("code");
}

/** Pairs with a code from the PC's QR: fills the six boxes and presses PAIR. */
export function pairWithCode(code: string): void {
  showCodeScreen();
  digits = code.slice(0, CODE_LENGTH);
  renderDigits();
  void submit();
}

/** The problem screen's words for each reason pairing can stop. */
function showProblem(result: Exclude<PairResult, { ok: true } | { reason: "wrong" }>): void {
  window.clearInterval(lockTimer);
  retryButton.disabled = false;
  switch (result.reason) {
    case "expired":
      problemTitle.textContent = "Code expired";
      problemText.textContent =
        "Codes last 5 minutes. On the PC, tap NEW CODE, then enter the new code here.";
      break;
    case "no_code":
      problemTitle.textContent = "No active code";
      problemText.textContent =
        "On the PC, open the tray menu and choose Pair new device, then enter the code it shows.";
      break;
    case "full":
      problemTitle.textContent = "Too many devices";
      problemText.textContent =
        "This PC already has 10 paired devices. On the PC, open the tray menu, choose Paired devices and forget one, then try again.";
      break;
    case "unreachable":
      problemTitle.textContent = "Can't reach the PC";
      problemText.textContent =
        "Check that DoreenOS is running on the PC and that this device is on the same Wi-Fi.";
      break;
    case "locked": {
      problemTitle.textContent = "Too many tries";
      // Count down to the moment the PC accepts codes again; TRY AGAIN waits for it.
      const ends = Date.now() + result.for_secs * 1000;
      const tick = () => {
        const left = Math.max(0, Math.ceil((ends - Date.now()) / 1000));
        problemText.textContent =
          left > 0
            ? `Pairing is paused after 5 wrong codes. Try again in ${left} s.`
            : "Pairing is open again. Check the code on the PC and try again.";
        retryButton.disabled = left > 0;
        if (left === 0) window.clearInterval(lockTimer);
      };
      tick();
      lockTimer = window.setInterval(tick, 1000);
      break;
    }
  }
  show("problem");
}

/** "Android phone" becomes "phone", for the sentence on the paired screen; anything else is a "device". */
function deviceKind(): string {
  const name = guessDeviceName().toLowerCase();
  if (name.includes("phone")) return "phone";
  return "device";
}

function showPaired(): void {
  pairedText.textContent = `This ${deviceKind()} is now a DoreenOS screen for ${pcName || "this PC"}.`;
  // Already running as an installed app: the tip has nothing left to say.
  const installed = window.matchMedia("(display-mode: fullscreen), (display-mode: standalone)").matches;
  installTip.hidden = installed;
  show("paired");
}

async function submit(): Promise<void> {
  if (busy || digits.length < CODE_LENGTH) return;
  busy = true;
  renderDigits(); // disables PAIR while the request runs, so a double tap can't spend two tries
  setCodeMessage("Pairing…");
  const result = await pair(digits, guessDeviceName());

  if (result.ok) {
    busy = false;
    setCodeMessage("");
    showPaired();
  } else if (result.reason === "wrong") {
    const tries = result.left === 1 ? "1 try left" : `${result.left} tries left`;
    setCodeMessage(`Wrong code · ${tries}`, "danger");
    boxes.classList.add("wrong");
    window.setTimeout(() => {
      boxes.classList.remove("wrong");
      digits = "";
      busy = false;
      renderDigits();
    }, WRONG_SHOWN_MS);
  } else {
    busy = false;
    showProblem(result);
  }
}

/** Wires up the buttons and the keyboard. `open` runs when the user taps OPEN DOREENOS. */
export function initSetup(open: () => void): void {
  openApp = open;

  keypad.addEventListener("click", (event) => {
    const key = (event.target as HTMLElement).closest<HTMLButtonElement>("button")?.dataset.key;
    if (key) press(key);
  });
  pairButton.addEventListener("click", () => void submit());
  retryButton.addEventListener("click", () => showCodeScreen());
  openButton.addEventListener("click", () => openApp());

  // A hardware or on-screen keyboard works too: digits, Backspace, Escape, Enter.
  document.addEventListener("keydown", (event) => {
    if (document.body.dataset.screen !== "code") return;
    if (/^[0-9]$/.test(event.key)) press(event.key);
    else if (event.key === "Backspace") press("del");
    else if (event.key === "Escape") press("clear");
    else if (event.key === "Enter") void submit();
  });

  renderDigits();
}
