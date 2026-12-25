// Turns essay.md and review.md into the reading view. Text is never treated as HTML.

const node = (tag, className, ...children) => {
  const made = document.createElement(tag);
  if (className) made.className = className;
  made.append(...children);
  return made;
};

const link = (url, text, title) => {
  const made = node("a", "", text);
  made.href = url;
  if (title) made.title = title;
  return made;
};

/** Splits the essay into its text and its numbered sources. */
export function readSources(essay) {
  const at = essay.lastIndexOf("\n## Sources\n");
  const sources = new Map();
  if (at < 0) return { body: essay, sources };
  for (const line of essay.slice(at).split("\n")) {
    const found = line.match(/^(\d+)\. \[(.*)\]\((https?:\/\/.*)\)$/);
    if (found) sources.set(found[1], { title: found[2], url: found[3] });
  }
  return { body: essay.slice(0, at), sources };
}

/** What each reviewer thinks of the whole essay. Essays from before there were reviewers have none. */
export function readOpinions(review) {
  const top = review.split("\n## ")[0];
  return [...top.matchAll(/^- (.+?), (\d+)\/10: (.*)$/gm)].map(([, who, score, verdict]) => ({ who, score, verdict }));
}

/** What happened to the essay: each review, and each rewrite with its changes and votes. */
export function readRevisions(revisions) {
  const reviews = (text) => {
    const found = readOpinions(text.replace(/^(?=.+?, \d+\/10: )/gm, "- ")).map((o) => ({ ...o, notes: [] }));
    let at = -1;
    for (const line of text.split("\n")) {
      if (/^[^-].*?, \d+\/10: /.test(line)) at++;
      else if (line.startsWith("- ") && at >= 0) found[at].notes.push(line.slice(2).split(" Fix: ")[0]);
    }
    return { kind: "review", opinions: found };
  };
  const events = [];
  let cost = "";
  let polish = null;
  for (const part of revisions.split("\n## ").slice(1)) {
    if (part.startsWith("Cost\n")) {
      cost = part.split("\n").slice(1).join(" ").trim();
      continue;
    }
    if (part.startsWith("Polish\n")) {
      const lines = part.split("\n").slice(1).filter(Boolean);
      polish = { result: lines[0] ?? "", changes: lines.slice(1).map((line) => line.replace(/^- /, "")) };
      continue;
    }
    if (!part.startsWith("Round ")) {
      events.push(reviews(part));
      continue;
    }
    const pieces = new Map(part.split("\n### ").slice(1).map((p) => [p.split("\n")[0], p.slice(p.indexOf("\n"))]));
    const sections = [];
    for (const line of (pieces.get("Plan") ?? "").split("\n")) {
      if (line.startsWith("- ")) sections.at(-1)?.changes.push(line.slice(2));
      else if (line.endsWith(":")) sections.push({ heading: line.slice(0, -1), changes: [] });
    }
    const votes = [...(pieces.get("Votes") ?? "").matchAll(/^- (.+?): (new|old)\. /gm)];
    const fans = votes.filter((vote) => vote[2] === "new").map((vote) => vote[1]);
    events.push({ kind: "rewrite", sections, voted: votes.length > 0, fans, kept: fans.length * 2 > votes.length });
    if (pieces.has("Reviews of the new version")) events.push(reviews(pieces.get("Reviews of the new version")));
  }
  return { events, polish, cost };
}

/** The list above the essay that says how it was made. `readDraft` runs when someone asks for the first draft. */
export function renderHistory({ essay, revisions, research, outline }, readDraft) {
  const { events, polish, cost } = readRevisions(revisions);
  const sources = readSources(essay).sources.size;
  const list = node("ol", "");
  const row = (title, text, more) => {
    const item = node("li", "", node("strong", "", title), ` ${text}`);
    if (more) item.append(node("details", "", node("summary", "", more.label), ...more.content));
    list.append(item);
    return item;
  };
  const bullets = (items) => node("ul", "", ...items.map((item) => node("li", "", item)));
  // The checker's source numbers belong to its notes, not to the finished essay.
  const clean = (text) => text.replace(/\s*\[[\d, ]+\]/g, "");
  const said = (opinions) =>
    opinions.flatMap(({ who, score, verdict, notes }) => [
      node("p", "", node("strong", "", `${who} ${score}/10`), ` ${clean(verdict)}`),
      ...(notes.length ? [bullets(notes.map(clean))] : []),
    ]);
  const scores = (opinions) => opinions.map(({ who, score }) => `${who} ${score}/10`).join(", ");

  const file = (label, text) => ({ label, content: [node("div", "work", text.trim())] });
  row("Researched", `the web. The finished essay uses ${sources} ${sources === 1 ? "source" : "sources"}.`, file("What it found", research));
  row("Planned", "the argument.", file("The plan", outline));
  const button = node("button", "link", "Read the first draft");
  button.onclick = readDraft;
  row("Drafted", "it section by section and checked the facts. ").append(button);

  const final = events.findLastIndex((event) => event.kind === "review");
  let round = 0;
  events.forEach((event, i) => {
    if (event.kind === "review") {
      // The last review is of the finished text, even if a later rewrite was tried and thrown away.
      const left = i === final ? " Their notes beside the text are what is still not fixed." : "";
      const title = i === events.length - 1 ? "Final review." : "Reviewed.";
      row(title, `${scores(event.opinions)}.${left}`, { label: "What they said", content: said(event.opinions) });
    } else if (event.kind === "rewrite") {
      round++;
      const count = event.sections.reduce((sum, section) => sum + section.changes.length, 0);
      const result = !event.voted
        ? "Thrown away, because it failed the fact check."
        : event.kept
          ? `Kept: ${event.fans.length} of 3 reviewers liked it better than the version before.`
          : `Thrown away: only ${event.fans.length} of 3 reviewers liked it better.`;
      row(`Rewrite ${round}.`, `${count} ${count === 1 ? "change" : "changes"} planned. ${result}`, {
        label: event.kept ? "What was changed" : "What was tried",
        content: event.sections.flatMap(({ heading, changes }) => [
          node("p", "", node("strong", "", heading)),
          bullets(changes.map(clean)),
        ]),
      });
    }
  });
  if (polish) {
    const more = polish.changes.length ? { label: "Sentence by sentence", content: [bullets(polish.changes.map(clean))] } : null;
    row("Polished", `the sentences that sound like AI. ${polish.result}`, more);
  }
  const out = [node("h2", "", "How this essay was made"), list];
  if (cost) out.push(node("p", "", `It cost ${cost.replace(", ", " and took ")}.`));
  return out;
}

