import pytest

from autoessay.check import improve
from autoessay.openrouter import Answer

CLEAN = {"unsupported": [], "argument": 4, "writing": 4, "advice": "Fine."}
WRONG = {**CLEAN, "unsupported": [{"claim": "90%", "why": "the notes say 9%"}]}
WORSE = {**CLEAN, "unsupported": [{"claim": "a", "why": "b"}, {"claim": "c", "why": "d"}]}


class FakeClient:
    def __init__(self, reviews):
        self.reviews = reviews
        self.rewrites = []

    def ask_json(self, model, prompt, schema, read):
        return read(self.reviews.pop(0))

    def ask(self, model, prompt, system=None):
        self.rewrites.append(prompt)
        return Answer("new " * 10, model, 0)


@pytest.mark.parametrize(
    "reviews, rewrites, kept",
    [
        ([CLEAN], 0, "old"),  # good sections are left alone
        ([WRONG, CLEAN], 1, "new"),  # a better rewrite replaces the section
        ([WRONG, WORSE], 1, "old"),  # a worse rewrite is thrown away
    ],
)
def test_weak_sections_are_rewritten_once_and_the_better_version_kept(reviews, rewrites, kept):
    client = FakeClient(list(reviews))
    sections = [{"heading": "H", "text": "old " * 10, "words": 10}]
    improve(client, "writer", "editor", "voice", "notes", "thesis", sections)
    assert sections[0]["text"].split()[0] == kept
    assert len(client.rewrites) == rewrites
    assert all("the notes say 9%" in prompt for prompt in client.rewrites)


def test_a_section_far_off_its_length_is_a_problem():
    client = FakeClient([CLEAN, CLEAN])
    sections = [{"heading": "H", "text": "old " * 30, "words": 10}]
    assert improve(client, "w", "e", "v", "n", "t", sections)[0].problems == []
    assert "should be about 10" in client.rewrites[0]
