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
    for (const problem of problems) margin.append(node("p", "problem", ...inline(problem.text, sources)));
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
