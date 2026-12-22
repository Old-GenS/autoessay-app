//! Topic in, finished essay out: research, outline, sections, checks, essay.md.

use std::cmp::Reverse;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use regex::{Captures, Regex};
use serde_json::{Value, json};

use crate::check::{Review, improve, report};
use crate::openrouter::{Ask, OpenRouter, Source};
use crate::{EDITOR, WRITER};

pub const VOICE: &str = r#"You write clear, specific essays for a smart general reader. Plain words, active verbs, varied sentences. Make an argument and back it with evidence. No filler, no cliches, no "in conclusion", no lists. Every statistic, study or quote must come from the notes, followed by its source number exactly as the notes give it, like [2]. Never invent a fact or a source number."#;

#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub heading: String,
    pub plan: String,
    /// The word count to aim for.
    pub words: usize,
    /// Empty until the section is written.
    pub text: String,
}

struct Outline {
    title: String,
    thesis: String,
    sections: Vec<Section>,
}

/// What is happening during a run, for the command line or the app window to show.
pub enum Progress<'a> {
    Step(&'a str),
    /// The sections written so far, as Markdown.
    Draft(&'a str),
}

/// A new folder name for an essay, inside `parent`.
pub fn essay_folder(parent: &Path, topic: &str) -> PathBuf {
    let name = Regex::new("[^a-z0-9]+").unwrap().replace_all(&topic.to_lowercase(), "-").into_owned();
    let name: String = name.trim_matches('-').chars().take(50).collect();
    parent.join(format!("{}-{name}", chrono::Local::now().format("%Y-%m-%d-%H%M%S")))
}

/// Write the essay into `folder`, saving each stage as it finishes.
pub fn write_essay(
    client: &OpenRouter,
    topic: &str,
    words: usize,
    folder: &Path,
    show: &dyn Fn(Progress),
) -> Result<(PathBuf, Vec<Review>)> {
    let step = |text: &str| show(Progress::Step(text));
    fs::create_dir_all(folder)?;
    let save = |name: &str, text: String| {
        let file = folder.join(name);
        fs::write(&file, text).with_context(|| format!("Could not save {}", file.display()))
    };

    step("Researching the web");
    let prompt = format!(
        "Research this essay topic by searching the web: {topic}\n\n\
         Search from more than one angle, including the strongest case against. Then write notes: \
         one specific fact, figure or argument per bullet, and end each bullet with the full URL \
         of the page it came from in parentheses. Only use what the pages say."
    );
    let web_search = json!([{
        "type": "openrouter:web_search",
        "parameters": {"max_results": 5, "max_uses": 3, "max_total_results": 15},
    }]);
    let ask = Ask { model: EDITOR, prompt: &prompt, tools: Some(web_search), ..Ask::default() };
    let found = client.ask(ask)?;
    if found.sources.is_empty() {
        bail!("The web search returned no sources, so there is nothing to cite.");
    }
    let notes = number_sources(&found.text, &found.sources);
    let mut listing = String::new();
    for (i, source) in found.sources.iter().enumerate() {
        listing += &format!("[{}] {}: {}\n", i + 1, source.title, source.url);
    }
    save("research.md", format!("{notes}\n\n## Sources\n\n{listing}"))?;
    step(&format!("Found {} sources", found.sources.len()));

    step("Planning the argument");
    let Outline { title, thesis, mut sections } = outline(client, topic, words, &notes)?;
    let plan: Vec<String> = sections
        .iter()
        .map(|s| format!("- {} ({} words): {}", s.heading, s.words, s.plan))
        .collect();
    let plan = plan.join("\n");
    save("outline.md", format!("# {title}\n\n{thesis}\n\n{plan}\n"))?;

    for i in 0..sections.len() {
        let Section { heading, words, .. } = &sections[i];
        step(&format!("Writing section {} of {}: {heading}", i + 1, sections.len()));
        let so_far = match join(&sections[..i]) {
            none if none.is_empty() => "(nothing yet)".to_string(),
            some => some,
        };
        let prompt = format!(
            "Research notes:\n{notes}\n\nEssay: {title}\nThesis: {thesis}\nOutline:\n{plan}\n\n\
             Written so far:\n{so_far}\n\nWrite only the section \"{heading}\", about {words} words. \
             Continue from what is written, without repeating it. Return just the paragraphs, with \
             no heading."
        );
        let ask = Ask { model: WRITER, system: Some(VOICE), prompt: &prompt, ..Ask::default() };
        sections[i].text = client.ask(ask)?.text.trim().to_string();
        // Saved as it goes, with the research notes' own source numbers.
        let draft = join(&sections[..=i]);
        show(Progress::Draft(&draft));
        save("draft.md", draft)?;
    }

    let checked = improve(client, &notes, &thesis, sections, &step)?;
    save("review.md", report(&checked))?;
    let (sections, reviews): (Vec<Section>, Vec<Review>) = checked.into_iter().unzip();
    save("essay.md", format!("# {title}\n\n{}", finish_sources(&join(&sections), &found.sources)))?;
    Ok((folder.join("essay.md"), reviews))
}

fn join(sections: &[Section]) -> String {
    sections.iter().map(|s| format!("## {}\n\n{}\n\n", s.heading, s.text)).collect()
}

fn outline(client: &OpenRouter, topic: &str, words: usize, notes: &str) -> Result<Outline> {
    let prompt = format!(
        r#"Topic: {topic}

Research notes:
{notes}

Plan a {words}-word essay with one clear, arguable thesis. Use 3 to 6 sections that build on each other, open with something concrete, answer the strongest objection, and end on what follows from the argument. Section word counts must add up to {words}. In each plan, say which notes it uses.

Reply with only this JSON: {{"title": "...", "thesis": "...", "sections": [{{"heading": "...", "plan": "...", "words": 100}}]}}"#
    );
    let text = json!({"type": "string"});
    let section = json!({
        "type": "object",
        "properties": {"heading": text, "plan": text, "words": {"type": "integer"}},
        "required": ["heading", "plan", "words"],
        "additionalProperties": false,
    });
    let schema = json!({
        "type": "object",
        "properties": {"title": text, "thesis": text, "sections": {"type": "array", "items": section}},
        "required": ["title", "thesis", "sections"],
        "additionalProperties": false,
    });
    let mut outline = client.ask_json(EDITOR, &prompt, schema, read_outline)?;
    share_words(&mut outline.sections, words);
    Ok(outline)
}

fn read_outline(reply: &Value) -> Result<Outline> {
    let string = |value: &Value, name: &str| {
        value[name].as_str().map(str::to_string).with_context(|| format!("no {name}"))
    };
    // Models like to put the plan's number and word count in the heading itself.
    let label = Regex::new(r"^\s*\d+[.)]\s*|\s*\(\d+ words\)\s*$").unwrap();
    let sections = reply["sections"]
        .as_array()
        .context("no sections")?
        .iter()
        .map(|section| {
            Ok(Section {
                heading: label.replace_all(&string(section, "heading")?, "").into_owned(),
                plan: string(section, "plan")?,
                words: section["words"].as_f64().context("no words")?.max(1.0) as usize,
                text: String::new(),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    ensure!(!sections.is_empty(), "no sections");
    Ok(Outline { title: string(reply, "title")?, thesis: string(reply, "thesis")?, sections })
}

/// Scale the outline's word counts so they add up to what was asked for.
fn share_words(sections: &mut [Section], words: usize) {
    let total: usize = sections.iter().map(|section| section.words).sum();
    for section in sections {
        section.words = (section.words * words / total).max(1);
    }
}

/// Turn each URL in the notes into [n]. A URL the search never returned is marked unusable.
fn number_sources(notes: &str, sources: &[Source]) -> String {
    let mut numbered: Vec<(usize, &str)> =
        sources.iter().enumerate().map(|(i, s)| (i + 1, s.url.trim_end_matches('/'))).collect();
    // Longest first, so a URL that starts with another one is not mistaken for it.
    numbered.sort_by_key(|(_, url)| Reverse(url.len()));

    // An optional [title] and opening bracket before the link. A title that starts with a digit
    // is left alone, because it is a source number that was already put in.
    let before = r"(?:\[[^\]\n\d][^\]\n]*\])?\(?";
    let mut notes = notes.to_string();
    for (n, url) in numbered {
        // The third group is whatever follows. If the URL carries on, it is a different page.
        let link = Regex::new(&format!(r"{before}{}/?(\.?[\w/?#&=%-])?", regex::escape(url))).unwrap();
        notes = link
            .replace_all(&notes, |found: &Captures| match found.get(1) {
                Some(_) => found[0].to_string(),
                None => format!("[{n}]\u{0}"),
            })
            // The marker finds the bracket that closed the link.
            .replace("\u{0})", "")
            .replace('\u{0}', "");
    }
    let unknown = Regex::new(&format!(r"{before}https?://\S+")).unwrap();
    unknown.replace_all(&notes, "[no source, do not use]").into_owned()
}

/// Renumber the citations in reading order and list only the sources that were cited.
fn finish_sources(body: &str, sources: &[Source]) -> String {
    let citation = Regex::new(r"\[\d+(?:\s*,\s*\d+)*\]").unwrap();
    let number = Regex::new(r"\d+").unwrap();
    let mut order: Vec<usize> = Vec::new();
    let text = citation.replace_all(body, |found: &Captures| {
        let mut kept = String::new();
        for n in number.find_iter(&found[0]).filter_map(|n| n.as_str().parse::<usize>().ok()) {
            if (1..=sources.len()).contains(&n) {
                let place = order.iter().position(|&seen| seen == n).unwrap_or_else(|| {
                    order.push(n);
                    order.len() - 1
                });
                kept += &format!("[{}]", place + 1);
            }
        }
        kept
    });
    let mut out = format!("{text}## Sources\n\n");
    for (i, n) in order.iter().enumerate() {
        let source = &sources[n - 1];
        out += &format!("{}. [{}]({})\n", i + 1, source.title, source.url);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sources(urls: &[&str]) -> Vec<Source> {
        let source = |url: &&str| Source { url: url.to_string(), title: format!("T{}", url.len()) };
        urls.iter().map(source).collect()
    }

    #[test]
    fn notes_only_keep_urls_the_search_returned() {
        let sources = sources(&["https://a.example/x", "https://b.example/", "https://a.example/x(soares)2.pdf"]);
        for (note, expected) in [
            ("Fact (https://b.example)", "Fact [2]"),
            ("Two [A page](https://a.example/x).", "Two [1]."),
            ("Brackets (https://a.example/x(soares)2.pdf)", "Brackets [3]"),
            ("Both (https://a.example/x; https://b.example/)", "Both [1]; [2]"),
            ("Side by side (https://a.example/x)(https://b.example)", "Side by side [1][2]"),
            ("Other page (https://a.example/xyz)", "Other page [no source, do not use]"),
            ("Fake (https://made.up/y)", "Fake [no source, do not use]"),
        ] {
            assert_eq!(number_sources(note, &sources), expected);
        }
    }

    #[test]
    fn citations_are_renumbered_and_invented_ones_dropped() {
        let sources = sources(&["https://a.example/x", "https://b.example", "https://c.example/yy"]);
        assert_eq!(
            finish_sources("One [3]. Two [1, 3]. Bad [9].\n\n", &sources),
            "One [1]. Two [2][1]. Bad .\n\n## Sources\n\n1. [T20](https://c.example/yy)\n2. [T19](https://a.example/x)\n"
        );
    }

    #[test]
    fn an_outline_is_cleaned_up_and_fits_the_length() {
        let reply = json!({"title": "T", "thesis": "H", "sections": [
            {"heading": "1. The money (300 words)", "plan": "p", "words": 300},
            {"heading": "5 cities", "plan": "p", "words": 700}]});
        let mut sections = read_outline(&reply).unwrap().sections;
        share_words(&mut sections, 500);
        let got: Vec<_> = sections.iter().map(|s| (s.heading.as_str(), s.words)).collect();
        assert_eq!(got, [("The money", 150), ("5 cities", 350)]);
        assert!(read_outline(&json!({"title": "T", "thesis": "H", "sections": []})).is_err());
    }
}
