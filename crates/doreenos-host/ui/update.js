// The update window: what's new, a button to the release page, and Later.
const { invoke } = window.__TAURI__.core;

const foot = document.getElementById("foot");

function showError(error) {
  foot.textContent = String(error);
  foot.classList.add("danger");
}

// "2027-01-04T18:30:00Z" as "4 Jan 2027". Anything that isn't a date is shown as it is.
function day(text) {
  const date = new Date(text);
  if (Number.isNaN(date.getTime())) return text;
  return date.toLocaleDateString("en-GB", {
    day: "numeric",
    month: "short",
    year: "numeric",
    timeZone: "UTC",
  });
}

async function fill() {
  const update = await invoke("update_info");
  document.getElementById("title").textContent = `Version ${update.version} is out`;
  document.getElementById("installed").textContent = update.installed;
  document.getElementById("released").textContent = day(update.date);
  // A release without notes: no heading above an empty list.
  document.getElementById("news-label").hidden = update.news.length === 0;
  document.getElementById("news").replaceChildren(
    ...update.news.map((line) => {
      const item = document.createElement("li");
      item.textContent = line;
      return item;
    }),
  );
}

document.getElementById("get").addEventListener("click", () => invoke("get_installer").catch(showError));
document.getElementById("later").addEventListener("click", () => invoke("close_update"));

fill().catch(showError);
