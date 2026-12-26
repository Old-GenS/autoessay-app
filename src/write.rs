//! Topic in, finished essay out: research, outline, sections, checks, essay.md.

use std::cmp::Reverse;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result, bail, ensure};
use regex::{Captures, Regex};
use serde_json::{Value, json};

use crate::check::{Review, at_once, check_and_fix};
use crate::mend::mend;
use crate::openrouter::{Ask, OpenRouter, Source};
use crate::panel::{Brief, Checked, Opinion, Revised, one_line, report, revise};
use crate::papers::{self, Library};
use crate::request::{Request, Style};
use crate::slop::polish;

/// Goes with every request to write the last section.
pub const ENDING: &str = "\n\nThis is the last section, so it has to end the essay. Give the final paragraph to that alone: \
    answer the question the title raises, say what the argument adds up to and what it means for the reader. \
    It has no citation, number, quote or new study in it, and it is not a list or a summary. Stop on your strongest sentence.";

#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub heading: String,
    pub plan: String,
    /// The word count to aim for.
    pub words: usize,
    /// Empty until the section is written.
    pub text: String,
}

pub struct Outline {
    pub title: String,
    pub thesis: String,
    pub sections: Vec<Section>,
}

impl Outline {
    /// The sections as a list, the way the writer sees them.
    fn plan(&self) -> String {
        let line = |s: &Section| format!("- {} ({} words): {}", s.heading, s.words, s.plan);
        self.sections.iter().map(line).collect::<Vec<_>>().join("\n")
    }

    fn describe(&self) -> String {
        format!("{}\n\n{}\n\n{}", self.title, self.thesis, self.plan())
    }
}

/// Every run goes through these in order. The app's window lists them too (app/ui/index.html).
pub const STAGES: [&str; 6] = ["Research", "Plan", "Draft", "Fact check", "Review and rewrite", "Polish"];

