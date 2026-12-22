// The paired-devices window: the list, Rename, and Forget with a two-tap confirm.
const { invoke } = window.__TAURI__.core;

// While a name is being edited, a refresh would throw the typing away, so it waits.
let editing = false;

function button(label, onClick) {
  const b = document.createElement("button");
  b.textContent = label;
  b.addEventListener("click", onClick);
  return b;
}

function row(device) {
  const item = document.createElement("li");
  const text = document.createElement("div");
  text.className = "grow";
  const name = document.createElement("div");
  name.textContent = device.name; // a device chose its own name: never insert it as markup
  const when = document.createElement("div");
  when.className = "label";
  when.textContent = `Paired ${new Date(device.paired_at * 1000).toLocaleString()}`;
  const problem = document.createElement("div");
  problem.className = "label danger";
  problem.hidden = true;
  text.append(name, when, problem);

  const actions = document.createElement("div");
  actions.className = "actions";

  const rename = button("Rename", () => startRename());

  let armedUntil = 0;
  const forget = button("Forget", async () => {
    if (Date.now() < armedUntil) {
      await invoke("forget_device", { id: device.id });
      refresh();
      return;
    }
    armedUntil = Date.now() + 3000;
    forget.textContent = "Tap again";
    forget.classList.add("armed");
    setTimeout(() => {
      forget.textContent = "Forget";
      forget.classList.remove("armed");
    }, 3000);
  });

  actions.append(rename, forget);

  function startRename() {
    editing = true;
    problem.hidden = true;
    const input = document.createElement("input");
    input.type = "text";
    input.value = device.name;
    input.maxLength = 32;
    input.setAttribute("aria-label", "New name");

    const save = async () => {
      try {
        await invoke("rename_device", { id: device.id, name: input.value });
        editing = false;
        refresh();
      } catch (error) {
        problem.textContent = String(error);
        problem.hidden = false;
        input.focus();
      }
    };
    const cancel = () => {
      editing = false;
      refresh();
    };
    input.addEventListener("keydown", (event) => {
      if (event.key === "Enter") save();
      if (event.key === "Escape") cancel();
    });

    name.replaceWith(input);
    actions.replaceChildren(button("Save", save), button("Cancel", cancel));
    input.focus();
    input.select();
  }

  item.append(text, actions);
  return item;
}

async function refresh() {
  if (editing) return;
  const devices = await invoke("paired_devices");
  const list = document.getElementById("list");
  list.replaceChildren(...devices.map(row));
  document.getElementById("empty").hidden = devices.length > 0;
}

// The last 30 presses from any device, newest first.
async function refreshPresses() {
  const presses = await invoke("recent_presses").catch(() => []);
  const list = document.getElementById("presses");
  list.replaceChildren(
    ...presses.map((press) => {
      const item = document.createElement("li");
      const what = document.createElement("div");
      what.className = "grow";
      const button = document.createElement("div");
      button.textContent = press.button;
      const who = document.createElement("div");
      who.className = "label";
      who.textContent = `${new Date(press.at * 1000).toLocaleTimeString()} · ${press.device}`;
      what.append(button, who);
      const outcome = document.createElement("div");
      outcome.className = `label ${press.sent ? "good" : "danger"}`;
      outcome.textContent = press.outcome;
      item.append(what, outcome);
      return item;
    }),
  );
  document.getElementById("no-presses").hidden = presses.length > 0;
}

refresh();
refreshPresses();
// Pick up devices paired while this window is open, and new presses.
window.addEventListener("focus", refresh);
setInterval(refreshPresses, 2000);
