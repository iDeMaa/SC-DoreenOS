// The pairing window: shows a fresh code, counts down, and notices when a device pairs.
const { invoke } = window.__TAURI__.core;

let countdown;
let knownIds = new Set();

async function newCode() {
  const info = await invoke("new_pairing_code");
  // Our own Rust code made this SVG from our own URL, so it's safe to insert as markup.
  document.getElementById("qr").innerHTML = info.qr_svg;
  document.getElementById("code").textContent = info.code;
  document.getElementById("url").textContent = info.url;
  document.getElementById("setup").textContent = info.setup_url;
  startCountdown(info.expires_in_secs);
}

function startCountdown(seconds) {
  clearInterval(countdown);
  const ends = Date.now() + seconds * 1000;
  const tick = () => {
    const left = Math.max(0, Math.round((ends - Date.now()) / 1000));
    const text = `${Math.floor(left / 60)}:${String(left % 60).padStart(2, "0")}`;
    document.getElementById("left").textContent = text;
    if (left === 0) {
      clearInterval(countdown);
      document.getElementById("code").textContent = "EXPIRED";
    }
  };
  tick();
  countdown = setInterval(tick, 1000);
}

// A device that wasn't in the list when the window opened has just paired.
async function watchForNewDevice() {
  const devices = await invoke("paired_devices");
  const fresh = devices.find((d) => !knownIds.has(d.id));
  if (fresh) {
    clearInterval(countdown);
    document.getElementById("paired-name").textContent = fresh.name;
    document.getElementById("waiting").hidden = true;
    document.getElementById("done").hidden = false;
    return;
  }
  setTimeout(watchForNewDevice, 1000);
}

document.getElementById("again").addEventListener("click", newCode);

(async () => {
  knownIds = new Set((await invoke("paired_devices")).map((d) => d.id));
  await newCode();
  watchForNewDevice();
})();
