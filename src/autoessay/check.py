"""A second model checks each section against the notes. Weak sections get one rewrite."""

import re
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass

from .openrouter import OpenRouter

PASS_SCORE = 4  # out of 5
LENGTH_SLACK = 0.2  # a section may miss its word count by this much

TEXT = {"type": "string"}
REVIEW = {
    "type": "object",
    "properties": {
        "unsupported": {
            "type": "array",
            "items": {
                "type": "object",
                "properties": {"claim": TEXT, "why": TEXT},
                "required": ["claim", "why"],
                "additionalProperties": False,
            },
        },
        "argument": {"type": "integer"},
        "writing": {"type": "integer"},
        "advice": TEXT,
    },
    "required": ["unsupported", "argument", "writing", "advice"],
    "additionalProperties": False,
}


@dataclass
class Review:
    unsupported: list[tuple[str, str]]  # (claim, why)
    argument: int
    writing: int
    advice: str
    words: int
    target: int

    @property
    def problems(self) -> list[str]:
        found = [f'Not backed by its source: "{claim}" ({why})' for claim, why in self.unsupported]
        if self.argument < PASS_SCORE or self.writing < PASS_SCORE:
            found.append(f"Argument {self.argument}/5, writing {self.writing}/5: {self.advice}")
        if abs(self.words - self.target) > self.target * LENGTH_SLACK:
            found.append(f"It is {self.words} words and should be about {self.target}.")
        return found

    @property
    def rank(self) -> tuple:
        """Lower is better. Wrong facts matter more than anything else."""
        miss = abs(self.words - self.target)
        return len(self.unsupported), len(self.problems), -(self.argument + self.writing), miss


def count_words(text: str) -> int:
    return len(re.sub(r"\[[\d,\s]+\]", "", text).split())


def check_section(client: OpenRouter, editor: str, notes: str, thesis: str, section: dict) -> Review:
    prompt = (
        f"Research notes, with source numbers:\n{notes}\n\nThe essay's thesis: {thesis}\n\n"
        f"Section \"{section['heading']}\":\n{section['text']}\n\n"
        "Check this section as a strict fact checker and editor.\n"
        "1. Go through every statistic, study, quote and factual statement. List it as unsupported "
        "if the notes don't say it, if a number or detail differs from the notes, if it claims "
        "more than the notes do, or if it cites a source number other than the one the notes give. "
        "The author's own reasoning and opinions need no source, so don't list those.\n"
        "2. Score the argument and the writing from 1 (poor) to 5 (excellent). 4 means ready to "
        "publish.\n"
        "3. In one or two sentences, give the most useful advice for improving it.\n\n"
        'Reply with only this JSON: {"unsupported": [{"claim": "exact words from the section", '
        '"why": "..."}], "argument": 4, "writing": 4, "advice": "..."}'
    )

    def read(reply: dict) -> Review:
        scores = int(reply["argument"]), int(reply["writing"])
        if not all(1 <= score <= 5 for score in scores):
            raise ValueError("a score is not between 1 and 5")
        unsupported = [(item["claim"], item["why"]) for item in reply["unsupported"]]
        words = count_words(section["text"])
        return Review(unsupported, *scores, reply["advice"], words, section["words"])

    return client.ask_json(editor, prompt, REVIEW, read)


def rewrite_section(
    client: OpenRouter, writer: str, voice: str, notes: str, thesis: str, section: dict, review: Review
) -> str:
    problems = "\n".join(f"- {problem}" for problem in review.problems)
    return client.ask(
        writer,
        f"Research notes:\n{notes}\n\nThe essay's thesis: {thesis}\n\n"
        f"Section \"{section['heading']}\":\n{section['text']}\n\nProblems to fix:\n{problems}\n\n"
        "Rewrite the section to fix every problem. Correct an unsupported claim to match the "
        "notes, or cut it. Keep what already works, including its place in the argument. Aim for "
        f"{section['words']} words. Return just the paragraphs, with no heading.",
        system=voice,
    ).text.strip()


def improve(
    client: OpenRouter, writer: str, editor: str, voice: str, notes: str, thesis: str, sections: list[dict]
) -> list[Review]:
    """Check every section, rewrite the weak ones once, and keep whichever version is better."""

    def check(section: dict) -> Review:
        return check_section(client, editor, notes, thesis, section)

    def retry(section: dict, review: Review) -> Review:
        if not review.problems:
            return review
        text = rewrite_section(client, writer, voice, notes, thesis, section, review)
        second = check({**section, "text": text})
        if second.rank < review.rank:
            section["text"] = text
            return second
        return review

    with ThreadPoolExecutor(max_workers=4) as pool:
        print("Checking every section against the research...", flush=True)
        reviews = list(pool.map(check, sections))
        weak = sum(bool(review.problems) for review in reviews)
        if weak:
            print(f"Rewriting {weak} of {len(sections)} sections...", flush=True)
        return list(pool.map(retry, sections, reviews))


def report(sections: list[dict], reviews: list[Review]) -> str:
    """review.md: the final scores and anything still wrong."""
    parts = ["# Review\n"]
    for section, review in zip(sections, reviews):
        problems = "\n".join(f"- {problem}" for problem in review.problems) or "No problems found."
        parts.append(
            f"## {section['heading']}\n\nArgument {review.argument}/5, writing {review.writing}/5, "
            f"{review.words} words (target {review.target})\n\n{problems}\n"
        )
    return "\n".join(parts)
