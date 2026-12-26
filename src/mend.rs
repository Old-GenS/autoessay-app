//! The last fact repair: single sentences the fact check still lists, and words taken from a source without credit.
//!
//! The reviewers can turn down a whole rewrite because the old version reads better, and that must not bring a
//! wrong fact back. So these are fixed one sentence at a time, whatever the reviewers preferred.

use anyhow::Result;
use regex::Regex;

use crate::check::{Claim, at_once, check_section, count_words};
use crate::openrouter::{Ask, OpenRouter};
use crate::panel::Checked;
use crate::request::Request;
use crate::slop::{Change, Polished, about, numbered_lines, sentences, tidy, without_quotes, words};
use crate::write::{Section, join};

/// This many words in a row, the same as in the notes, are someone else's wording.
const BORROWED: usize = 6;
const ROUNDS: usize = 2;

/// A sentence that has to change, exactly as it is in the essay.
#[derive(Clone)]
struct Fault {
    /// Counted from 0.
    section: usize,
    sentence: String,
    why: String,
}

/// Correct or cut each faulty sentence and leave every other one alone. A correction that fails the fact check is
/// undone and gets one more try. What can't be fixed stays listed in the review.
pub fn mend(client: &OpenRouter, request: &Request, notes: &str, thesis: &str, essay: &Checked) -> Result<Polished> {
    let mut essay = essay.clone();
    let mut changes = credit(&mut essay, notes, &request.topic);
    let mut kept: Vec<(String, String)> = Vec::new();
    for round in 1..=ROUNDS {
        let faults = find(&essay);
        if faults.is_empty() {
            return Ok(Polished { essay, changes, kept: Vec::new() });
        }
        let answers = match ask(client, request, notes, &essay, &faults, &kept) {
            Ok(answers) => answers,
            // The first round is worth keeping.
            Err(_) if round > 1 => break,
            Err(error) => return Err(error),
        };
        kept.clear();
        let mut sections: Vec<Section> = essay.iter().map(|(section, _)| section.clone()).collect();
        let mut tried: Vec<(Fault, String)> = Vec::new();
        for (n, fault) in faults.into_iter().enumerate() {
            let text = &mut sections[fault.section].text;
            let new = answers.iter().find(|(number, _)| *number == n + 1).map(|(_, new)| new);
            let refused = match new {
                None => Some("the writer skipped it".to_string()),
                Some(new) => refuse(&fault.sentence, new, text, notes),
            };
            match (new, refused) {
                (Some(new), None) => {
                    *text = tidy(&text.replacen(&fault.sentence, new, 1));
                    tried.push((fault, new.clone()));
                }
                (_, why) => kept.push((fault.sentence, why.unwrap_or_default())),
            }
        }
        let mut checked = at_once(sections.into_iter().zip(&essay).collect(), |(section, before)| {
            if section.text == before.0.text {
                return Ok(before.clone());
            }
            let review = check_section(client, request, notes, thesis, &section)?;
            Ok((section, review))
        })?;
        for (fault, new) in tried {
            let (Section { text, .. }, review) = &mut checked[fault.section];
            let claim = review.unsupported.iter().find(|claim| !new.is_empty() && about(&claim.text, &new));
            if let Some(claim) = claim.filter(|_| text.contains(&new)) {
                kept.push((fault.sentence.clone(), format!("\"{new}\" failed the fact check: {}", claim.why)));
                *text = text.replacen(&new, &fault.sentence, 1);
                review.unsupported.retain(|claim| !about(&claim.text, &new));
                let old = essay[fault.section].1.unsupported.iter().filter(|claim| about(&claim.text, &fault.sentence));
                review.unsupported.extend(old.cloned());
                review.words = count_words(text);
                continue;
            }
            changes.push(Change { old: fault.sentence, new });
        }
        essay = checked;
    }
    // A complaint that only turned up in the last check has had no try, so it is not in `kept`, but it is in the review.
    Ok(Polished { essay, changes, kept })
}

/// Put the source number behind wording that is taken from the notes. Code can do that without changing a word.
fn credit(essay: &mut Checked, notes: &str, topic: &str) -> Vec<Change> {
    let mut changes = Vec::new();
    for (Section { text, .. }, _) in essay {
        let mut paragraphs: Vec<String> = text.split("\n\n").map(str::to_string).collect();
        for paragraph in &mut paragraphs {
            for old in sentences(&paragraph.clone()) {
                let Some((phrase, source)) = borrowed(old, paragraph, notes, topic) else { continue };
                let pattern = phrase.split(' ').map(regex::escape).collect::<Vec<_>>().join(r"[^\p{L}\p{N}]+");
                let Some(found) = Regex::new(&format!("(?i){pattern}")).unwrap().find(old) else { continue };
                let new = format!("{} {source}{}", &old[..found.end()], &old[found.end()..]);
                *paragraph = paragraph.replacen(old, &new, 1);
                changes.push(Change { old: old.to_string(), new });
            }
        }
        *text = paragraphs.join("\n\n");
    }
    changes
}

