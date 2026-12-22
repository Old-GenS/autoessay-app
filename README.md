# autoessay

Give it a topic. It researches the web, plans an argument, writes the essay, checks every section
against its sources, and rewrites the weak ones. You get a Markdown essay with linked sources.

It uses AI models through [OpenRouter](https://openrouter.ai). A 500 to 900 word essay costs about
5 cents and takes 3 to 5 minutes.

## The app

You need [Rust](https://rustup.rs) and [Node](https://nodejs.org) to build it:

    cd app && npx @tauri-apps/cli@2 build

The installer lands in `target/release/bundle/`. Open the app, paste an
[OpenRouter key](https://openrouter.ai/keys) once, type a topic, and watch it write. In the finished
essay, sources sit beside the section that uses them, and anything that failed its check is marked
in yellow with the reason. **Save a copy** exports it as Markdown.

The app keeps its essays in `~/Library/Application Support/io.github.old-gens.autoessay/essays/` on a
Mac. It uses the same key as the command line.

## The command line

    cargo install --path .       # puts the autoessay command on your machine
    autoessay keys add           # paste your key: it is tested, then saved
    autoessay check              # both models answer a real question

    autoessay write "Should cities make public transport free" --words 800

Without `--words` it aims for 1000. Each essay gets its own folder in `essays/`, inside the folder you run it from:

| File | What it is |
|---|---|
| `essay.md` | The finished essay |
| `review.md` | Scores for each section, and any problem still left |
| `research.md` | The notes and every source found |
| `outline.md` | The thesis and the plan |
| `draft.md` | The sections before checking and rewriting |

Read `review.md` before you use an essay. A section can still have a problem after its rewrite, and
that file says so.

## Where the key lives

In one private file, `~/.config/autoessay/env`, the same way agent-hive does it.
`OPENROUTER_API_KEY` in the environment wins over the file. A `.env` in the folder you run it from is used last.

## If something fails

| Message | What to do |
|---|---|
| `No key yet` | Run `autoessay keys add` |
| `error 401` | The key is wrong or was deleted. Make a new one and add it |
| `error 402` | Add credits, or raise the key's limit |
| `error 429` | Wait a minute and try again |
| `answered in the wrong format twice` | Run it again. Finished stages stay in the essay's folder |

## More

- [How it works](docs/HOW_IT_WORKS.md)
- [Roadmap](ROADMAP.md)
- [Rules for coding agents](AGENTS.md)
