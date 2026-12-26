//! Finds the patterns that make writing sound like AI, and has only those sentences rewritten.
//!
//! Code does the finding, because models are poor judges of it.

use anyhow::Result;
use regex::Regex;

use crate::check::{Claim, at_once, check_section, count_words};
use crate::openrouter::{Ask, OpenRouter};
use crate::panel::Checked;
use crate::request::Request;
use crate::write::{Section, join};

/// An essay may have one contrast and one dash for this many words. More than that is a habit.
const WORDS_PER_HABIT: usize = 400;

/// One is too many. The first part is a pattern and the second is what the writer is told.
const NEVER: &[(&str, &str)] = &[
    (
        r"(?i)\b(?:delv(?:e|es|ed|ing)|tapestry|multifaceted|ever-(?:evolving|changing)|game-chang(?:er|ing)|seamless(?:ly)?|pivotal|crucial(?:ly)?|myriad|plethora|showcas(?:e|es|ed|ing)|underscor(?:e|es|ed|ing)|testament to|paradigm shift|double-edged sword|(?:rapidly|changing|evolving|digital|current|modern) landscape|landscape of|realm of|moreover|furthermore)\b",
        "a stock word (\"{}\"). Say it in plain words.",
    ),
    (
        r"(?i)\b(?:it is (?:important|worth|crucial) (?:to|noting)|it's worth noting|in conclusion|in summary|to sum up|at its core|at the end of the day|when it comes to|in today's|the data tells? the story|deserves a direct answer)\b",
        "a stock phrase (\"{}\"). Cut it and make the point.",
    ),
    (
        r"(?i)\b(?:(?:no|neither|these) sources? (?:here|show|shows|measure|measures|say|says)|the evidence (?:here|tracks)|the (?:research )?notes (?:show|say)|the available (?:sources|evidence)|supports? the (?:thesis|objection|claim))\b",
        "talk about the research behind the essay (\"{}\"). Make the point about the subject itself, or cut it.",
    ),
    (
        r"(?i), (?:highlighting|underlining|reflecting|emphasi[sz]ing|signal+ing|cementing|illustrating|demonstrating|marking|solidifying)\b",
        "a comment tacked on the end (\"{}\"). Say what it means as a statement of its own, or cut it.",
    ),
    (
        r"\b(?:The|So the|And the|But the) (?:result|answer|catch|upshot|lesson|problem|reason|twist|takeaway)\?",
        "a question asked only to answer it (\"{}\"). Just say it.",
    ),
];

