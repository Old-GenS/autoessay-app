//! A second model checks each section against the notes. A section with problems gets one rewrite.

use std::thread;

use anyhow::{Context, Result};
use regex::Regex;
use serde_json::{Value, json};

use crate::openrouter::{Ask, OpenRouter};
use crate::request::{Request, Style};
use crate::write::Section;

/// A section may be this much too long, or too short. Short is better than padded.
const MOST_OVER: f64 = 0.15;
const MOST_UNDER: f64 = 0.25;

#[derive(Clone)]
pub struct Claim {
    pub text: String,
    pub why: String,
}

#[derive(Clone)]
pub struct Review {
    pub unsupported: Vec<Claim>,
    pub words: usize,
    pub target: usize,
    /// In the paragraph that has the most.
    pub figures: usize,
    /// More than this and the reader stops taking them in.
    pub most_figures: usize,
}

impl Review {
    pub fn problems(&self) -> Vec<String> {
        let mut found: Vec<String> = self
            .unsupported
            .iter()
            .map(|claim| format!("Not backed by its source: \"{}\" ({})", claim.text, claim.why))
            .collect();
        let slack = if self.words > self.target { MOST_OVER } else { MOST_UNDER };
        if self.words.abs_diff(self.target) as f64 > self.target as f64 * slack {
            let how = if self.words > self.target {
                "Cut filler, repetition and the weakest point instead of squeezing every sentence."
            } else {
                "Add a point from the notes that the essay has not made yet. Never fill it up by saying something again."
            };
            found.push(format!("It is {} words and should be about {}. {how}", self.words, self.target));
        }
        if self.figures > self.most_figures {
            found.push(format!(
                "One paragraph has {} figures. Keep the one or two that matter and say the rest in plain words.",
                self.figures
            ));
        }
        found
    }

    /// Lower is better. Wrong facts matter more than anything else.
    fn rank(&self) -> impl Ord + use<> {
        (self.unsupported.len(), self.problems().len(), self.words.abs_diff(self.target))
    }
}

/// Figures in the paragraph with the most, not counting years, citations and names like GPT-4.
fn most_figures(text: &str) -> usize {
    let skip = Regex::new(r"\[[\d,\s]+\]|\b(?:19|20)\d\d\b|[A-Za-z]-?\d[\w.]*").unwrap();
    let figure = Regex::new(r"\d[\d,.]*").unwrap();
    let count = |paragraph: &str| figure.find_iter(&skip.replace_all(paragraph, " ")).count();
    text.split("\n\n").map(count).max().unwrap_or(0)
}

/// Words in the text, not counting citations like [2].
pub fn count_words(text: &str) -> usize {
    Regex::new(r"\[[\d,\s]+\]").unwrap().replace_all(text, "").split_whitespace().count()
}