/** The problems left in each section, by heading. A claim is the exact words that failed the check. */
export function readReview(review) {
  const sections = new Map();
  for (const part of review.split("\n## ").slice(1)) {
    const lines = part.split("\n");
    const problems = lines
      .filter((line) => line.startsWith("- "))
      .map((line) => {
        const claim = line.match(/^- Not backed by its source: "(.*?)" \((.*)\)$/);
        return claim ? { claim: claim[1], text: claim[2] } : { text: line.slice(2) };
      });
    sections.set(lines[0], problems);
  }
  return sections;
}

/** Where the claim is in the paragraph, ignoring citations, case and punctuation. */
export function findClaim(paragraph, claim) {
  const words = (text) =>
    [...text.matchAll(/\[\d+\]|[\p{L}\p{N}]+/gu)]
      .filter((word) => !word[0].startsWith("["))
      .map((word) => ({ text: word[0].toLowerCase(), start: word.index, end: word.index + word[0].length }));
  const inside = words(paragraph);
  const wanted = words(claim);
  if (!wanted.length) return null;
  for (let i = 0; i + wanted.length <= inside.length; i++) {
    if (wanted.every((word, j) => word.text === inside[i + j].text)) {
      return [inside[i].start, inside[i + wanted.length - 1].end];
    }
  }
  return null;
}

function inline(text, sources) {
  const out = [];
  for (const part of text.split(/(\[\d+\]|\*\*[^*]+\*\*|\*[^*]+\*)/)) {
    const cite = part.match(/^\[(\d+)\]$/);
    if (cite) {
      const source = sources.get(cite[1]);
      out.push(node("sup", "", source ? link(source.url, cite[1], source.title) : cite[1]));
    } else if (/^\*\*.+\*\*$/.test(part)) out.push(node("strong", "", part.slice(2, -2)));
    else if (/^\*.+\*$/.test(part)) out.push(node("em", "", part.slice(1, -1)));
    else if (part) out.push(part);
  }
  return out;
}

function paragraph(text, problems, sources) {
  const spots = problems
    .map((problem) => problem.spot)
    .sort((a, b) => a[0] - b[0])
    .filter((spot, i, all) => i === 0 || spot[0] >= all[i - 1][1]);
  const made = node("p", "");
  let at = 0;
  for (const [start, end] of spots) {
    made.append(...inline(text.slice(at, start), sources));
    made.append(node("mark", "", ...inline(text.slice(start, end), sources)));
    at = end;
  }
  made.append(...inline(text.slice(at), sources));
  return made;
}

export function render(essay, review = "") {
  const { body, sources } = readSources(essay);
  const sections = readReview(review);
  const shown = new Set();
  const out = document.createDocumentFragment();
  let text, margin; // the section being filled in
  let problems = [];

  const startSection = (heading = "") => {
    text = node("div", "text");
    margin = node("aside", "");
    out.append(node("section", "", text, margin));
    // The checker talks about its notes' own source numbers, which mean nothing to a reader.
    problems = (sections.get(heading) ?? []).map((p) => ({ ...p, text: p.text.replace(/\s*\[[\d, ]+\]/g, "") }));
    if (heading) text.append(node("h2", "", heading));
    for (const problem of problems) {
      margin.append(node("p", problem.claim ? "problem" : "problem advice", ...inline(problem.text, sources)));
    }
  };

  for (const block of body.split(/\n\s*\n/).map((b) => b.trim()).filter(Boolean)) {
    const heading = block.match(/^(#{1,2}) (.*)$/);
    if (heading?.[1] === "#") {
      out.append(node("h1", "", heading[2]));
      continue;
    }
    if (heading) {
      startSection(heading[2]);
      continue;
    }
    if (!text) startSection();
    const words = block.replace(/\s*\n\s*/g, " ").replace(/\s+(?=\[\d+\])/g, "");
    const here = [];
    problems = problems.filter((problem) => {
      const spot = problem.claim && findClaim(words, problem.claim);
      if (spot) here.push({ ...problem, spot });
      return !spot;
    });
    text.append(paragraph(words, here, sources));
    // Each source is named once, beside the first section that uses it.
    for (const [, n] of words.matchAll(/\[(\d+)\]/g)) {
      const source = sources.get(n);
      if (!source || shown.has(n)) continue;
      shown.add(n);
      margin.append(node("p", "note", `${n}  `, link(source.url, source.title, source.title)));
    }
  }
  return out;
}