/// What is happening during a run, for the command line or the app window to show.
pub enum Progress<'a> {
    /// The next of [`STAGES`] has started.
    Stage(&'static str),
    Step(&'a str),
    /// What the current step produced: sources, a plan, a review, votes. Shown as it is.
    Work(&'a str),
    /// The sections written so far, as Markdown.
    Draft(&'a str),
}

pub struct Finished {
    pub essay: PathBuf,
    pub reviews: Vec<Review>,
    pub opinions: Vec<Opinion>,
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
    library: &Library,
    request: &Request,
    folder: &Path,
    show: &dyn Fn(Progress),
) -> Result<Finished> {
    let started = Instant::now();
    let voice = request.voice();
    let step = |text: &str| show(Progress::Step(text));
    let work = |text: &str| show(Progress::Work(text));
    let stage = |n: usize| show(Progress::Stage(STAGES[n]));
    fs::create_dir_all(folder)?;
    let save = |name: &str, text: String| {
        let file = folder.join(name);
        fs::write(&file, text).with_context(|| format!("Could not save {}", file.display()))
    };

    stage(0);
    let mut papers = Vec::new();
    let mut problem = None;
    if request.style.papers().is_some() {
        step("Looking for research papers");
        let found = library.find(client, request)?;
        (papers, problem) = (found.papers, found.problem);
        step(&format!("Searched for: {}", found.searches.join("; ")));
        if let Some(problem) = problem.as_ref().filter(|_| papers.is_empty()) {
            bail!(
                "{problem}, and this style needs its research papers, so the essay stopped before the expensive part. \
                 Try again in a few minutes, add a free OpenAlex key, or pick the magazine style, which doesn't use papers."
            );
        }
        step(&format!("Found {} papers", papers.len()));
        let list: Vec<&str> = papers.iter().map(|paper| paper.reference.as_str()).collect();
        work(&list.join("\n"));
        if let Some(problem) = &problem {
            step(&format!("Some paper searches failed: {problem}"));
        }
    }
    let reading = match request.style.papers() {
        Some(how) if !papers.is_empty() => format!(
            "\n\n{how} When a web page reports on a study, use the study itself if it is below. Skip papers that \
             don't fit the topic. Judge the rest: a well-cited paper or a review usually beats an uncited one, but a \
             new paper has had no time to be cited. You only have the abstracts, so claim no more than they say. \
             Cite a paper by its URL, exactly as given.\n\nResearch papers:\n\n{}",
            papers::describe(&papers)
        ),
        _ => String::new(),
    };
    step("Researching the web");
    let prompt = format!(
        "Research this essay topic by searching the web: {topic}{wishes}\n\n\
         The research is for {what}. \
         Search from more than one angle, including the strongest case against. Look for the story as \
         well as the studies: what happened, when and to whom. Then write notes: \
         one specific fact, figure or argument per bullet, with its year, and end each bullet with \
         the full URL of the page it came from in parentheses. Include real examples and the \
         reasons behind the figures, not only the figures. When a number compares two things, name \
         both. If two pages disagree, say so. Aim for {notes} bullets, the most useful ones, and no more. Never pad the list. Only use what the pages say.{reading}",
        topic = request.topic,
        wishes = request.wishes(),
        what = request.what(),
        notes = request.most_notes(),
    );
    let searches = request.web_searches();
    let web_search = json!([{
        "type": "openrouter:web_search",
        // The cheapest search OpenRouter has: a tenth of a cent each.
        "parameters": {"engine": "parallel", "mode": "turbo", "max_results": 5, "max_uses": searches, "max_total_results": searches * 5},
    }]);
    let ask = Ask { models: &client.editor, prompt: &prompt, tools: Some(web_search), ..Ask::default() };
    let found = client.ask(ask)?;
    // Papers come first, so one line can say which numbers are papers.
    let mut sources = papers::sources(&papers);
    for page in found.sources {
        if !sources.iter().any(|source| source.url == page.url) {
            sources.push(page);
        }
    }
    if sources.is_empty() {
        bail!("The search returned no sources, so there is nothing to cite.");
    }
    let mut notes = number_sources(&found.text, &sources);
    if !papers.is_empty() {
        notes += &format!("\n\nSources [1] to [{}] are research papers. Any others are web pages.", papers.len());
    }
    let mut listing = String::new();
    for (i, source) in sources.iter().enumerate() {
        listing += &format!("[{}] {}: {}\n", i + 1, source.title, source.url);
    }
    if let Some(problem) = problem {
        listing += &format!("\nSome paper searches failed: {problem}\n");
    }
    save("research.md", format!("{notes}\n\n## Sources\n\n{listing}"))?;
    step(&format!("Found {} sources", sources.len()));
    work(&format!("{}\n\nNotes\n\n{notes}", listing.trim()));

    stage(1);
    step("Planning the argument");
    let mut outline = plan_essay(client, request, &notes, None)?;
    work(&outline.describe());
    step("Checking the plan before writing");
    let mut turned_down = String::new();
    let problems = check_plan(client, request, &notes, &outline)?;
    if !problems.is_empty() {
        let problems = problems.join("\n- ");
        work(&format!("This plan won't do:\n- {problems}"));
        turned_down = format!("\n## Turned down first\n\n{}\n\nWhy:\n- {problems}\n", outline.describe());
        step("Planning again");
        outline = plan_essay(client, request, &notes, Some(&turned_down))?;
        work(&outline.describe());
        step("Checking the new plan");
        let problems = check_plan(client, request, &notes, &outline)?;
        if !problems.is_empty() {
            let problems = problems.join("\n- ");
            save("outline.md", format!("# {}\n\nWhy this one was turned down too:\n- {problems}\n{turned_down}", outline.describe()))?;
            bail!("Two plans in a row were not good enough, so the essay stopped before the expensive part. Try again, or word the topic differently. What was wrong with the last one:\n- {problems}");
        }
    }
    let plan = outline.plan();
    save("outline.md", format!("# {}\n{turned_down}", outline.describe()))?;
    let Outline { title, thesis, mut sections } = outline;

    stage(2);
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
             no heading.{}",
            if i + 1 == sections.len() { ENDING } else { "" }
        );
        let ask = Ask { models: &client.writer, system: Some(&voice), prompt: &prompt, ..Ask::default() };
        sections[i].text = client.ask(ask)?.text.trim().to_string();
        work(&sections[i].text);
        // Saved as it goes, with the research notes' own source numbers.
        let draft = join(&sections[..=i]);
        show(Progress::Draft(&draft));
        save("draft.md", draft)?;
    }

    stage(3);
    step("Checking every section against the research");
    let essay = join(&sections);
    let checked = at_once(sections, |section| check_and_fix(client, request, &notes, &thesis, &essay, section))?;
    let results: Vec<String> = checked
        .iter()
        .map(|(section, review)| {
            let fixed = if essay.contains(&section.text) { "" } else { " Rewritten to fix problems." };
            let left = match review.problems() {
                none if none.is_empty() => "Nothing wrong now.".to_string(),
                some => format!("Still wrong:\n- {}", some.join("\n- ")),
            };
            format!("{}:{fixed} {left}", section.heading)
        })
        .collect();
    work(&results.join("\n\n"));
    let brief = Brief { request, title: title.clone(), thesis: &thesis, notes: &notes };
    // Saved after each review, so a run that fails while revising still leaves its best essay.
    let keep = |title: &str, essay: &Checked, opinions: &[Opinion]| {
        save("review.md", report(essay, opinions))?;
        let sections: Vec<Section> = essay.iter().map(|(section, _)| section.clone()).collect();
        save("essay.md", format!("# {title}\n\n{}", finish_sources(&join(&sections), &sources)))
    };
    stage(4);
    let log = folder.join("revisions.md");
    let Revised { title, essay: mut checked, opinions } = revise(client, &brief, checked, &log, &keep, show)?;
    let mut history = fs::read_to_string(&log)?;

    stage(5);
    let (mut summaries, mut list) = (Vec::new(), String::new());
    for facts in [true, false] {
        let (doing, done, what) = match facts {
            true => ("Correcting sentences the research doesn't back up", "Corrected", "sentences with a wrong or uncredited claim"),
            false => ("Looking for sentences that sound like AI", "Fixed", "sentences that sound like AI"),
        };
        step(doing);
        let result = match facts {
            true => mend(client, request, &notes, &thesis, &checked),
            false => polish(client, request, &notes, &thesis, &checked),
        };
        let summary = match result {
            Ok(polished) => {
                let mut lines: Vec<String> = polished
                    .changes
                    .iter()
                    .map(|change| match change.new.as_str() {
                        "" => format!("- Cut: {}\n", change.old),
                        new => format!("- {} Now: {new}\n", change.old),
                    })
                    .collect();
                lines.extend(polished.kept.iter().map(|(old, why)| format!("- Not changed: {old} Why: {}\n", one_line(why))));
                if !polished.changes.is_empty() {
                    checked = polished.essay;
                    keep(&title, &checked, &opinions)?;
                    let sections: Vec<Section> = checked.iter().map(|(section, _)| section.clone()).collect();
                    show(Progress::Draft(&join(&sections)));
                }
                work(&lines.concat());
                list += &lines.concat();
                format!("{done} {} of {} {what}.", polished.changes.len(), polished.changes.len() + polished.kept.len())
            }
            // The essay is finished and saved by now, so trouble here must not lose the run.
            Err(error) => one_line(&format!("{doing} failed, so the essay stays as it was: {error:#}")),
        };
        step(&summary);
        summaries.push(summary);
    }
    history += &format!("\n## Polish\n\n{}\n\n{list}", summaries.join(" "));
    let minutes = started.elapsed().as_secs().div_ceil(60).max(1);
    save("revisions.md", format!("{history}\n## Cost\n\n${:.2}, {minutes} min\n", client.spent()))?;
    let reviews = checked.into_iter().map(|(_, review)| review).collect();
    Ok(Finished { essay: folder.join("essay.md"), reviews, opinions })
}

pub(crate) fn join(sections: &[Section]) -> String {
    sections.iter().map(|s| format!("## {}\n\n{}\n\n", s.heading, s.text)).collect()
}

/// What is badly wrong with a plan. Empty when it is good enough to write from. The writer checks it,
/// because the editor made it.
pub fn check_plan(client: &OpenRouter, request: &Request, notes: &str, outline: &Outline) -> Result<Vec<String>> {
    // Plans say "[21]", "[21, supports the thesis]" or "source 21".
    let citation = Regex::new(r"(?i)\[\d+\b|\bsources?:? \d+\b").unwrap();
    let uses_notes = outline.sections.iter().filter(|section| citation.is_match(&section.plan)).count();
    // A personal essay can rest on the person's own notes.
    if request.style != Style::PersonalEssay && uses_notes * 2 < outline.sections.len() {
        return Ok(vec![format!(
            "Only {uses_notes} of its {} sections use the research. Each section needs evidence from the notes, with source numbers.",
            outline.sections.len()
        )]);
    }
    let sections: Vec<String> =
        outline.sections.iter().enumerate().map(|(i, s)| format!("Section {}. {}: {}", i + 1, s.heading, s.plan)).collect();
    let prompt = format!(
        r#"Topic: {topic}{wishes}

Research notes:
{notes}

A plan for {what} on that topic:

Title: {title}
Thesis: {thesis}
{sections}

Decide whether this plan is fit to write from. Turn it down only for something this serious:
- a section is not about the topic at all, such as a sum or a story that says nothing about it
- the plan as a whole answers a different question from the one the topic asks

Anything smaller is fine: a disputable claim, wording, order or length. Most plans are fit. How much evidence a section has, or whether it has any, is never a reason. Neither is a made-up example that helps explain a point about the topic.

If the plan is fit, reply with only: OK
If not, reply with only one line for each serious problem, starting with "PROBLEM:", that names the section and says what is wrong."#,
        topic = request.topic,
        wishes = request.wishes(),
        what = request.what(),
        title = outline.title,
        thesis = outline.thesis,
        sections = sections.join("\n"),
    );
    let mut reply = String::new();
    for _ in 0..2 {
        reply = client.ask(Ask { models: &client.writer, prompt: &prompt, ..Ask::default() })?.text;
        if let Some(problems) = read_verdict(&reply) {
            return Ok(problems);
        }
    }
    bail!("{} answered the plan check in the wrong format twice: {}", client.writer.join(" or "), one_line(&reply))
}

/// The problems in a reply, none for "OK", or `None` if it is neither.
fn read_verdict(reply: &str) -> Option<Vec<String>> {
    let clean = |line: &str| line.trim().trim_start_matches(['-', '*', ' ']).replace("**", "");
    let problems: Vec<String> = reply
        .lines()
        .filter_map(|line| clean(line).strip_prefix("PROBLEM:").map(|problem| problem.trim().to_string()))
        .collect();
    let ok = reply.lines().any(|line| clean(line).trim_end_matches('.') == "OK");
    (ok || !problems.is_empty()).then_some(problems)
}

/// `turned_down` is an earlier plan and what was wrong with it.
fn plan_essay(client: &OpenRouter, request: &Request, notes: &str, turned_down: Option<&str>) -> Result<Outline> {
    let again = turned_down
        .map(|plan| format!("\n\nAn earlier plan was turned down. Start afresh from the topic and the notes, and don't repeat what was wrong with it:\n{plan}"))
        .unwrap_or_default();
    let words = request.words;
    let (naming, audience) = request.reader.planning();
    let papers = request.style.papers().map(|how| format!(" {how}")).unwrap_or_default();
    let (least, most) = request.sections();
    let build = match (least, most) {
        (_, 1) => "Plan exactly one section, which holds the whole piece: it opens, makes its point, answers the strongest \
                   objection in a sentence and ends"
            .to_string(),
        (least, most) if least == most => format!("Use exactly {most} sections that build on each other"),
        (least, most) => format!("Use {least} to {most} sections that build on each other"),
    };
    let prompt = format!(
        r#"Topic: {topic}{style}{wishes}

Research notes:
{notes}

Plan {what}, {words} words long, with one clear, arguable thesis. Answer the topic as it was asked: if it asks how something changed, tell that story. {build}. The essay has to {opening}, answer the strongest objection, and give the last section room for a real ending: what it all adds up to, not one more study. The title must promise only what the essay delivers. Section word counts must add up to {words}.

Be choosy. Most notes should be left out. For each section, plan:
- the one claim it makes, and how it follows from the section before
- the points that build that claim, in order, one for every 150 words, none of them made in another section
- the one or two strongest pieces of evidence for it per 150 words, with their source numbers, each used in only one section, and whether each supports the thesis or the objection
- what the evidence means, in plain words, and an example or comparison that makes it concrete
- {naming}
A section needs an idea a reader could repeat to a friend. A list of findings is not one.
{audience} Draw on several sources instead of leaning on one.{papers} If notes contradict each other about a fact, leave that fact out.
Before you settle on a claim, look for notes that cut against it. If there are any, make the claim small enough to be true of all of them, or plan to name the strongest one and answer it. Never drop such a note silently, and never plan a general rule from one study when another found the opposite.{again}

Reply with only this JSON: {{"title": "...", "thesis": "...", "sections": [{{"heading": "...", "plan": "...", "words": 100}}]}}"#,
        topic = request.topic,
        style = request.style_rules(),
        wishes = request.wishes(),
        what = request.what(),
        opening = request.style.opening(),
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
    let mut outline = client.ask_json(&client.editor, &prompt, schema, |reply| read_outline(reply, least))?;
    join_smallest(&mut outline.sections, most);
    share_words(&mut outline.sections, words);
    Ok(outline)
}

fn read_outline(reply: &Value, least: usize) -> Result<Outline> {
    let string = |value: &Value, name: &str| {
        let text = value[name].as_str().map(str::trim).filter(|text| !text.is_empty());
        text.map(str::to_string).with_context(|| format!("no {name}"))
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
    ensure!(sections.len() >= least, "fewer than {least} sections");
    Ok(Outline { title: string(reply, "title")?, thesis: string(reply, "thesis")?, sections })
}

/// Models often plan too many sections for a short piece. The smallest neighbours become one.
fn join_smallest(sections: &mut Vec<Section>, most: usize) {
    while sections.len() > most {
        let size = |i: &usize| sections[*i].words + sections[i + 1].words;
        let i = (0..sections.len() - 1).min_by_key(size).expect("more than one section");
        let next = sections.remove(i + 1);
        sections[i].words += next.words;
        sections[i].plan += &format!(" Then, in the same section, {}: {}", next.heading, next.plan);
    }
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

    // The researcher sometimes leaves out "www." or the part after "?", and that is still the same page,
    // unless the search returned two pages that only differ there.
    let bare = |url: &str| url.split('?').next().unwrap_or(url).trim_end_matches('/').to_string();
    let places: Vec<String> = sources.iter().map(|source| address(&bare(&source.url)).to_string()).collect();
    let alone = |place: &str| places.iter().filter(|other| *other == place).count() == 1;

    // An optional [title] and opening bracket before the link. A title that starts with a digit
    // is left alone, because it is a source number that was already put in.
    let before = r"(?:\[[^\]\n\d][^\]\n]*\])?\(?";
    let mut notes = notes.to_string();
    for (n, url) in numbered {
        // The third group is whatever follows. If the URL carries on, it is a different page.
        let place = address(url);
        let short = address(&bare(url)).to_string();
        let place = match alone(&short) && short != place {
            true => format!("(?:{}|{})", regex::escape(place), regex::escape(&short)),
            false => regex::escape(place),
        };
        let link = Regex::new(&format!(r"{before}https?://(?:www\.)?{place}/?(\.?[\w/?#&=%-])?")).unwrap();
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

/// A URL without what doesn't change the page: http or https, and "www.".
fn address(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.strip_prefix("www.").unwrap_or(rest)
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
    use crate::papers::tests::work;
    use crate::request::Reader;

    fn sources(urls: &[&str]) -> Vec<Source> {
        let source = |url: &&str| Source { url: url.to_string(), title: format!("T{}", url.len()) };
        urls.iter().map(source).collect()
    }

    #[test]
    fn notes_only_keep_urls_the_search_returned() {
        let sources = sources(&[
            "https://a.example/x",
            "https://b.example/",
            "https://a.example/x(soares)2.pdf",
            "https://www.c.example/y?embed=true",
            "https://d.example/watch?v=1",
            "https://d.example/watch?v=2",
        ]);
        for (note, expected) in [
            ("Fact (https://b.example)", "Fact [2]"),
            ("Two [A page](https://a.example/x).", "Two [1]."),
            ("Brackets (https://a.example/x(soares)2.pdf)", "Brackets [3]"),
            ("Both (https://a.example/x; https://b.example/)", "Both [1]; [2]"),
            ("Side by side (https://a.example/x)(https://b.example)", "Side by side [1][2]"),
            ("Other page (https://a.example/xyz)", "Other page [no source, do not use]"),
            ("No www or query (https://c.example/y).", "No www or query [4]."),
            ("Extra www (https://www.a.example/x)", "Extra www [1]"),
            ("Whole (https://www.c.example/y?embed=true)", "Whole [4]"),
            ("Second video (https://d.example/watch?v=2)", "Second video [6]"),
            ("Which video (https://d.example/watch)", "Which video [no source, do not use]"),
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

    type Asked = std::sync::Arc<std::sync::Mutex<Vec<String>>>;

    /// Fake models that plan with each of `plans` in turn, and the prompts they were sent.
    fn fake(plans: &[&str]) -> (OpenRouter, Asked) {
        let asked = Asked::default();
        let seen = asked.clone();
        let plans = std::sync::Mutex::new(plans.iter().rev().map(|plan| plan.to_string()).collect::<Vec<_>>());
        let client = OpenRouter::with(move |_, body| {
            let body = body.unwrap();
            seen.lock().unwrap().push(body["messages"].to_string());
            let schema = &body["response_format"]["json_schema"]["schema"]["properties"];
            let content = if body["tools"].is_array() {
                "- Trees cool streets (https://a.example/x)\n- Shade cuts heat (https://doi.org/10.1/a)".to_string()
            } else if schema["searches"].is_object() {
                json!({"searches": [{"subject": "tree shade", "angle": "streets"}]}).to_string()
            } else if schema["thesis"].is_object() {
                let plan = plans.lock().unwrap().pop().expect("planned too often");
                let section = json!({"heading": "Shade", "plan": plan, "words": 100});
                json!({"title": "Trees", "thesis": "H", "sections": [section, section, section]}).to_string()
            } else if schema["unsupported"].is_object() {
                json!({"unsupported": []}).to_string()
            } else if schema["score"].is_object() {
                json!({"score": 9, "verdict": "Good\nstuff", "problems": []}).to_string()
            } else if body["messages"].to_string().contains("Decide whether this plan") {
                "OK".to_string()
            } else {
                format!("{}[1][2]", "word ".repeat(100))
            };
            let link = json!({"url_citation": {"url": "https://a.example/x", "title": "A page"}});
            let message = json!({"content": content, "annotations": [link]});
            Ok((200, json!({"choices": [{"message": message}], "usage": {"cost": 0.01}}).to_string()))
        });
        (client, asked)
    }

    fn trees() -> (Library, Request) {
        let request = Request {
            topic: "trees".into(),
            words: 300,
            style: Style::PolicyBrief,
            reader: Reader::Expert,
            notes: "I plant trees in Leeds".into(),
        };
        (Library::with(|_| Ok(json!({"results": [work("Tree shade", "10.1/a", 5)]}).to_string())), request)
    }

    #[test]
    fn a_whole_run_goes_through_every_stage_and_saves_its_history() {
        let (client, asked) = fake(&["Shade helps [1]"]);
        let (library, request) = trees();
        let folder = std::env::temp_dir().join(format!("autoessay-run-{}", std::process::id()));
        let stages = std::cell::RefCell::new(Vec::new());
        let show = |progress: Progress| {
            if let Progress::Stage(name) = progress {
                stages.borrow_mut().push(name);
            }
        };
        write_essay(&client, &library, &request, &folder, &show).unwrap();
        for prompt in asked.lock().unwrap().iter() {
            assert!(prompt.contains("I plant trees in Leeds"), "a step never saw the notes: {prompt}");
            assert!(!prompt.contains("general reader"), "a step got the wrong reader: {prompt}");
        }
        assert_eq!(*stages.borrow(), STAGES);
        let read = |name| fs::read_to_string(folder.join(name)).unwrap();
        assert!(read("essay.md").ends_with(
            "## Sources\n\n1. [Cats & Susilo (2016). Tree shade. Transportation](https://doi.org/10.1/a)\n2. [A page](https://a.example/x)\n"
        ));
        assert!(read("research.md").contains("Shade cuts heat [1]\n\nSources [1] to [1] are research papers."));
        assert!(read("review.md").contains("- Expert, 9/10: Good stuff\n"));
        let history = read("revisions.md");
        assert!(history.contains("Expert, 9/10: Good stuff\n") && history.ends_with("## Cost\n\n$0.13, 1 min\n"), "{history}");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_bad_plan_is_made_again_once_and_then_stops_the_run() {
        let sum = "0.20 × 58 = 11.60. Tip is $11.60; total is $69.60.";
        let (library, request) = trees();
        for (name, plans) in [("again", [sum, "Shade helps [1, supports the thesis]"]), ("stop", [sum, sum])] {
            let (client, asked) = fake(&plans);
            let folder = std::env::temp_dir().join(format!("autoessay-plan-{name}-{}", std::process::id()));
            let result = write_essay(&client, &library, &request, &folder, &|_| {});
            let read = |name: &str| fs::read_to_string(folder.join(name)).unwrap_or_default();
            // A source with a remark beside it counts too.
            assert!(read("outline.md").contains("Only 0 of its 2 sections use the research"));
            let asked = asked.lock().unwrap();
            assert!(asked.iter().any(|prompt| prompt.contains("An earlier plan was turned down") && prompt.contains("Tip is $11.60")));
            let wrote = asked.iter().any(|prompt| prompt.contains("Write only the section"));
            assert_eq!((result.is_ok(), wrote, read("essay.md").is_empty()), (name == "again", name == "again", name == "stop"));
            fs::remove_dir_all(folder).unwrap();
        }
    }

    #[test]
    fn a_plan_verdict_is_ok_or_a_list_of_problems() {
        assert_eq!(read_verdict("**OK**"), Some(vec![]));
        assert_eq!(read_verdict("Not fit.\n- **PROBLEM:** Section 2 is a sum."), Some(vec!["Section 2 is a sum.".into()]));
        assert_eq!(read_verdict("It looks fine to me"), None);
    }

    #[test]
    fn an_outline_is_cleaned_up_and_fits_the_length() {
        let reply = json!({"title": "T", "thesis": "H", "sections": [
            {"heading": "1. The money (300 words)", "plan": "p", "words": 300},
            {"heading": "5 cities", "plan": "p", "words": 600},
            {"heading": "End", "plan": "p", "words": 100}]});
        let mut sections = read_outline(&reply, 3).unwrap().sections;
        let mut fewer = sections.clone();
        join_smallest(&mut fewer, 2);
        let got: Vec<_> = fewer.iter().map(|s| (s.heading.as_str(), s.words)).collect();
        assert_eq!(got, [("The money", 300), ("5 cities", 700)]);
        assert!(fewer[1].plan.contains("End: p"));
        share_words(&mut sections, 500);
        let got: Vec<_> = sections.iter().map(|s| (s.heading.as_str(), s.words)).collect();
        assert_eq!(got, [("The money", 150), ("5 cities", 300), ("End", 50)]);
        let mut blank = reply.clone();
        blank["sections"][1]["heading"] = json!(" ");
        assert!(read_outline(&blank, 3).is_err(), "a half-empty plan is refused");
        assert!(read_outline(&json!({"title": "T", "thesis": "H", "sections": []}), 1).is_err());
    }
}
