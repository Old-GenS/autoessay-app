# How it works

| Stage | Model | What happens |
|---|---|---|
| Research | Editor | Up to 3 web searches and 15 pages. Notes keep one fact per bullet with its URL |
| Outline | Editor | A title, a thesis and 3 to 6 sections, with word counts scaled to the request |
| Draft | Writer | One section at a time, each seeing what is already written |
| Check | Editor | Every section is compared with the notes and scored |
| Rewrite | Writer | Weak sections are rewritten once, checked again, and the better version is kept |
| Finish | None | Citations are renumbered in reading order and unused sources are dropped |

The writer is `deepseek/deepseek-v4.1-flash` and the editor is `xiaomi/mimo-v2.6-pro`. They are set
at the top of `src/lib.rs`. They are different models so that nothing grades its own work.

## Keeping facts honest

- If the web search finds no sources, the run stops. It never writes from memory instead.
- A URL in the notes that the search did not return is marked "do not use".
- A citation number that is not in the source list is removed.
- The check lists any statement the notes don't support, and any wrong source number.

A section needs a rewrite if it has an unsupported claim, scores under 4 out of 5 for argument or
writing, or misses its word count by more than 20%.

## Limits

- Research reads the excerpts the search returns, not always whole pages.
- The check compares the essay with the notes, not with the original pages. If the notes misread a
  page, the check won't notice.
- There is one rewrite. Whatever is still wrong is listed in `review.md`.

## The code

| File | Job |
|---|---|
| `main.rs` | Commands |
| `lib.rs` | Model names |
| `key.rs` | Finds and saves the key |
| `openrouter.rs` | The only code that talks to OpenRouter |
| `write.rs` | Research, outline, draft, sources |
| `check.rs` | Check, rewrite, review |
| `app/src/main.rs` | The desktop app's commands (Tauri) |
| `app/ui/app.js` | The app's screens |
| `app/ui/essay.js` | Shows an essay with its sources and problems. It reads the format of `essay.md` and `review.md`, so change them together |

Everything is Rust. `src/` is a library. The command line and the desktop app are both thin layers over it.
