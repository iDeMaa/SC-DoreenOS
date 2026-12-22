import type { ClientMessage, LogbookReply, PressOutcome, ServerMessage, SettingsReply, View } from "./protocol";
import { checkPairing } from "./pairing";

/** What the header shows about the link to the PC. */
export type LinkState = "connecting" | "live" | "lost";

/** Callbacks the page passes in, like a listener interface in Java. */
export interface LinkEvents {
  onView(view: View): void;
  onLinkState(state: LinkState): void;
  /** The PC's answer to a press this device sent. */
  onPressResult(seq: number, outcome: PressOutcome): void;
  /** The PC's answer to a Settings ask. */
  onSettings(seq: number, reply: SettingsReply): void;
  /** The PC's answer to a Logbook ask. */
  onLogbook(seq: number, reply: LogbookReply): void;
  /** The PC doesn't know this device (forgotten, or paired with another PC). The link stops. */
  onUnpaired(): void;
}

/** No message for this long means the link is dead, even if the socket hasn't closed. */
const STALE_AFTER_MS = 5000;
/** Wait before each reconnect attempt; the last step repeats. */
const RETRY_STEPS_MS = [500, 1000, 2000, 5000];

/** Connects to the PC, keeps the connection alive and reconnects on its own.
 *  Returns a way to send a message: `false` when there's no open connection. */
/** RETRY NOW: skips the wait before the next reconnect. */
let kick: (() => void) | undefined;
export function retryNow(): void {
  kick?.();
}

export function startLink(events: LinkEvents): (msg: ClientMessage) => boolean {
  let attempt = 0;
  let open: WebSocket | undefined;
  let lastRev = -1;
  let staleTimer: number | undefined;

  const restartStaleTimer = (socket: WebSocket) => {
    window.clearTimeout(staleTimer);
    staleTimer = window.setTimeout(() => {
      events.onLinkState("lost");
      socket.close(); // onclose below schedules the reconnect
    }, STALE_AFTER_MS);
  };

  const connect = () => {
    events.onLinkState(attempt === 0 ? "connecting" : "lost");
    // Same host as the page, so this works on localhost and from the tablet.
    // A page on HTTPS may only open wss:// (the browser blocks ws:// as mixed content).
    const scheme = location.protocol === "https:" ? "wss" : "ws";
    const socket = new WebSocket(`${scheme}://${location.host}/ws`);

    socket.onopen = () => {
      open = socket;
      const hello: ClientMessage = { type: "hello", client: "device" };
      socket.send(JSON.stringify(hello));
      restartStaleTimer(socket);
    };

    socket.onmessage = (event) => {
      restartStaleTimer(socket);
      const msg = JSON.parse(event.data) as ServerMessage;
      switch (msg.type) {
        case "hello":
          attempt = 0;
          lastRev = -1; // a restarted PC counts revs from 0 again
          events.onLinkState("live");
          break;
        case "view":
          if (msg.rev !== lastRev) {
            lastRev = msg.rev;
            events.onView(msg);
          }
          break;
        case "heartbeat":
          break; // only keeps the stale timer happy
        case "press_result":
          events.onPressResult(msg.seq, msg.outcome);
          break;
        case "settings":
          events.onSettings(msg.seq, msg);
          break;
        case "logbook":
          events.onLogbook(msg.seq, msg.reply);
          break;
      }
    };

    socket.onclose = async () => {
      if (open === socket) open = undefined;
      window.clearTimeout(staleTimer);
      events.onLinkState("lost");
      // A browser can't see why a WebSocket was refused, so ask /view: 401 means "not paired".
      if ((await checkPairing()) === "unpaired") {
        events.onUnpaired();
        return; // no reconnect: the pairing screen takes over
      }
      const delay = RETRY_STEPS_MS[Math.min(attempt, RETRY_STEPS_MS.length - 1)];
      attempt += 1;
      const timer = window.setTimeout(connect, delay);
      kick = () => {
        kick = undefined;
        window.clearTimeout(timer);
        connect();
      };
    };
  };

  connect();

  return (msg) => {
    if (open?.readyState !== WebSocket.OPEN) return false;
    open.send(JSON.stringify(msg));
    return true;
  };
}
