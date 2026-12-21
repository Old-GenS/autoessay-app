# autoessay

Researches, drafts, scores and revises essays through OpenRouter.

    uv run autoessay keys add # paste your OpenRouter key: it is tested, then saved
    uv run autoessay check    # make real calls to prove OpenRouter works
    uv run autoessay write "Why cities should plant more trees" --words 800
    uv run pytest             # offline tests

## Where the key lives

Same as agent-hive: one private file, `~/.config/autoessay/env`, on every
machine. The command line and the app window (step 5) both use it, so end users
paste their key into the app once. No Keychain. `OPENROUTER_API_KEY` in the
environment wins over the file, and a `.env` in this folder is the last resort.

## Order of work

Each step has to work with real OpenRouter answers before the next one starts.

1. Connection (`autoessay check`)
2. Topic to finished draft: research with web sources, outline, sections, `essay.md`
3. A second model scores each section, and weak ones are rewritten
4. Style profiles, source checking, reader panel
5. App window
