// Pairing from the tablet side: is this device paired, and send a typed code to the PC.

/** What the PC says about this device. "offline" means the PC didn't answer at all. */
export type PairingState = "paired" | "unpaired" | "offline";

/** The outcome of sending a code, one case per answer the PC can give. */
export type PairResult =
  | { ok: true }
  | { ok: false; reason: "wrong"; left: number }
  | { ok: false; reason: "locked"; for_secs: number }
  | { ok: false; reason: "expired" }
  | { ok: false; reason: "no_code" }
  | { ok: false; reason: "full" }
  | { ok: false; reason: "unreachable" };

/**
 * Asks the PC whether our cookie belongs to a paired device.
 * `/view` needs a paired device, so 200 means yes and 401 means no.
 * The browser sends the HttpOnly cookie by itself; this code never sees the token.
 */
export async function checkPairing(): Promise<PairingState> {
  try {
    const response = await fetch("/view", { cache: "no-store" });
    if (response.ok) return "paired";
    if (response.status === 401) return "unpaired";
    return "offline";
  } catch {
    return "offline"; // network error: PC off, wrong Wi-Fi, DoreenOS not running
  }
}

/** Sends the code. On success the PC answers with the device cookie, which the browser keeps. */
export async function pair(code: string, name: string): Promise<PairResult> {
  let response: Response;
  try {
    response = await fetch("/pair", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ code, name }),
    });
  } catch {
    return { ok: false, reason: "unreachable" };
  }
  if (response.status === 204) return { ok: true };
  // Every refusal from DoreenOS carries {"reason": ...} plus that reason's own fields.
  // Anything else (a plain-text or HTML error, a proxy page) counts as not reaching the PC,
  // so the screen never hangs on "Pairing…".
  try {
    const body = (await response.json()) as { reason?: unknown };
    if (typeof body.reason === "string" && KNOWN_REASONS.includes(body.reason)) {
      return { ok: false, ...body } as PairResult;
    }
  } catch {
    // not JSON: fall through
  }
  return { ok: false, reason: "unreachable" };
}

/** The refusal reasons the PC sends; "unreachable" is ours, never the PC's. */
const KNOWN_REASONS: string[] = ["wrong", "locked", "expired", "no_code", "full"];

/** Whether the PC accepts a code right now (GET /pair/status). Mirrors PairingStatus in Rust. */
export type PairState =
  | { state: "open"; expires_in_secs: number }
  | { state: "locked"; for_secs: number }
  | { state: "closed" };

/** The PC's name plus its pairing state. */
export type PairStatus = PairState & { pc_name: string };

/**
 * Asks the PC which PC it is and whether a code can be typed now. Needs no cookie.
 * `null` means the PC didn't answer (or answered something we don't understand).
 */
export async function pairStatus(): Promise<PairStatus | null> {
  try {
    const response = await fetch("/pair/status", { cache: "no-store" });
    if (!response.ok) return null;
    return (await response.json()) as PairStatus;
  } catch {
    return null;
  }
}

/** The name this device gives the PC when it pairs. You can tell devices apart on the PC by it. */
export function guessDeviceName(): string {
  const ua = navigator.userAgent;
  if (/iPad/.test(ua)) return "iPad";
  if (/iPhone/.test(ua)) return "iPhone";
  if (/Android/.test(ua)) return /Mobile/.test(ua) ? "Android phone" : "Android device";
  return "Browser";
}