pub fn check_section(
    client: &OpenRouter,
    request: &Request,
    notes: &str,
    thesis: &str,
    section: &Section,
) -> Result<Review> {
    let Section { heading, text, words, .. } = section;
    // A personal essay tempts a model to make up a life.
    let memories = match request.style {
        Style::PersonalEssay => "\n- it tells something the author did, saw or lived through that the person's own notes don't say",
        _ => "",
    };
    let prompt = format!(
        r#"Research notes, with source numbers:
{notes}{wishes}

The essay's thesis: {thesis}

Section "{heading}":
{text}

Check this section as a strict fact checker. Go through every statistic, study, quote and factual statement. List it as unsupported if:
- the notes don't say it, or a number or detail differs from the notes
- it claims more than the notes do, or compares different things from the ones the notes compare
- the notes contradict each other about it
- it is stated as settled or as a general rule, but another note found otherwise and the section doesn't say so. Name that note's number. A claim that already mentions the disagreement, or is worded as true only of one study, is fine
- it cites a source number other than the one the notes give{memories}

These need no source, so don't list them: the author's own reasoning and opinions, plain explanations of well-known terms, and examples that are clearly imagined.

Reply with only this JSON: {{"unsupported": [{{"claim": "exact words from the section", "why": "..."}}]}}"#,
        wishes = request.wishes(),
    );
    client.ask_json(&client.editor, &prompt, schema(), |reply| {
        let string = |value: &Value| value.as_str().map(str::to_string).context("missing text");
        let claims = reply["unsupported"].as_array().context("no unsupported list")?;
        Ok(Review {
            unsupported: claims
                .iter()
                .map(|claim| Ok(Claim { text: string(&claim["claim"])?, why: string(&claim["why"])? }))
                .collect::<Result<_>>()?,
            words: count_words(text),
            target: *words,
            figures: most_figures(text),
            most_figures: request.reader.most_figures(),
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
        },
        "required": ["unsupported"],
        "additionalProperties": false,
    })
}

fn rewrite(
    client: &OpenRouter,
    request: &Request,
    notes: &str,
    thesis: &str,
    essay: &str,
    section: &Section,
    review: &Review,
) -> Result<String> {
    let Section { heading, text, words, .. } = section;
    let problems = review.problems().join("\n- ");
    let prompt = format!(
        r#"Research notes:
{notes}

The essay's thesis: {thesis}

The whole essay, for context:
{essay}

The section to rewrite, "{heading}":
{text}

Problems to fix:
- {problems}

Rewrite the section to fix every problem. Correct an unsupported claim to match the notes, or cut it. Keep what already works, including its place in the argument, and don't repeat facts or points from the other sections. Aim for {words} words. Return just the paragraphs, with no heading."#
    );
    let ask = Ask { models: &client.writer, system: Some(&request.voice()), prompt: &prompt, ..Ask::default() };
    Ok(client.ask(ask)?.text.trim().to_string())
}

/// Check a section. If it has problems, rewrite it once and keep whichever version is better.
pub fn check_and_fix(
    client: &OpenRouter,
    request: &Request,
    notes: &str,
    thesis: &str,
    essay: &str,
    section: Section,
) -> Result<(Section, Review)> {
    let review = check_section(client, request, notes, thesis, &section)?;
    if review.problems().is_empty() {
        return Ok((section, review));
    }
    let text = rewrite(client, request, notes, thesis, essay, &section, &review)?;
    let second = Section { text, ..section.clone() };
    let second_review = check_section(client, request, notes, thesis, &second)?;
    if second_review.rank() < review.rank() {
        return Ok((second, second_review));
    }
    Ok((section, review))
}

/// Do the job for every item at the same time, keeping their order.
pub fn at_once<T: Send, R: Send>(items: Vec<T>, job: impl Fn(T) -> Result<R> + Sync) -> Result<Vec<R>> {
    let job = &job;
    thread::scope(|scope| {
        let running: Vec<_> = items.into_iter().map(|item| scope.spawn(move || job(item))).collect();
        running.into_iter().map(|thread| thread.join().expect("a worker thread crashed")).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::EDITOR;
    use std::sync::{Arc, Mutex};

    fn review(unsupported: &[&str]) -> Value {
        let claims: Vec<Value> =
            unsupported.iter().map(|why| json!({"claim": "x", "why": why})).collect();
        json!({"unsupported": claims})
    }

    /// Runs `check_and_fix` on one 10-word section. Returns the kept section, review and rewrite prompts.
    fn run(text: &str, reviews: Vec<Value>) -> (Section, Review, Vec<String>) {
        let reviews = Mutex::new(reviews);
        let prompts = Arc::new(Mutex::new(Vec::new()));
        let seen = prompts.clone();
        let client = OpenRouter::with(move |_, body| {
            let body = body.unwrap();
            let content = if body["models"] == json!([EDITOR]) {
                reviews.lock().unwrap().remove(0).to_string()
            } else {
                seen.lock().unwrap().push(body["messages"][1]["content"].to_string());
                "new ".repeat(10)
            };
            Ok((200, json!({"choices": [{"message": {"content": content}}]}).to_string()))
        });
        let section = Section { heading: "H".into(), plan: "P".into(), words: 10, text: text.into() };
        let (section, review) = check_and_fix(&client, &Request::default(), "notes", "thesis", "essay", section).unwrap();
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
    fn too_many_figures_in_one_paragraph_is_a_problem() {
        assert_eq!(most_figures("In 2024 GPT-4 rose 5% and 6,000 points [2].\n\nDown 7.5%."), 2);
        let (_, _, rewrites) = run("1% 2% 3 4 b c d e f g", vec![review(&[]), review(&[])]);
        assert!(rewrites[0].contains("4 figures"));
    }

    #[test]
    fn a_section_far_off_its_length_is_a_problem() {
        let (_, kept, rewrites) = run(&"old ".repeat(30), vec![review(&[]), review(&[])]);
        assert!(rewrites[0].contains("should be about 10"));
        assert!(kept.problems().is_empty());
    }
}
