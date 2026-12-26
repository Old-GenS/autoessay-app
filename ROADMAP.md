# Roadmap

One step at a time. A step is done when it has worked with real OpenRouter answers.

## Done

1. **Connection.** Save a key, and get real answers from both models.
2. **Topic to essay.** Web research, outline, sections, linked sources.
3. **Check and rewrite.** Facts, argument, writing and length, with one rewrite.
4. **Desktop app.** Paste a key once, type a topic, watch it write, read the essay with its sources
   and problems marked, and save a copy.
5. **Reader panel.** An expert, a general reader and an editor review the whole essay, and it is
   revised for up to two rounds. A new version is kept only if most of them prefer it.
6. **Choose the models.** The app lists every model on OpenRouter that can do the job, with prices.
   The defaults are DeepSeek V4.1 Flash 1214 and MiMo V2.6 Flash, and "free" is a choice. Both
   the defaults and the free models have written a real essay.
7. **Style, reader level and notes for the writer.** Five styles, three reader levels, and notes that
   every step sees. One real essay so far: academic, for an informed reader, with notes.
8. **Research papers** for academic, technical and policy essays, from OpenAlex. In the three
   real essays so far, 6 of 9, 7 of 9 and 6 of 10 sources came from the paper search. An optional free key keeps it working when OpenAlex is busy.
9. **Anti-slop check.** Code counts the patterns that make writing sound like AI, and only the flagged
   sentences are rewritten. In its first real essay it fixed 2 of 5. It now tries again and says why it left one.
10. **Plan check** before any writing. A bad plan is made again once, then the run stops. With free models it caught the plan that turned
   a real essay into sums about a restaurant bill, and passed the plans of seven real essays. With the default models it has passed two good
   plans, and one of those runs finished. Empty answers are now asked for again.
11. **Sentence repair.** A claim the fact check still lists is corrected or cut even when the reviewers turn down the rewrite, and
   wording taken from a source without credit is caught by code. Tried on real essays with free models only.
12. **Any length, from 200 to 10,000 words.** Research, sections, evidence and reviews grow with the length. So far one 3,000 word
   draft with free models: five sections, 14 papers, little repeated. Not yet finished through every stage, and nothing longer tried.

## Compared with the first autoessay

The first app (`Old-GenS/autoessay`, branch `desktop-app`) set the flow. None of its code is used here.

| Its flow | Here |
|---|---|
| Web research with sources | Yes |
| Writer and evaluator are different models | Yes |
| Pick models from OpenRouter's list | Yes: writer and reviewer. It had one per stage |
| Outline | Yes |
| Outline reviewed, and redone if weak | Yes, but only for serious problems |
| Sections drafted one at a time | Yes |
| Every claim checked against the research | Yes, with one rewrite |
| Each section scored for accuracy, coherence, style and sources, and rewritten until it passes | **No.** Three reviewers score the whole essay, for up to two rewrites |
| Expert, general reader and editor panel | Yes, and here their notes are used to rewrite |
| Five writing styles: academic, magazine, technical, personal essay, policy brief | Yes |
| Reader level, from general to expert | Yes |
| Notes for the writer | Yes |
| Stop a run | **No** |
| Edit a section, or rewrite it with your own notes | **No** |
| Sources checked in Crossref | Papers come from OpenAlex with their DOI, and retracted ones are left out. Web pages: **no** |
| Second judge, readability figures, prompt suggestions | **No** |
| Save as Markdown | Yes. It also had a web page and PDF |

## Next, in this order

13. **Deep research**, as a choice: read whole pages, and check facts against them instead of the notes.
14. **More of its own for each style:** people and scenes for magazine, questions for you before a personal
    essay, official documentation for technical, official figures and compared options for policy.
15. **Your own voice**, from samples of your writing.
16. **Stop a run.**
17. **Edit a section, or rewrite it with your notes.**

## Later

- **PDF and ePub export.**
- **Installers other people can open.** Macs block unsigned apps, so this needs an Apple Developer
  account. The Windows app builds on GitHub, but nobody has opened it yet. A Linux package hasn't been tried.
