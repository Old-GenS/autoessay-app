import { readReview, render } from "./essay.js";

const { invoke, Channel } = window.__TAURI__.core;
const $ = (id) => document.getElementById(id);
const views = ["key-view", "new-view", "run-view", "read-view"];

let current = null; // the essay being read
let running = null; // the topic being written, or the one that just failed

function show(view, error = "") {
  for (const id of views) $(id).hidden = id !== view;
  const box = $(view).querySelector(".error");
  if (box) {
    box.textContent = error;
    box.hidden = !error;
  }
  if (view !== "read-view") current = null;
  document.querySelector("main").scrollTop = 0;
  markList();
}

function markList() {
  for (const button of $("list").querySelectorAll("button")) {
    const here = button.dataset.id ? button.dataset.id === current : !$("run-view").hidden;
    button.toggleAttribute("aria-current", here);
  }
}

async function refreshList() {
  const items = [];
  if (running) items.push({ title: `Writing: ${running}` });
  items.push(...(await invoke("list_essays")));
  $("list").replaceChildren(
    ...items.map(({ id, title }) => {
      const button = document.createElement("button");
      button.textContent = title;
      if (id) button.dataset.id = id;
      button.onclick = () => (id ? read(id) : show("run-view"));
      const item = document.createElement("li");
      item.append(button);
      return item;
    }),
  );
  markList();
}

function verdict(problems) {
  const count = (n, one, many) => (n === 1 ? `1 ${one}` : `${n} ${many}`);
  const claims = problems.filter((problem) => problem.claim).length;
  const others = problems.length - claims;
  const said = [];
  if (claims) said.push(`${count(claims, "claim isn’t", "claims aren’t")} backed by the research, marked in yellow.`);
  if (others) said.push(`${count(others, "suggestion", "suggestions")} for better writing, beside the text.`);
  return said.join(" ") || "Every section passed its check against the research.";
}

async function read(id) {
  try {
    const { essay, review } = await invoke("open_essay", { id });
    $("essay").replaceChildren(render(essay, review));
    $("verdict").textContent = verdict([...readReview(review).values()].flat());
    show("read-view");
    current = id;
    markList();
  } catch (error) {
    $("essay").replaceChildren();
    $("verdict").textContent = "";
    show("read-view", String(error));
  }
}

function step(text) {
  const before = $("steps").querySelector(".now");
  before?.classList.remove("now");
  const item = document.createElement("li");
  item.className = "now";
  item.textContent = text;
  $("steps").append(item);
}

async function write(topic, words) {
  running = topic;
  $("run-topic").textContent = topic;
  $("steps").replaceChildren();
  $("draft").replaceChildren();
  $("retry").hidden = true;
  $("new").disabled = $("change-key").disabled = true;
  show("run-view");
  refreshList();

  const updates = new Channel();
  updates.onmessage = ({ kind, text }) => {
    if (kind === "step") step(text);
    else $("draft").replaceChildren(render(text));
  };
  try {
    const id = await invoke("write", { topic, words, updates });
    running = null;
    $("topic").value = "";
    await refreshList();
    // Don't pull someone away from an essay they went to read meanwhile.
    if (!$("run-view").hidden) await read(id);
  } catch (error) {
    running = null;
    await refreshList();
    $("steps").querySelector(".now")?.classList.replace("now", "failed");
    $("retry").hidden = false;
    $("retry").onclick = () => write(topic, words);
    show("run-view", String(error));
  } finally {
    $("new").disabled = $("change-key").disabled = false;
  }
}

$("new").onclick = () => {
  show("new-view");
  $("topic").focus();
};
$("change-key").onclick = () => {
  show("key-view");
  $("key").focus();
};
$("new-form").onsubmit = (event) => {
  event.preventDefault();
  const topic = $("topic").value.trim();
  if (topic) write(topic, $("words").valueAsNumber);
};
$("key-form").onsubmit = async (event) => {
  event.preventDefault();
  const button = event.submitter ?? $("key-form").querySelector("button");
  button.disabled = true;
  try {
    await invoke("add_key", { key: $("key").value });
    $("key").value = "";
    $("new").click();
  } catch (error) {
    show("key-view", String(error));
  } finally {
    button.disabled = false;
  }
};
$("save").onclick = async () => {
  try {
    if (await invoke("save_copy", { id: current })) $("verdict").textContent = "Copy saved.";
  } catch (error) {
    $("verdict").textContent = String(error);
  }
};
// Links open in the person's own browser, never inside the app.
document.addEventListener("click", (event) => {
  const link = event.target.closest("a[href]");
  if (!link) return;
  event.preventDefault();
  invoke("open_link", { url: link.href });
});

refreshList();
if (await invoke("has_key")) $("new").click();
else $("change-key").click();
