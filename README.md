# autoessay

Give it a topic. It researches the web, plans an argument, writes the essay and checks every section
against its sources. Then an expert, a general reader and an editor review it, and it revises. Last, the
sentences that still sound like AI are rewritten. You get
a Markdown essay with linked sources.

It uses AI models through [OpenRouter](https://openrouter.ai): DeepSeek V4.1 Flash 1214 writes, and MiMo V2.6
Flash researches and reviews. The app lists every model that can do the job, with prices. The command
line has `--writer` and `--reviewer`.

An 800 word essay with these two cost 6 cents and took 11 minutes.

You can also pick **Free models** for either job (`free` on the command line). Then only the web search
costs money: 0.3 cents for up to 1,000 words, and a tenth of a cent for every 1,000 more. Free models are often busy, so 800 words takes about 30 minutes,
sometimes more. Their providers may keep what you send them, so leave private things out of a topic.

Academic, technical and policy essays also use research papers, found in [OpenAlex](https://openalex.org).
It is free, and works without a key for about 25 essays a day, except when OpenAlex is busy. A
[free key](https://openalex.org/settings/api-key) avoids that: add it under **Keys** in the app, or with
`autoessay keys add openalex`. OpenAlex gets a few search words made from your topic and
notes, never the text itself.

## The app

You need [Rust](https://rustup.rs) and [Node](https://nodejs.org) to build it:

    cd app && npx @tauri-apps/cli@2 build

Then put it in Applications (quit it first if it is open):

    ditto target/release/bundle/macos/Autoessay.app /Applications/Autoessay.app

Open the app, paste an
[OpenRouter key](https://openrouter.ai/keys) once, type a topic, and watch it write. You can also pick a style
(magazine, academic, technical, personal essay or policy brief), who it is for, the models, and add notes
for the writer: what to focus on, what to leave out, or your own experience. In the finished
essay, sources sit beside the section that uses them, and anything that failed its check is marked
in yellow with the reason. You see the real work as it
happens: sources, plan, draft, reviews, changes and votes. It all stays with the finished essay. **Save a copy** exports it as Markdown.

The app keeps its essays in `~/Library/Application Support/io.github.old-gens.autoessay/essays/` on a
Mac. It uses the same key as the command line.

No Mac or Windows machine to hand? On GitHub, open **Actions**, pick **Build for Mac and Windows** and press
**Run workflow**. The finished run has both apps to download for 7 days. They are unsigned, so your computer
may warn you when you open one.

## The command line

    cargo install --path .       # puts the autoessay command on your machine
    autoessay keys add           # paste your key: it is tested, then saved
    autoessay check              # both models answer a real question

    autoessay write "Should cities make public transport free" --words 800

Without `--words` it aims for 1000. `--style`, `--reader` and `--notes` do the same as in the app, and
`autoessay write --help` lists the choices. Each essay gets its own folder in `essays/`, inside the folder you run it from:

| File | What it is |
|---|---|
| `essay.md` | The finished essay |
| `review.md` | What the three reviewers think of the finished essay, and any problem still left |
| `revisions.md` | Every review, revision plan and vote along the way, the single sentences corrected at the end, and the cost |
| `research.md` | The notes and every source found |
| `outline.md` | The thesis and the plan |
| `draft.md` | The first draft, before checks and revisions |

Read `review.md` before you use an essay. Reviewers always find something, and unsupported claims
are listed there too.

## Where the key lives

In one private file, `~/.config/autoessay/env`, the same way agent-hive does it.
The OpenAlex key, if you add one, goes in the same file. `OPENROUTER_API_KEY` or `OPENALEX_API_KEY` in the environment wins over the file. A `.env` in the folder you run it from is used last.

## If something fails

| Message | What to do |
|---|---|
| `No key yet` | Run `autoessay keys add` |
| `error 401` | The key is wrong or was deleted. Make a new one and add it |
| `error 402` | Add credits, or raise the key's limit |
| `error 429` | The model was busy. With free models: all of them were, or you used up the free requests for the day (50, or 1,000 once you have bought $10 of credit). Try again later |
| `OpenAlex is too busy` | Wait a few minutes, add a free OpenAlex key, or pick the magazine or personal essay style |
| `answered in the wrong format twice` | Run it again. Finished stages stay in the essay's folder |

## More

- [How it works](docs/HOW_IT_WORKS.md)
- [Roadmap](ROADMAP.md)
- [Rules for coding agents](AGENTS.md)
