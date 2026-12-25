import { readReview, render, renderHistory } from "./essay.js";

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
  if (others) said.push(`${count(others, "thing", "things")} the reviewers would still improve.`);
  return said.join(" ") || "Every claim passed its check against the research.";
}

/** The reviewers' notes and how the essay was made. On unless someone wants to read without them. */
function showNotes(on) {
  $("history").hidden = !on;
  $("essay").classList.toggle("with-notes", on);
  $("notes").textContent = on ? "Hide review notes" : "Show review notes";
  $("notes").setAttribute("aria-pressed", on);
}

async function read(id) {
  try {
    const opened = await invoke("open_essay", { id });
    const showEssay = () => {
      $("essay").replaceChildren(render(opened.essay, opened.review));
      $("essay").classList.remove("first-draft");
      $("verdict").textContent = verdict([...readReview(opened.review).values()].flat());
      $("notes").hidden = $("save").hidden = false;
      showNotes(true);
      $("finished").hidden = true;
    };
    const showDraft = () => {
      $("essay").replaceChildren(render(opened.draft));
      $("essay").classList.add("first-draft");
      $("verdict").textContent = "This is the first draft, before the checks, reviews and rewrites.";
      $("history").hidden = $("notes").hidden = $("save").hidden = true;
      $("finished").hidden = false;
      $("finished").onclick = showEssay;
    };
    $("history").replaceChildren(...renderHistory(opened, showDraft));
    showEssay();
    show("read-view");
    current = id;
    markList();
  } catch (error) {
    $("essay").replaceChildren();
    $("history").replaceChildren();
    $("verdict").textContent = "";
    show("read-view", String(error));
  }
}

/** Marks the stages before this one done, and this one as running. */
function stage(name) {
  const all = [...$("stages").children];
  const at = all.findIndex((item) => item.dataset.stage === name);
  all.forEach((item, i) => {
    item.className = i < at ? "done" : i === at ? "now" : "";
    item.toggleAttribute("aria-current", i === at);
  });
}

/** The real output of the step that is showing. */
function work(text) {
  const box = document.createElement("div");
  box.className = "work";
  box.textContent = text.trim();
  $("steps").lastElementChild?.append(box);
}

let ticking;
/** Counts the seconds on the running step, so a slow answer doesn't look like a dead app. */
function tick(item) {
  clearInterval(ticking);
  if (!item) return;
  const clock = document.createElement("span");
  clock.className = "clock";
  item.append(clock);
  const began = Date.now();
  const show = () => {
    const s = Math.floor((Date.now() - began) / 1000);
    clock.textContent = ` ${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
  };
  show();
  ticking = setInterval(show, 1000);
}

function step(text) {
  const before = $("steps").querySelector(".now");
  before?.classList.remove("now");
  const item = document.createElement("li");
  item.className = "now";
  item.textContent = text;
  $("steps").append(item);
  tick(item);
}

const pickers = ["writer", "reviewer"];

/** Says what the picked models cost. */
function showPrice() {
  const paid = pickers.some((id) => $(id).selectedOptions[0].dataset.paid);
  const defaults = pickers.every((id) => !$(id).value);
  $("price").textContent = defaults
    ? "An 800 word essay costs about 6 cents and takes about 11 minutes. Longer ones cost and take more. Keep the app open until it finishes."
    : paid
    ? "Paid models use your OpenRouter credit. Prices are for a million tokens in and out, and one essay uses many. Keep the app open until it finishes."
    : "These models are free. The web search costs less than a cent. An 800 word essay takes about 30 minutes, more when free models are busy. Keep the app open until it finishes.";
}

/** Fills both pickers with every model OpenRouter has right now, free ones first. */
async function loadModels() {
  const models = await invoke("list_models");
  for (const id of pickers) {
    const usable = models.filter((model) => id === "writer" || model.can_edit);
    for (const [label, paid] of [["Free", false], ["Paid", true]]) {
      const group = document.createElement("optgroup");
      group.label = label;
      for (const { id: value, name, input, output } of usable) {
        if (input + output > 0 !== paid) continue;
        const option = new Option(paid ? `${name}: $${input.toFixed(2)} in, $${output.toFixed(2)} out` : name, value);
        if (paid) option.dataset.paid = "yes";
        group.append(option);
      }
      $(id).append(group);
    }
    // Keep the last choice, if OpenRouter still has that model.
    $(id).value = localStorage.getItem(id) ?? "";
    if ($(id).selectedIndex < 0) $(id).value = "";
  }
  showPrice();
}

/** `essay` is everything chosen on the New essay screen. */
async function write(essay) {
  running = essay.topic;
  $("run-topic").textContent = essay.topic;
  $("steps").replaceChildren();
  stage("");
  $("spent").textContent = "";
  $("draft").replaceChildren();
  $("retry").hidden = true;
  $("new").disabled = $("change-key").disabled = true;
  show("run-view");
  refreshList();

  const updates = new Channel();
  updates.onmessage = ({ kind, text }) => {
    if (kind === "step") step(text);
    else if (kind === "work") work(text);
    else if (kind === "stage") stage(text);
    else if (kind === "spent") $("spent").textContent = `Spent so far: $${text.toFixed(2)}`;
    else $("draft").replaceChildren(render(text));
  };
  try {
    const id = await invoke("write", { ...essay, updates });
    running = null;
    $("topic").value = $("wishes").value = "";
    await refreshList();
    // Don't pull someone away from an essay they went to read meanwhile.
    if (!$("run-view").hidden) await read(id);
  } catch (error) {
    running = null;
    await refreshList();
    $("steps").querySelector(".now")?.classList.replace("now", "failed");
    $("retry").hidden = false;
    $("retry").onclick = () => write(essay);
    show("run-view", String(error));
  } finally {
    tick(null);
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
  if (!topic) return;
  write({
    topic,
    words: $("words").valueAsNumber,
    style: $("style").value,
    reader: $("reader").value,
    notes: $("wishes").value,
    writer: $("writer").value || null,
    reviewer: $("reviewer").value || null,
  });
};
for (const id of pickers) {
  $(id).onchange = () => {
    localStorage.setItem(id, $(id).value);
    showPrice();
  };
}
// Return starts the essay. Shift and Return makes a new line.
$("topic").onkeydown = (event) => {
  if (event.key !== "Enter" || event.shiftKey || event.isComposing) return;
  event.preventDefault();
  $("new-form").requestSubmit();
};
for (const form of document.querySelectorAll(".key-form")) {
  form.onsubmit = async (event) => {
    event.preventDefault();
    const [input, button] = [form.querySelector("input"), form.querySelector("button")];
    button.disabled = true;
    try {
      await invoke("add_key", { service: form.dataset.service, key: input.value });
      input.value = "";
      // The papers key alone is not enough to start an essay.
      if (await invoke("has_key")) $("new").click();
    } catch (error) {
      show("key-view", String(error));
    } finally {
      button.disabled = false;
    }
  };
}
$("notes").onclick = () => showNotes($("history").hidden);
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

showPrice();
refreshList();
if (await invoke("has_key")) $("new").click();
else $("change-key").click();
try {
  await loadModels();
} catch (error) {
  const box = $("new-view").querySelector(".error");
  box.textContent = `Couldn’t load the model list, so only the default and free choices are here. ${error}`;
  box.hidden = false;
}
