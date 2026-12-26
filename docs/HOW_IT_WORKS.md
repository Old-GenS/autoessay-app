# How it works

| Stage | Model | What happens |
|---|---|---|
| Papers | Editor | Academic, technical and policy essays only. At least 4 searches in OpenAlex, and up to 5 papers from each, with their abstracts, go to the research step |
| Research | Editor | At least 3 web searches, and up to 5 pages from each. Notes keep one fact per bullet with its URL |
| Outline | Editor | A title, a thesis and 1 to 25 sections, depending on length, with only the strongest evidence |
| Plan check | Writer | Turns down a plan that is off the topic, is mostly examples or sums, or doesn't use the research. See below |
| Draft | Writer | One section at a time, each seeing what is already written |
| Check | Editor | Every section is compared with the notes. One with problems is rewritten once, and the better version is kept |
| Review | Editor | An expert, a reader like the one the essay is for, and an editor each read the whole essay, score it and list its worst problems |
| Revise | Both | See below. Up to 2 rounds |
| Polish | Both | Single sentences are fixed: first those with a wrong or uncredited claim, then those that sound like AI. See below |
| Finish | None | Citations are renumbered in reading order and unused sources are dropped |

The default writer and editor are set in `src/lib.rs`, and a picked model is used alone. The pick
"free" is a short list of free models: when the first one is busy, OpenRouter uses the next. The writer and the editor are never the same model, so nothing grades its own work.
A web search costs a tenth of a cent.

## Short and long essays

`Request` in `src/request.rs` sets what grows with the length:

| Words | Sections | Paper searches | Web searches | Notes | Problems each reviewer may list |
|---|---|---|---|---|---|
| 200 | 1 | 4 | 3 | 30 | 4 |
| 800 | 3 to 4 | 4 | 3 | 30 | 4 |
| 3,000 | 4 to 8 | 6 | 5 | 54 | 6 |
| 10,000 | 14 to 25 | 13 | 12 | 138 | 13 |

If the model plans too many sections, the smallest neighbours become one. A longer section also gets more evidence and more
points, so it isn't padded, and the writer is told to say everything once.

The rules for good writing are `voice()` in `src/request.rs`. Every draft and rewrite gets them.

## Style, reader and notes

- The style (magazine unless you pick another) changes the writing rules, how the essay opens, and what
  the reviewers judge it as.
- The reader level changes which terms and names are allowed, how many figures fit in a paragraph (3, 4
  or 6), and who the second reviewer is.
- Your notes go to every step, from research to the final vote. What you say about your own life, work or
  opinions can be used without a source. Any other fact in them still has to be in the research.
- A personal essay may not invent memories. The check lists any that your notes don't mention.

## A round of revision

1. The editor turns the three reviews into one plan: at most 3 changes per section, with cuts to make
   room, and a new title if the old one overpromises. For a general reader, a claim the
   expert finds shaky is cut rather than hedged.
2. The writer revises those sections in order, each time seeing the whole essay.
3. The changed sections go through the check again. A section that ends up with more unsupported
   claims than before goes back to its old text.
4. The three reviewers see both versions without being told which is new. The new one needs 2 of 3 votes.
   If it loses, the next plan is told why.

It stops early if every reviewer gives 8 out of 10. The scores hardly move between versions, so the
votes decide, not the scores. The essay is saved after each review, so a run that fails while
revising still leaves its best version.

## The polish

The reviewers may prefer an old version that still has a wrong claim in it. So `src/mend.rs` goes through the final essay
one sentence at a time, whatever they voted:

- Each claim the check still lists goes back to the writer, who corrects it or cuts the sentence.
- Six words in a row that match a note whose source the paragraph doesn't cite get that source number behind them. Code
  does this, without a model. Words in quotation marks and from your topic don't count. It compares the essay with the notes, not with whole pages.
- A changed section is checked again. A correction that fails is undone and gets one more try. What still can't be fixed stays in
  `review.md`.

Then come the sentences that sound like AI. Models are poor judges of what sounds like AI, so `src/slop.rs` finds it with fixed patterns:

