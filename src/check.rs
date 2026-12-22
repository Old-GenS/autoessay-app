//! A second model checks each section against the notes. Weak sections get one rewrite.

use std::cmp::Reverse;
use std::thread;

use anyhow::{Context, Result, ensure};
use regex::Regex;
use serde_json::{Value, json};

use crate::openrouter::{Ask, OpenRouter};
use crate::write::{Section, VOICE};
use crate::{EDITOR, WRITER};

/// Out of 5.
const PASS_SCORE: i64 = 4;
/// A section may miss its word count by this much.
const LENGTH_SLACK: f64 = 0.2;

pub struct Claim {
    pub text: String,
    pub why: String,
}

pub struct Review {
    pub unsupported: Vec<Claim>,
    pub argument: i64,
    pub writing: i64,
    pub advice: String,
    pub words: usize,
    pub target: usize,
}

impl Review {
    pub fn problems(&self) -> Vec<String> {
        let mut found: Vec<String> = self
            .unsupported
            .iter()
            .map(|claim| format!("Not backed by its source: \"{}\" ({})", claim.text, claim.why))
            .collect();
        if self.argument < PASS_SCORE || self.writing < PASS_SCORE {
            found.push(format!(
                "Argument {}/5, writing {}/5: {}",
                self.argument, self.writing, self.advice
            ));
        }
        if self.words.abs_diff(self.target) as f64 > self.target as f64 * LENGTH_SLACK {
            found.push(format!("It is {} words and should be about {}.", self.words, self.target));
        }
        found
    }

    /// Lower is better. Wrong facts matter more than anything else.
    fn rank(&self) -> impl Ord + use<> {
        let miss = self.words.abs_diff(self.target);
        let scores = Reverse(self.argument + self.writing);
        (self.unsupported.len(), self.problems().len(), scores, miss)
    }
}

/// Words in the text, not counting citations like [2].
pub fn count_words(text: &str) -> usize {
    Regex::new(r"\[[\d,\s]+\]").unwrap().replace_all(text, "").split_whitespace().count()
}

pub fn check_section(client: &OpenRouter, notes: &str, thesis: &str, section: &Section) -> Result<Review> {
    let Section { heading, text, words, .. } = section;
    let prompt = format!(
        r#"Research notes, with source numbers:
{notes}

The essay's thesis: {thesis}

Section "{heading}":
{text}

Check this section as a strict fact checker and editor.
1. Go through every statistic, study, quote and factual statement. List it as unsupported if the notes don't say it, if a number or detail differs from the notes, if it claims more than the notes do, or if it cites a source number other than the one the notes give. The author's own reasoning and opinions need no source, so don't list those.
2. Score the argument and the writing from 1 (poor) to 5 (excellent). 4 means ready to publish.
3. In one or two sentences, give the most useful advice for improving it.

Reply with only this JSON: {{"unsupported": [{{"claim": "exact words from the section", "why": "..."}}], "argument": 4, "writing": 4, "advice": "..."}}"#
    );
    client.ask_json(EDITOR, &prompt, schema(), |reply| {
        let score = |name: &str| -> Result<i64> {
            let score = reply[name].as_f64().with_context(|| format!("no {name} score"))? as i64;
            ensure!((1..=5).contains(&score), "the {name} score is not between 1 and 5");
            Ok(score)
        };
        let string = |value: &Value| value.as_str().map(str::to_string).context("missing text");
        let claims = reply["unsupported"].as_array().context("no unsupported list")?;
        Ok(Review {
            unsupported: claims
                .iter()
                .map(|claim| Ok(Claim { text: string(&claim["claim"])?, why: string(&claim["why"])? }))
                .collect::<Result<_>>()?,
            argument: score("argument")?,
            writing: score("writing")?,
            advice: string(&reply["advice"])?,
            words: count_words(text),
            target: *words,
        })
    })
}

fn schema() -> Value {
    let text = json!({"type": "string"});
    let claim = json!({
        "type": "object",
        "properties": {"claim": text, "why": text},
        "required": ["claim", "why"],
        "additionalProperties": false,
    });
    json!({
        "type": "object",
        "properties": {
            "unsupported": {"type": "array", "items": claim},
            "argument": {"type": "integer"},
            "writing": {"type": "integer"},
            "advice": text,
        },
        "required": ["unsupported", "argument", "writing", "advice"],
        "additionalProperties": false,
    })
}

fn rewrite(client: &OpenRouter, notes: &str, thesis: &str, section: &Section, review: &Review) -> Result<String> {
    let Section { heading, text, words, .. } = section;
    let problems = review.problems().join("\n- ");
    let prompt = format!(
        r#"Research notes:
{notes}

The essay's thesis: {thesis}

Section "{heading}":
{text}

Problems to fix:
- {problems}

Rewrite the section to fix every problem. Correct an unsupported claim to match the notes, or cut it. Keep what already works, including its place in the argument. Aim for {words} words. Return just the paragraphs, with no heading."#
    );
    let ask = Ask { model: WRITER, system: Some(VOICE), prompt: &prompt, ..Ask::default() };
    Ok(client.ask(ask)?.text.trim().to_string())
}

