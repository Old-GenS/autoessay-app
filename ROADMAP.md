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
   The defaults are DeepSeek V4.1 Flash 1214 and MiMo V2.6 Flash, and "free" is a choice. Free models have
   written a real essay. MiMo V2.6 Flash has not yet.
7. **Style, reader level and notes for the writer.** Five styles, three reader levels, and notes that
   every step sees. Tested with fake answers through the whole app, not yet with a real essay.

## Compared with the first autoessay

The first app (`Old-GenS/autoessay`, branch `desktop-app`) set the flow. None of its code is used here.

| Its flow | Here |
|---|---|
| Web research with sources | Yes |
| Writer and evaluator are different models | Yes |
| Pick models from OpenRouter's list | Yes: writer and reviewer. It had one per stage |
| Outline | Yes |
| Outline reviewed, and redone if weak | **No** |
| Sections drafted one at a time | Yes |
| Every claim checked against the research | Yes, with one rewrite |
| Each section scored for accuracy, coherence, style and sources, and rewritten until it passes | **No.** Three reviewers score the whole essay, for up to two rewrites |
| Expert, general reader and editor panel | Yes, and here their notes are used to rewrite |
| Five writing styles: academic, magazine, technical, personal essay, policy brief | Yes |
| Reader level, from general to expert | Yes |
| Notes for the writer | Yes |
| Stop a run | **No** |
| Edit a section, or rewrite it with your own notes | **No** |
| Sources checked in Crossref | **No** |
| Second judge, readability figures, prompt suggestions | **No** |
| Save as Markdown | Yes. It also had a web page and PDF |

## Next, in this order

8. **Outline review** before any writing.
9. **Stop a run.**
10. **Edit a section, or rewrite it with your notes.**

## Later

- **Checking against the original pages**, not only the notes, and Crossref.
- **PDF and ePub export.**
- **Your own style**, from samples of your writing or a short survey.
- **Installers other people can open.** Macs block unsigned apps, so this needs an Apple Developer
  account. Windows and Linux builds haven't been tried.