fn find(essay: &Checked) -> Vec<Fault> {
    let mut faults: Vec<Fault> = Vec::new();
    for (section, (Section { text, .. }, review)) in essay.iter().enumerate() {
        // Each claim goes with the one sentence that fits it best, so a short one nearby isn't blamed too.
        let blamed: Vec<(&Claim, Option<&str>)> = review.unsupported.iter().map(|claim| (claim, best_fit(&claim.text, text))).collect();
        for paragraph in text.split("\n\n") {
            for sentence in sentences(paragraph) {
                let claims = blamed.iter().filter(|(_, blamed)| *blamed == Some(sentence)).map(|(claim, _)| claim);
                let why: Vec<String> = claims.map(|claim| format!("the research doesn't back it up. {}", claim.why)).collect();
                if !why.is_empty() {
                    faults.push(Fault { section, sentence: sentence.to_string(), why: why.join(" Also, ") });
                }
            }
        }
    }
    faults
}

/// The sentence a claim is about.
fn best_fit<'a>(claim: &str, text: &'a str) -> Option<&'a str> {
    let claimed = words(claim);
    let shared = |sentence: &str| {
        let sentence = words(sentence);
        claimed.iter().filter(|word| sentence.contains(word)).count()
    };
    sentences(text).into_iter().filter(|sentence| about(claim, sentence)).max_by_key(|sentence| shared(sentence))
}

/// The longest run of words this sentence shares with a note whose source the paragraph doesn't cite, and that source.
fn borrowed(sentence: &str, paragraph: &str, notes: &str, topic: &str) -> Option<(String, String)> {
    let own = words(&without_quotes(sentence));
    let topic = words(topic).join(" ");
    let mut best: Option<(String, String)> = None;
    for note in notes.lines() {
        let cited = numbers(note);
        let Some(source) = cited.last() else { continue };
        if cited.iter().any(|n| numbers(paragraph).contains(n)) {
            continue;
        }
        // Padded, so that a run only matches whole words.
        let note = format!(" {} ", words(note).join(" "));
        for start in 0..own.len() {
            let run = |length: usize| own[start..start + length].join(" ");
            let same = (BORROWED..=own.len() - start).take_while(|&n| note.contains(&format!(" {} ", run(n)))).last();
            let Some(phrase) = same.map(run).filter(|phrase| !topic.contains(phrase.as_str())) else { continue };
            if best.as_ref().is_none_or(|(longest, _)| phrase.len() > longest.len()) {
                best = Some((phrase, format!("[{source}]")));
            }
        }
    }
    best
}

/// The source numbers in a text.
fn numbers(text: &str) -> Vec<usize> {
    let citation = Regex::new(r"\[\d+(?:\s*,\s*\d+)*\]").unwrap();
    let number = Regex::new(r"\d+").unwrap();
    citation.find_iter(text).flat_map(|found| number.find_iter(found.as_str()).filter_map(|n| n.as_str().parse().ok())).collect()
}

/// How long a correction may be. Crediting a source takes a few words more.
fn most_words(old: &str) -> usize {
    count_words(old) * 5 / 4 + 5
}

/// Why `new` can't take the place of `old`, if it can't. The fact check judges what it says.
fn refuse(old: &str, new: &str, section: &str, notes: &str) -> Option<String> {
    if new.is_empty() {
        let alone = sentences(section).len() < 2;
        return alone.then(|| "it is the only sentence in its section, so it can't be cut".into());
    }
    if count_words(new) > most_words(old) {
        return Some(format!("the correction was {} words, and it can be {} at most", count_words(new), most_words(old)));
    }
    let known = numbers(notes);
    numbers(new).iter().any(|n| !known.contains(n)).then(|| "the correction cited a source that doesn't exist".into())
}