/// Check every section, rewrite the weak ones once, and keep whichever version is better.
pub fn improve(
    client: &OpenRouter,
    notes: &str,
    thesis: &str,
    sections: Vec<Section>,
    step: &dyn Fn(&str),
) -> Result<Vec<(Section, Review)>> {
    step("Checking every section against the research");
    let checked = at_once(sections, |section| {
        let review = check_section(client, notes, thesis, &section)?;
        Ok((section, review))
    })?;

    let weak = checked.iter().filter(|(_, review)| !review.problems().is_empty()).count();
    if weak == 0 {
        return Ok(checked);
    }
    step(&format!("Rewriting {weak} of {} sections", checked.len()));
    at_once(checked, |(section, review)| {
        if review.problems().is_empty() {
            return Ok((section, review));
        }
        let text = rewrite(client, notes, thesis, &section, &review)?;
        let second = Section { text, ..section.clone() };
        let second_review = check_section(client, notes, thesis, &second)?;
        if second_review.rank() < review.rank() {
            return Ok((second, second_review));
        }
        Ok((section, review))
    })
}

/// Do the job for every item at the same time, keeping their order.
fn at_once<T: Send, R: Send>(items: Vec<T>, job: impl Fn(T) -> Result<R> + Sync) -> Result<Vec<R>> {
    let job = &job;
    thread::scope(|scope| {
        let running: Vec<_> = items.into_iter().map(|item| scope.spawn(move || job(item))).collect();
        running.into_iter().map(|thread| thread.join().expect("a worker thread crashed")).collect()
    })
}

/// review.md: the final scores and anything still wrong.
pub fn report(checked: &[(Section, Review)]) -> String {
    let mut out = String::from("# Review\n");
    for (section, review) in checked {
        let problems = match review.problems() {
            none if none.is_empty() => "No problems found.".to_string(),
            some => format!("- {}", some.join("\n- ")),
        };
        out += &format!(
            "\n## {}\n\nArgument {}/5, writing {}/5, {} words (target {})\n\n{problems}\n",
            section.heading, review.argument, review.writing, review.words, review.target
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    fn review(unsupported: &[&str]) -> Value {
        let claims: Vec<Value> =
            unsupported.iter().map(|why| json!({"claim": "x", "why": why})).collect();
        json!({"unsupported": claims, "argument": 4, "writing": 4, "advice": "Fine."})
    }

    /// Runs `improve` on one 10-word section. Returns the kept section, review and rewrite prompts.
    fn run(text: &str, reviews: Vec<Value>) -> (Section, Review, Vec<String>) {
        let reviews = Mutex::new(reviews);
        let prompts = Arc::new(Mutex::new(Vec::new()));
        let seen = prompts.clone();
        let client = OpenRouter::with(move |_, body| {
            let body = body.unwrap();
            let content = if body["model"] == EDITOR {
                reviews.lock().unwrap().remove(0).to_string()
            } else {
                seen.lock().unwrap().push(body["messages"][1]["content"].to_string());
                "new ".repeat(10)
            };
            Ok((200, json!({"choices": [{"message": {"content": content}}]}).to_string()))
        });
        let section = Section { heading: "H".into(), plan: "P".into(), words: 10, text: text.into() };
        let (section, review) = improve(&client, "notes", "thesis", vec![section], &|_| ()).unwrap().remove(0);
        let prompts = prompts.lock().unwrap().clone();
        (section, review, prompts)
    }

    #[test]
    fn weak_sections_are_rewritten_once_and_the_better_version_kept() {
        let old = "old ".repeat(10);
        let wrong = || review(&["the notes say 9%"]);

        let (section, _, rewrites) = run(&old, vec![review(&[])]);
        assert!(section.text.starts_with("old") && rewrites.is_empty(), "a good section is left alone");

        let (section, _, rewrites) = run(&old, vec![wrong(), review(&[])]);
        assert!(section.text.starts_with("new"), "a better rewrite is used");
        assert!(rewrites.len() == 1 && rewrites[0].contains("the notes say 9%"));

        let (section, kept, _) = run(&old, vec![wrong(), review(&["a", "b"])]);
        assert!(section.text.starts_with("old"), "a worse rewrite is thrown away");
        assert_eq!(kept.unsupported.len(), 1);
    }

    #[test]
    fn a_section_far_off_its_length_is_a_problem() {
        let (_, kept, rewrites) = run(&"old ".repeat(30), vec![review(&[]), review(&[])]);
        assert!(rewrites[0].contains("should be about 10"));
        assert!(kept.problems().is_empty());
    }
}