- Always flagged: stock words and phrases, talk about the essay's own research ("no source here measures", "this supports the thesis"),
  comments tacked on the end (", highlighting the need for"), and questions asked only to answer them.
- Flagged when it becomes a habit, which is more than one per 400 words: contrasts ("X rather than Y", "not X but Y")
  and dashes.
- Never flagged: words inside quotes, and words from your topic.

The writer gets one request with all the flagged sentences. A rewrite is used only if it keeps every number, quote and
source number, is about as long, and has none of these patterns itself. A sentence may be cut only if it has no
such facts. A refused rewrite gets one more try, with the reason. Changed sections go through the check again, and a new
sentence that fails it is undone, with the problem listed in `review.md`, since the old one probably shares it. `revisions.md` lists every change, and every sentence that stayed with the reason. The reviewers don't see the essay again, so their scores are from just before the polish.

## Keeping facts honest

- If the web search finds no sources, the run stops. It never writes from memory instead.
- Each paper search has the essay's subject as an exact phrase, plus a few words to narrow it, such as the people your
  notes say it is about. If nothing has the exact phrase, it is searched as loose words.
- Papers come from OpenAlex, which includes journals, arXiv, PubMed and working papers. Retracted papers and
  ones without an abstract or DOI are left out. A working paper and its journal version count as one.
- Each of those styles says what papers are for: an academic essay rests on them, a policy brief uses them for
  what an option achieves, and a technical article for what works better.
- When OpenAlex is busy it turns away searches without a key and asks for a wait of up to a minute. The app waits and
  tries again twice. If no paper search works, the run stops there, which costs a fraction of a cent.
- If only some paper searches fail, the run goes on with what it has, and `research.md` says so.
- A dropped connection or a busy model is tried again, up to five times in all. With free models, the next one on the list goes first then.
- When a model sends an empty answer it is asked again, up to three times in all. Then the run stops.
- A URL in the notes that the search did not return is marked "do not use". Leaving out "www." or the part
  after "?" is fine, unless that could mean two different pages.
- A citation number that is not in the source list is removed.
- The plan has to answer notes that cut against a claim, or make the claim smaller. The check lists a claim stated as a
  general rule when another note found otherwise.
- A plan is turned down only for something serious. Code first counts the sections that cite the research: fewer than half
  is a no, except in a personal essay. Then the writer, which didn't make the plan, reads it. A bad plan is made again once,
  told what was wrong. If the second is bad too, the run stops before any writing. `outline.md` keeps the plans turned down and why.
- The check lists any statement the notes don't support or contradict each other about, and any wrong
  source number.

A section needs a rewrite if it has an unsupported claim, is more than 15% too long or 25% too short, or
has too many figures in one paragraph.

## Limits

- Research reads the excerpts the search returns and the abstracts of papers, not whole pages or papers.
- The check compares the essay with the notes, not with the original pages. If the notes misread a
  page, the check won't notice.
- The reviewers are one model playing three parts, so they can share a blind spot.
- Whatever is still wrong at the end is listed in `review.md`.

## The code

| File | Job |
|---|---|
| `main.rs` | Commands |
| `lib.rs` | The default models and the free ones |
| `key.rs` | Finds, tests and saves the keys |
| `openrouter.rs` | The only code that talks to OpenRouter |
| `request.rs` | What the person asked for: style, reader and notes, and the rules each one brings |
| `papers.rs` | Finds research papers. The only code that talks to OpenAlex |
| `mend.rs` | Corrects or cuts single sentences with a wrong or uncredited claim |
| `slop.rs` | Finds sentences that sound like AI and has them rewritten |
| `write.rs` | Research, outline, draft, sources |
| `check.rs` | Checks a section's facts and length, and fixes it |
| `panel.rs` | The three reviewers, revision and `review.md` |
| `app/src/main.rs` | The desktop app's commands (Tauri) |
| `app/ui/app.js` | The app's screens |
| `app/ui/essay.js` | Shows an essay with its sources, problems and history. It reads the format of `essay.md`, `review.md` and `revisions.md`, so change them together |

Everything is Rust. `src/` is a library. The command line and the desktop app are both thin layers over it.