/// Fine now and then.
const CONTRAST: &str = r"(?ix)
    \brather\ than\b
  | \bnot\ (?:just|only|merely|simply|so\ much)\b
  | \b(?:is|was|are|were|do|does|did|has|have)(?:\ not|n['’]t)\b[^.;:]{1,80}[;,.:—]\s*(?:it|they|but|instead)\b
  | \bso\ much\ as\b
  | ,\ not\ [^,.;]{2,60}[.;]
  | \bless\ (?:about|a|an)\ [^.;]{2,60}\ than\b";
const DASH: &str = r"—|\s–\s";

/// A sentence that needs rewriting, exactly as it is in the essay.
#[derive(Clone, Debug, PartialEq)]
pub struct Flag {
    /// Counted from 0.
    pub section: usize,
    pub sentence: String,
    pub why: String,
}

/// Every sentence that sounds like AI, in the essay's order.
pub fn find(sections: &[Section], topic: &str) -> Vec<Flag> {
    let never: Vec<(Regex, &str)> = NEVER.iter().map(|(p, why)| (Regex::new(p).unwrap(), *why)).collect();
    let (contrast, dash) = (Regex::new(CONTRAST).unwrap(), Regex::new(DASH).unwrap());
    let words: usize = sections.iter().map(|section| count_words(&section.text)).sum();
    let allowed = (words / WORDS_PER_HABIT).max(1);
    let (mut contrasts, mut dashes) = (0, 0);
    let topic = topic.to_lowercase();

    let mut flags = Vec::new();
    for (section, Section { text, .. }) in sections.iter().enumerate() {
        for sentence in sentences(text) {
            // What someone else said is not ours to reword.
            let own = without_quotes(sentence);
            let mut why = Vec::new();
            for (pattern, advice) in &never {
                // A word from the topic is the subject, not filler.
                let found = pattern.find_iter(&own).find(|found| !topic.contains(&found.as_str().to_lowercase()));
                if let Some(found) = found {
                    why.push(advice.replace("{}", found.as_str().trim_start_matches(", ")));
                }
            }
            if contrast.is_match(&own) {
                contrasts += 1;
                if contrasts > allowed {
                    why.push("yet another contrast, like \"X rather than Y\" or \"not X but Y\". Say only what is true.".into());
                }
            }
            if dash.is_match(&own) {
                dashes += 1;
                if dashes > allowed {
                    why.push("yet another dash. Use a comma, a full stop or brackets.".into());
                }
            }
            if !why.is_empty() {
                flags.push(Flag { section, sentence: sentence.to_string(), why: why.join(" Also ") });
            }
        }
    }
    flags
}

/// The sentences of a text, each exactly as written, with the citation after its full stop if it has one.
pub(crate) fn sentences(text: &str) -> Vec<&str> {
    let end = Regex::new(r#"[.!?]["”’)]*(?:\s*\[[\d,\s]+\])*(\s+)["“‘(]*[\p{Lu}\d]"#).unwrap();
    let short = Regex::new(r"(?:\b(?:Dr|Mr|Mrs|Ms|Prof|St|vs|etc|e\.g|i\.e|al|No|Fig)|\b\p{Lu})\.$|^(?:The|So the|And the|But the) \w+\?$").unwrap();
    let mut found = Vec::new();
    for paragraph in text.split("\n\n") {
        let (mut start, mut from) = (0, 0);
        while let Some(stop) = end.captures_at(paragraph, from) {
            let gap = stop.get(1).unwrap();
            from = gap.end();
            // "Dr. Smith" and "U.S. Senate" are not the end of a sentence. "The answer?" needs its answer.
            if !short.is_match(&paragraph[start..gap.start()]) {
                found.push(paragraph[start..gap.start()].trim());
                start = gap.end();
            }
        }
        found.push(paragraph[start..].trim());
    }
    found.retain(|sentence| !sentence.is_empty());
    found
}

pub(crate) fn without_quotes(text: &str) -> String {
    Regex::new(r#""[^"]*"|“[^”]*”"#).unwrap().replace_all(text, "\"\"").into_owned()
}

/// Everything in a sentence that has to survive a rewrite: source numbers, figures and quotes.
fn facts(text: &str) -> Vec<String> {
    let fact = Regex::new(r#""[^"]*"|“[^”]*”|\d[\d,.]*"#).unwrap();
    let mut facts: Vec<String> =
        fact.find_iter(text).map(|found| found.as_str().trim_end_matches([',', '.']).to_string()).collect();
    facts.sort();
    facts
}

/// Why `new` can't take the place of `old`, if it can't: it needs the same facts, about the same length, and no
/// slop of its own.
fn refuse(old: &str, new: &str, topic: &str) -> Option<String> {
    if new.is_empty() {
        return (!facts(old).is_empty()).then(|| "it has facts in it, so it can't be cut".into());
    }
    if facts(old) != facts(new) {
        return Some("the rewrite changed a number, quote or source".into());
    }
    if count_words(new) > count_words(old) * 5 / 4 + 3 {
        return Some("the rewrite was too long".into());
    }
    if count_words(new) * 3 < count_words(old) {
        return Some("the rewrite was too short".into());
    }
    let own = without_quotes(new);
    let habit = |pattern: &str| Regex::new(pattern).unwrap().is_match(&own);
    if habit(CONTRAST) {
        return Some("the rewrite was still a contrast like \"X rather than Y\" or \"not X but Y\"".into());
    }
    if habit(DASH) {
        return Some("the rewrite still had a dash".into());
    }
    let alone = Section { heading: String::new(), plan: String::new(), words: 0, text: new.to_string() };
    find(&[alone], topic).pop().map(|flag| format!("the rewrite had {}", flag.why))
}

/// The words of a text in lower case, without punctuation.
pub(crate) fn words(text: &str) -> Vec<String> {
    let word = Regex::new(r"[\p{L}\p{N}]+").unwrap();
    word.find_iter(&text.to_lowercase()).map(|word| word.as_str().to_string()).collect()
}

/// Whether the checker's claim is about this sentence. It is asked for exact words but may trim or shorten them.
pub(crate) fn about(claim: &str, sentence: &str) -> bool {
    let (claim, sentence) = (words(claim), words(sentence));
    let shared = claim.iter().filter(|word| sentence.contains(word)).count();
    !claim.is_empty() && shared * 3 >= claim.len().min(sentence.len()) * 2
}

/// A sentence and what took its place. Empty means it was cut.
pub struct Change {
    pub old: String,
    pub new: String,
}

pub struct Polished {
    pub essay: Checked,
    pub changes: Vec<Change>,
    /// Flagged sentences that stayed as they were, and why.
    pub kept: Vec<(String, String)>,
}

/// Rewrite the flagged sentences and leave every other one alone. A refused rewrite gets one more try, and one
/// that breaks a fact is undone.
pub fn polish(
    client: &OpenRouter,
    request: &Request,
    notes: &str,
    thesis: &str,
    essay: &Checked,
) -> Result<Polished> {
    let mut sections: Vec<Section> = essay.iter().map(|(section, _)| section.clone()).collect();
    let mut left: Vec<(Flag, String)> =
        find(&sections, &request.topic).into_iter().map(|flag| (flag, "the writer skipped it".to_string())).collect();
    let mut changes: Vec<(usize, Change)> = Vec::new();
    for again in [false, true] {
        if left.is_empty() {
            break;
        }
        let answers = match rewrite(client, request, &sections, &left, again) {
            Ok(answers) => answers,
            // The first try is worth keeping.
            Err(_) if again => break,
            Err(error) => return Err(error),
        };
        let mut refused = Vec::new();
        for (n, (flag, why)) in left.into_iter().enumerate() {
            let Some(new) = answers.iter().find(|(number, _)| *number == n + 1).map(|(_, new)| new) else {
                refused.push((flag, why));
                continue;
            };
            if let Some(why) = refuse(&flag.sentence, new, &request.topic) {
                refused.push((flag, why));
                continue;
            }
            let text = &mut sections[flag.section].text;
            *text = tidy(&text.replacen(&flag.sentence, new, 1));
            changes.push((flag.section, Change { old: flag.sentence, new: new.clone() }));
        }
        left = refused;
    }
    let mut kept: Vec<(String, String)> = left.into_iter().map(|(flag, why)| (flag.sentence, why)).collect();

    let mut checked = at_once(sections.into_iter().zip(essay).collect(), |(section, before)| {
        if section.text == before.0.text {
            return Ok(before.clone());
        }
        let review = check_section(client, request, notes, thesis, &section)?;
        Ok((section, review))
    })?;
    // The rest of the text is what it was, so only a problem with a new sentence counts against the rewrite.
    changes.retain(|(section, change)| {
        let (Section { text, .. }, review) = &mut checked[*section];
        let before = &essay[*section].1.unsupported;
        let bad = |claim: &Claim| {
            about(&claim.text, &change.new) && !before.iter().any(|old| about(&old.text, &change.old))
        };
        let Some(claim) = review.unsupported.iter().find(|claim| bad(claim)) else { return true };
        if change.new.is_empty() || !text.contains(&change.new) {
            return true;
        }
        kept.push((change.old.clone(), format!("the rewrite failed the fact check: {}", claim.why)));
        *text = text.replacen(&change.new, &change.old, 1);
        // A rewrite says the same thing, so the old sentence probably has the problem too. The review has to say so.
        for claim in review.unsupported.iter_mut().filter(|claim| bad(claim)) {
            claim.text = change.old.clone();
        }
        review.words = count_words(text);
        false
    });
    let changes = changes.into_iter().map(|(_, change)| change).collect();
    Ok(Polished { essay: checked, changes, kept })
}

/// One request for all the sentences. Returns each answer with its number, counted from 1. Empty means cut.
fn rewrite(
    client: &OpenRouter,
    request: &Request,
    sections: &[Section],
    flags: &[(Flag, String)],
    again: bool,
) -> Result<Vec<(usize, String)>> {
    let list = flags.iter().enumerate().map(|(i, (flag, refused))| {
        let refused = if again { format!("\nYour last try was refused: {refused}.") } else { String::new() };
        format!("{}. {}\nProblem: {}{refused}", i + 1, flag.sentence, flag.why)
    });
    let list: Vec<String> = list.collect();
    let prompt = format!(
        r#"This is {what}.

{essay}
These sentences from it sound like AI wrote them:

{list}

Rewrite each one so it says the same thing plainly and still fits between its neighbours. Keep every number, quote and source number like [2] exactly as it is. Add no new facts and change no meaning. Use no dashes, and no "rather than" or "not X but Y": to lose a contrast, state only the half that matters. If a sentence adds nothing and has no number, quote or source number, answer CUT.

Reply with one line per sentence and nothing else: its number, a full stop, and the new sentence or CUT."#,
        what = request.what(),
        essay = join(sections),
        list = list.join("\n\n"),
    );
    let reply = client.ask(Ask { models: &client.writer, prompt: &prompt, ..Ask::default() })?.text;
    Ok(numbered_lines(&reply))
}

/// Each numbered line of a reply with its number. "CUT" is an empty sentence.
pub(crate) fn numbered_lines(reply: &str) -> Vec<(usize, String)> {
    let line = Regex::new(r"(?m)^\s*(\d+)[.)]\s+(.+?)\s*$").unwrap();
    let read = |found: regex::Captures| {
        let new = if found[2].trim_end_matches('.') == "CUT" { "" } else { &found[2] };
        Some((found[1].parse().ok()?, new.to_string()))
    };
    line.captures_iter(reply).filter_map(read).collect()
}

/// Close the gap a cut sentence leaves.
pub(crate) fn tidy(text: &str) -> String {
    let paragraphs = text.split("\n\n").map(|p| p.trim().replace("  ", " "));
    paragraphs.filter(|p| !p.is_empty()).collect::<Vec<_>>().join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::EDITOR;
    use crate::check::Review;
    use serde_json::json;

    fn section(text: &str) -> Section {
        Section { heading: "H".into(), plan: "P".into(), words: count_words(text), text: text.into() }
    }

    fn flagged(text: &str) -> Vec<String> {
        find(&[section(text)], "the landscape of Kent").into_iter().map(|flag| flag.sentence).collect()
    }

    #[test]
    fn sentences_are_split_where_they_end() {
        let text = "Dr. Smith left the U.S. Senate in 2020 [1]. \"Why?\" she asked. It rose 3.5%.[2] Then it fell.\n\nNew one";
        assert_eq!(
            sentences(text),
            ["Dr. Smith left the U.S. Senate in 2020 [1].", "\"Why?\" she asked.", "It rose 3.5%.[2]", "Then it fell.", "New one"]
        );
    }

    #[test]
    fn stock_words_are_always_flagged_but_not_in_quotes_or_the_topic() {
        for bad in [
            "Trees are pivotal to cities.",
            "No source here measures prompting at work.",
            "This supports the thesis because the cut came with full pay.",
            "Sales fell, highlighting the need for change.",
            "The answer? More trees.",
        ] {
            assert_eq!(flagged(bad), [bad]);
        }
        for good in [
            "She called trees \"pivotal to cities\" [1].",
            "The landscape of Kent is flat.",
            "He did not go to work.",
            "The survey was not large, and few answered.",
            "Prices rose between 2010–2015.",
        ] {
            assert!(flagged(good).is_empty(), "{good}");
        }
    }

    #[test]
    fn a_habit_is_flagged_only_after_the_first() {
        let text = "It is a craft rather than a trick. The work did not vanish; it moved. \
                    Trees help — a lot. They cost little — very little. This is judgement, not phrasing.";
        assert_eq!(
            flagged(text),
            ["The work did not vanish; it moved.", "They cost little — very little.", "This is judgement, not phrasing."]
        );
    }

    #[test]
    fn a_rewrite_keeps_the_facts_and_brings_no_slop() {
        let old = "In 2024 it was pivotal, and \"huge\", for 40% of staff [2].";
        let ok = |new| refuse(old, new, "t").is_none();
        assert!(ok("In 2024 it mattered, and was \"huge\", for 40% of staff [2]."));
        assert!(!ok("In 2024 it mattered, and was \"huge\", for 41% of staff [2]."), "a changed figure");
        assert!(!ok("In 2024 it mattered, and was \"huge\", for 40% of staff."), "a lost source");
        assert!(!ok("In 2024 it was \"huge\" rather than small for 40% of staff [2]."), "new slop");
        assert!(!ok(""), "facts can't be cut");
        assert!(refuse("No source here measures it.", "", "t").is_none());
    }

    /// Polishes two sections, answering each request for rewrites in turn. The checker finds a problem with
    /// "Plan for wrong heat" and, always, one with "Keep that", which nobody changed.
    fn run(replies: &[&str]) -> (Polished, String) {
        let replies = std::sync::Mutex::new(replies.iter().map(|reply| reply.to_string()).collect::<Vec<_>>());
        let client = OpenRouter::with(move |_, body| {
            let body = body.unwrap();
            let content = if body["models"] == json!([EDITOR]) {
                let mut claims = vec![json!({"claim": "Keep that.", "why": "noise"})];
                if body["messages"].to_string().contains("wrong heat") {
                    claims.push(json!({"claim": "Plan for wrong heat", "why": "not in the notes"}));
                }
                json!({"unsupported": claims}).to_string()
            } else {
                replies.lock().unwrap().remove(0)
            };
            Ok((200, json!({"choices": [{"message": {"content": content}}]}).to_string()))
        });
        let sections = [
            section("Shade is pivotal in towns [1]. Keep this. No source here measures it."),
            section("Heat is crucial to plan for [2]. Keep that."),
        ];
        let review = |s: &Section| Review { unsupported: vec![], words: s.words, target: s.words, figures: 0, most_figures: 3 };
        let essay: Checked = sections.into_iter().map(|s| (s.clone(), review(&s))).collect();
        let polished = polish(&client, &Request::default(), "n", "t", &essay).unwrap();
        let texts: Vec<_> = polished.essay.iter().map(|(section, _)| section.text.clone()).collect();
        (polished, texts.join(" | "))
    }

    #[test]
    fn only_flagged_sentences_change_and_a_complaint_about_the_rest_undoes_nothing() {
        let (done, text) = run(&["1. Shade matters in towns [1].\n2. CUT\n3. Plan for heat [2].\n9. Extra."]);
        assert_eq!(text, "Shade matters in towns [1]. Keep this. | Plan for heat [2]. Keep that.");
        assert_eq!((done.changes.len(), done.kept.len()), (3, 0));
        assert_eq!(done.essay[1].1.unsupported.len(), 1, "the complaint still reaches the review");
    }

    #[test]
    fn a_refused_rewrite_gets_one_more_try() {
        let (done, text) = run(&["1. Shade matters in towns.\n2. CUT\n3. Plan for heat [2].", "1. Shade matters in towns [1]."]);
        assert!(text.starts_with("Shade matters in towns [1]. Keep this. |"));
        assert_eq!((done.changes.len(), done.kept.len()), (3, 0));

        let (done, _) = run(&["1. Shade matters in towns.\n2. CUT\n3. Plan for heat [2].", "Sorry."]);
        assert_eq!(done.changes.len(), 2);
        assert!(done.kept[0].1.contains("changed a number"), "{:?}", done.kept);
    }

    #[test]
    fn a_rewrite_that_breaks_a_fact_is_undone_alone() {
        let (done, text) = run(&["1. Shade matters in towns [1].\n2. CUT\n3. Plan for wrong heat [2]."]);
        assert_eq!(text, "Shade matters in towns [1]. Keep this. | Heat is crucial to plan for [2]. Keep that.");
        assert_eq!(done.kept, [("Heat is crucial to plan for [2].".into(), "the rewrite failed the fact check: not in the notes".into())]);
        let claims: Vec<_> = done.essay[1].1.unsupported.iter().map(|claim| claim.text.as_str()).collect();
        assert_eq!(claims, ["Keep that.", "Heat is crucial to plan for [2]."], "the reader still hears about it");
    }
}
