from autoessay.write import finish_sources, number_sources, read_outline, share_words

SOURCES = [("https://a.example/x", "A"), ("https://b.example/", "B"), ("https://c.example", "C")]


def test_notes_only_keep_urls_the_search_returned():
    notes = "- Fact (https://b.example)\n- Two [A](https://a.example/x).\n- Fake (https://made.up/y)"
    assert number_sources(notes, SOURCES) == "- Fact [2]\n- Two [1].\n- Fake [no source, do not use]"


def test_a_url_with_brackets_in_it_is_still_recognised():
    sources = [("https://a.example/x", "A"), ("https://a.example/x(soares)002.pdf", "Lisbon")]
    notes = "- One (https://a.example/x(soares)002.pdf)\n- Two (https://a.example/x)"
    assert number_sources(notes, sources) == "- One [2]\n- Two [1]"


def test_citations_are_renumbered_and_invented_ones_dropped():
    text = finish_sources("One [3]. Two [1, 3]. Bad [9].\n\n", SOURCES)
    assert text.startswith("One [1]. Two [2][1]. Bad .")
    assert text.endswith("1. [C](https://c.example)\n2. [A](https://a.example/x)\n")


def test_planning_labels_are_removed_from_headings():
    outline = {"title": "T", "thesis": "H"}
    outline["sections"] = [{"heading": "2. The money (200 words)", "plan": "p", "words": 200}]
    assert read_outline(outline)[2] == [{"heading": "The money", "plan": "p", "words": 200}]


def test_section_word_counts_add_up_to_the_request():
    sections = [{"words": 300}, {"words": 700}]
    share_words(sections, 500)
    assert [s["words"] for s in sections] == [150, 350]
