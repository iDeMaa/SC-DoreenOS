// Keeps the tablet's screen on while DoreenOS is open (Screen Wake Lock API).
// The browser drops the lock whenever the page is hidden (other app, screen locked),
// so it is asked for again each time the page comes back.

let lock: WakeLockSentinel | null = null;
let asking = false;

/** True while the screen is being kept on. */
function screenKeptOn(): boolean {
  return lock !== null && !lock.released;
}

async function request(): Promise<void> {
  if (asking || screenKeptOn() || document.visibilityState !== "visible") return;
  asking = true;
  try {
    lock = await navigator.wakeLock.request("screen");
    lock.addEventListener("release", () => {
      lock = null;
    });
  } catch {
    // Refused, for example before the first tap on some browsers, or in battery saver.
    // The next tap tries again (see keepScreenOn).
  } finally {
    asking = false;
  }
}

/** Keeps the screen on from now until the page is closed. Call once at start-up. */
export function keepScreenOn(): void {
  if (!("wakeLock" in navigator)) return; // older browser: the screen follows its normal timeout
  void request();
  document.addEventListener("visibilitychange", () => void request());
  // Some browsers only allow the lock after the user has touched the page.
  document.addEventListener("pointerdown", () => void request(), { passive: true });
}