/// One request for all the sentences. Returns each answer with its number, counted from 1. Empty means cut.
fn ask(
    client: &OpenRouter,
    request: &Request,
    notes: &str,
    essay: &Checked,
    faults: &[Fault],
    refused: &[(String, String)],
) -> Result<Vec<(usize, String)>> {
    let list = faults.iter().enumerate().map(|(i, Fault { sentence, why, .. })| {
        let last = refused.iter().find(|(old, _)| old == sentence);
        let last = last.map(|(_, why)| format!("\nYour last try was refused: {why}")).unwrap_or_default();
        format!("{}. {sentence}\nProblem: {why}\nAt most {} words.{last}", i + 1, most_words(sentence))
    });
    let list: Vec<String> = list.collect();
    let sections: Vec<Section> = essay.iter().map(|(section, _)| section.clone()).collect();
    let prompt = format!(
        r#"Research notes, with source numbers:
{notes}{wishes}

This is {what}, written from those notes.

{essay}
These sentences in it need correcting:

{list}

Correct each one with the smallest change that solves its problem, so it still fits between its neighbours. It must still make the same point in the argument, and a question stays the same question. Change nothing else in it, and don't explain. Make a claim no bigger than the notes make it, or drop the part they don't back up. Keep what is right, with its source numbers. A source number has to be the one the notes give. If nothing worth saying is left and the text reads well without the sentence, answer CUT.

Reply with one line per sentence and nothing else: its number, a full stop, and the new sentence or CUT."#,
        wishes = request.wishes(),
        what = request.what(),
        essay = join(&sections),
        list = list.join("\n\n"),
    );
    let reply = client.ask(Ask { models: &client.writer, prompt: &prompt, ..Ask::default() })?.text;
    Ok(numbered_lines(&reply))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::EDITOR;
    use crate::check::Review;
    use serde_json::json;

    const NOTES: &str = "- Shade cools streets by 2C [1]\n- A mayor said \"a tree is more like a pump than a parasol\" [2]";

    /// Mends one section. The checker complains about any sentence with "every town" in it.
    fn run(text: &str, replies: &[&str]) -> (Polished, String) {
        let replies = std::sync::Mutex::new(replies.iter().map(|reply| reply.to_string()).collect::<Vec<_>>());
        let client = OpenRouter::with(move |_, body| {
            let body = body.unwrap();
            let content = if body["models"] == json!([EDITOR]) {
                let wrong = body["messages"].to_string().contains("in every town");
                let claims = if wrong { json!([{"claim": "in every town", "why": "one street was measured"}]) } else { json!([]) };
                json!({"unsupported": claims}).to_string()
            } else {
                replies.lock().unwrap().remove(0)
            };
            Ok((200, json!({"choices": [{"message": {"content": content}}]}).to_string()))
        });
        let section = Section { heading: "H".into(), plan: "P".into(), words: count_words(text), text: text.into() };
        let wrong = text.contains("in every town");
        let claim = Claim { text: "in every town".into(), why: "one street was measured".into() };
        let review = Review {
            unsupported: if wrong { vec![claim] } else { vec![] },
            words: section.words,
            target: section.words,
            figures: 0,
            most_figures: 3,
        };
        let done = mend(&client, &Request::default(), NOTES, "t", &vec![(section, review)]).unwrap();
        let text = done.essay[0].0.text.clone();
        (done, text)
    }

    #[test]
    fn a_claim_the_research_does_not_back_up_is_corrected_or_cut() {
        let text = "Trees matter. Shade cools streets in every town [1]. Plant some.";
        let (done, new) = run(text, &["1. Shade cooled one street [1]."]);
        assert_eq!(new, "Trees matter. Shade cooled one street [1]. Plant some.");
        assert!(done.essay[0].1.unsupported.is_empty() && done.kept.is_empty() && done.changes.len() == 1);
        assert_eq!(run(text, &["1. CUT"]).1, "Trees matter. Plant some.");
    }

    #[test]
    fn a_bad_correction_gets_one_more_try_and_then_the_review_still_lists_it() {
        let text = "Trees matter. Shade cools streets in every town [1].";
        assert_eq!(run(text, &["1. It is cooler in every town [1].", "1. Shade cools [1]."]).1, "Trees matter. Shade cools [1].");
        let (done, new) = run(text, &["1. It is cooler in every town [1].", "1. Shade cools [9]."]);
        assert_eq!(new, text);
        assert_eq!((done.changes.len(), done.kept.len(), done.essay[0].1.unsupported.len()), (0, 1, 1));
    }

    #[test]
    fn a_source_s_words_need_credit() {
        let taken = "A tree is more like a pump than a parasol.";
        let (done, new) = run(taken, &[]);
        assert_eq!((new.as_str(), done.changes.len()), ("A tree is more like a pump than a parasol [2].", 1));
        for fine in [
            "\"A tree is more like a pump than a parasol\", said a mayor.",
            "A tree is more like a pump than a parasol, said a mayor [2].",
            "A tree is like a pump.",
        ] {
            assert_eq!(run(fine, &[]).1, fine);
        }
    }

    #[test]
    fn a_short_sentence_nearby_is_not_blamed() {
        let text = "It is. Shade is what cools it in every town [1]. Is it?";
        assert_eq!(best_fit("Shade is what cools it in every town", text), Some("Shade is what cools it in every town [1]."));
    }

    #[test]
    fn an_essay_with_nothing_wrong_costs_nothing() {
        assert!(run("Shade cools streets [1].", &[]).0.changes.is_empty());
    }
}
