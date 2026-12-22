// The Game link window: the link's status, and a passphrase box with Test and Save.
const { invoke } = window.__TAURI__.core;

const input = document.getElementById("passphrase");
const result = document.getElementById("result");
const testButton = document.getElementById("test");
const saveButton = document.getElementById("save");

function show(text, good) {
  result.textContent = text;
  result.className = `label ${good ? "good" : "danger"}`;
  result.hidden = false;
}

async function refresh() {
  try {
    const link = await invoke("game_link");
    document.getElementById("status").textContent = link.status;
    document.getElementById("dot").className = `dot ${link.connected ? "on" : ""}`;
    document.getElementById("saved").textContent = link.saved
      ? "A passphrase is saved."
      : "No passphrase saved yet.";
  } catch (error) {
    document.getElementById("status").textContent = String(error);
  }
}

async function busy(button, label, work) {
  testButton.disabled = saveButton.disabled = true;
  const before = button.textContent;
  button.textContent = label;
  try {
    await work();
  } finally {
    button.textContent = before;
    testButton.disabled = saveButton.disabled = false;
  }
}

testButton.addEventListener("click", () =>
  busy(testButton, "Testing…", async () => {
    try {
      show(await invoke("test_passphrase", { passphrase: input.value }), true);
    } catch (error) {
      show(String(error), false);
    }
  }),
);

saveButton.addEventListener("click", () =>
  busy(saveButton, "Saving…", async () => {
    try {
      await invoke("save_passphrase", { passphrase: input.value });
      input.value = "";
      show("Saved. DoreenOS restarted with it; devices reconnect on their own.", true);
    } catch (error) {
      show(String(error), false);
    }
    refresh();
  }),
);

input.addEventListener("keydown", (event) => {
  if (event.key === "Enter") saveButton.click();
});

refresh();
setInterval(refresh, 1000);
