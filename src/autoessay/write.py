"""Topic in, finished draft out: research, outline, sections, essay.md."""

import json
import re
from pathlib import Path

from .openrouter import OpenRouter, OpenRouterError

WEB_SEARCH = {
    "type": "openrouter:web_search",
    "parameters": {"max_results": 5, "max_uses": 3, "max_total_results": 15},
}

TEXT = {"type": "string"}
OUTLINE = {
    "type": "object",
    "properties": {
        "title": TEXT,
        "thesis": TEXT,
        "sections": {
            "type": "array",
            "items": {
                "type": "object",
                "properties": {"heading": TEXT, "plan": TEXT, "words": {"type": "integer"}},
                "required": ["heading", "plan", "words"],
                "additionalProperties": False,
            },
        },
    },
    "required": ["title", "thesis", "sections"],
    "additionalProperties": False,
}

VOICE = """You write clear, specific essays for a smart general reader. Plain words, active verbs,
varied sentences. Make an argument and back it with evidence. No filler, no cliches, no
"in conclusion", no lists. Every statistic, study or quote must come from the notes, followed by its
source number exactly as the notes give it, like [2]. Never invent a fact or a source number."""


def write_essay(client: OpenRouter, writer: str, editor: str, topic: str, words: int, folder: Path):
    """Write the essay into `folder`, saving each stage as it finishes. Returns (path, cost)."""
    folder.mkdir(parents=True)
    cost = 0.0

    print("Researching the web...", flush=True)
    found = client.ask(
        editor,
        f"Research this essay topic by searching the web: {topic}\n\n"
        "Search from more than one angle, including the strongest case against. Then write notes: "
        "one specific fact, figure or argument per bullet, and end each bullet with the full URL "
        "of the page it came from in parentheses. Only use what the pages say.",
        tools=[WEB_SEARCH],
    )
    cost += found.cost or 0
    if not found.sources:
        raise OpenRouterError("The web search returned no sources, so there is nothing to cite.")
    notes = number_sources(found.text, found.sources)
    listing = "\n".join(f"[{n}] {title}: {url}" for n, (url, title) in enumerate(found.sources, 1))
    (folder / "research.md").write_text(f"{notes}\n\n## Sources\n\n{listing}\n", encoding="utf-8")
    print(f"  {len(found.sources)} sources")

    print("Outlining...", flush=True)
    prompt = (
        f"Topic: {topic}\n\nResearch notes:\n{notes}\n\nPlan a {words}-word essay with one clear, "
        "arguable thesis. Use 3 to 6 sections that build on each other, open with something "
        "concrete, answer the strongest objection, and end on what follows from the argument. "
        f"Section word counts must add up to {words}. In each plan, say which notes it uses.\n\n"
        'Reply with only this JSON: {"title": "...", "thesis": "...", "sections": '
        '[{"heading": "...", "plan": "...", "words": 100}]}'
    )
    for attempt in (1, 2):
        reply = client.ask(editor, prompt, schema=OUTLINE)
        cost += reply.cost or 0
        try:
            title, thesis, sections = read_outline(reply.text)
            break
        except (ValueError, KeyError, TypeError) as error:
            if attempt == 2:
                raise OpenRouterError(
                    f"The outline came back in the wrong shape twice: {reply.text[:300]}"
                ) from error
            print("  The outline came back in the wrong shape. Trying once more...", flush=True)
    plan = "\n".join(f"- {s['heading']} ({s['words']} words): {s['plan']}" for s in sections)
    (folder / "outline.md").write_text(f"# {title}\n\n{thesis}\n\n{plan}\n", encoding="utf-8")

    body = ""
    for number, section in enumerate(sections, 1):
        print(f"Writing section {number} of {len(sections)}: {section['heading']}", flush=True)
        reply = client.ask(
            writer,
            f"Research notes:\n{notes}\n\nEssay: {title}\nThesis: {thesis}\nOutline:\n{plan}\n\n"
            f"Written so far:\n{body or '(nothing yet)'}\n\nWrite only the section "
            f"\"{section['heading']}\", about {section['words']} words. Continue from what is "
            "written, without repeating it. Return just the paragraphs, with no heading.",
            system=VOICE,
        )
        cost += reply.cost or 0
        body += f"## {section['heading']}\n\n{reply.text.strip()}\n\n"

    essay = folder / "essay.md"
    essay.write_text(f"# {title}\n\n{finish_sources(body, found.sources)}", encoding="utf-8")
    return essay, cost


def read_outline(text: str) -> tuple[str, str, list[dict]]:
    outline = json.loads(text)
    sections = []
    for section in outline["sections"]:
        # Models like to put the plan's number and word count in the heading itself.
        heading = re.sub(r"\s*\(\d+ words\)\s*$", "", section["heading"])
        heading = re.sub(r"^\s*\d+[.)]\s*", "", heading)
        sections.append({"heading": heading, "plan": section["plan"], "words": int(section["words"])})
    if not sections:
        raise ValueError("no sections")
    return outline["title"], outline["thesis"], sections


def number_sources(notes: str, sources: list[tuple[str, str]]) -> str:
    """Turn each URL in the notes into [n]. A URL the search never returned is marked unusable."""
    link = r"(?:\[[^\]\n]*\])?\(?"
    # Longest first, so a URL that starts with another one is not mistaken for it.
    for n, (url, _) in sorted(enumerate(sources, 1), key=lambda s: -len(s[1][0])):
        exact = re.escape(url.rstrip("/")) + r"/?(?!\.?[\w/?#&=%-])"
        notes = re.sub(link + exact + r"\)?", f"[{n}]", notes)
    return re.sub(link + r"https?://\S+", "[no source, do not use]", notes)


def finish_sources(body: str, sources: list[tuple[str, str]]) -> str:
    """Renumber the citations in reading order and list only the sources that were cited."""
    order: list[int] = []

    def renumber(match: re.Match) -> str:
        kept = []
        for n in map(int, re.findall(r"\d+", match[0])):
            if 1 <= n <= len(sources):
                if n not in order:
                    order.append(n)
                kept.append(f"[{order.index(n) + 1}]")
        return "".join(kept)

    text = re.sub(r"\[\d+(?:\s*,\s*\d+)*\]", renumber, body)
    listing = "\n".join(
        f"{new}. [{sources[old - 1][1]}]({sources[old - 1][0]})" for new, old in enumerate(order, 1)
    )
    return f"{text}## Sources\n\n{listing}\n"
