# Rules for coding agents

Read `README.md`, `docs/HOW_IT_WORKS.md` and `ROADMAP.md` first. They are short.

## How to work here

- Build only what was asked for. No extra options, fallbacks, platforms or features.
- Fix what is broken before adding anything new. Take roadmap steps in order, one at a time.
- Passing tests don't prove it works, because they use fake answers. Before you say something works,
  run it against the real OpenRouter and read the output.
- This is a fresh start. Don't open, copy or port code from the old `Old-GenS/autoessay` repo.
- Build and test on the machine you're on first. Use the GitHub workflow (`.github/workflows/build.yml`)
  for any system you can't reach.
- Say plainly what you did not check.

## Keys

- The key is stored the way agent-hive does it: `~/.config/autoessay/env`. The command line and the
  app window share that file. Don't use the Keychain.
- Never print, log or commit a key, or ask for one in chat. The user runs `autoessay keys add`.

## Code

- Rust only, no Python. The app's window is plain HTML, CSS and JavaScript with no build step.
- The app and the command line must share the code in `src/`. Don't copy logic into `app/`.
- Only `openrouter.rs` talks to OpenRouter. Check its current docs before changing a request.
- The writer and the editor must be different models.
- Never hide a failure. Stop with OpenRouter's own message, or list the problem in `review.md`.
- A source must come from the web search. Never let a model supply its own.
- Keep the docs true. Update them in the same change as the code.

## Commands

    cargo test --workspace                            # offline
    cargo clippy --workspace --all-targets            # keep it clean
    cd app && npx @tauri-apps/cli@2 dev               # run the desktop app
    cargo run -- check                                # real calls, a fraction of a cent
    cargo test --test planted_errors -- --ignored     # real, about a cent: does the check catch errors?
    cargo run -- write "topic" --words 500            # real, about 6 cents and 11 minutes. Add --writer free --reviewer free for $0

The user picked the default models. Don't change them unasked. Never spend the user's credit on a test
without telling them the price and getting a yes.
