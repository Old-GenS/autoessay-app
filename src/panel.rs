//! Three reviewers read the whole essay. Their notes become one plan, the writer revises, and the
//! new version is kept only if most of the reviewers prefer it.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

use crate::check::{Review, at_once, check_and_fix};
use crate::openrouter::{Ask, OpenRouter};
use crate::request::Request;
use crate::write::{ENDING, Progress, Section, join};

const MAX_ROUNDS: usize = 2;
/// Out of 10. Revising stops when every reviewer gives at least this.
const PASS_SCORE: i64 = 8;

struct Reviewer {
    name: &'static str,
    job: &'static str,
    /// Only the expert compares the essay with the research. The others read it as a reader would.
    sees_notes: bool,
}

/// The expert, the person the essay is for, and an editor.
fn reviewers(request: &Request) -> [Reviewer; 3] {
    let (name, job) = request.reader.reviewer();
    [
        Reviewer {
            name: "Expert",
            job: "You are an expert in this essay's subject. Judge whether the argument would survive your \
                  peers: does each conclusion follow from its evidence, do comparisons compare what the essay \
                  says they do, is anything important missing, oversimplified or out of date, and is the \
                  strongest objection really answered? Watch for leaning on one source, and for a study used \
                  against the side it supports.",
            sees_notes: true,
        },
        Reviewer { name, job, sees_notes: false },
        Reviewer {
            name: "Editor",
            job: "You are a demanding editor. Judge the craft: does the opening earn attention, does \
                  each section build on the one before, does it repeat a fact or point, does every sentence \
                  earn its place, does it sound like a person thinking or like a list of facts and stock \
                  phrases, and does the ending land?",
            sees_notes: false,
        },
    ]
}

/// What every step needs to know about the essay.
#[derive(Clone)]
pub struct Brief<'a> {
    pub request: &'a Request,
    pub title: String,
    pub thesis: &'a str,
    pub notes: &'a str,
}

pub struct Problem {
    /// Counted from 1. 0 means the whole essay.
    pub section: usize,
    pub text: String,
    pub fix: String,
}

pub struct Opinion {
    pub who: &'static str,
    /// Out of 10.
    pub score: i64,
    pub verdict: String,
    pub problems: Vec<Problem>,
}

/// One section's part of the revision plan.
struct Change {
    /// Which section, counted from 0.
    section: usize,
    heading: String,
    changes: Vec<String>,
}

/// Saves a version: its title, sections and reviews.
pub type Keep<'a> = dyn Fn(&str, &Checked, &[Opinion]) -> Result<()> + 'a;

pub type Checked = Vec<(Section, Review)>;

pub struct Revised {
    pub title: String,
    pub essay: Checked,
    pub opinions: Vec<Opinion>,
}

/// Review and revise until the reviewers are satisfied or the rounds run out.
/// `log` gets everything the reviewers said and decided. `keep` gets the first version and each better one.
pub fn revise(
    client: &OpenRouter,
    brief: &Brief,
    mut essay: Checked,
    log: &Path,
    keep: &Keep,
    show: &dyn Fn(Progress),
) -> Result<Revised> {
    // A revision can bring a better title.
    let mut brief = brief.clone();
    let mut history = String::from("# Revisions\n");
    let mut record = |text: String| {
        history += &text;
        fs::write(log, &history).with_context(|| format!("Could not save {}", log.display()))
    };
    let step = |text: &str| show(Progress::Step(text));
    let work = |text: &str| show(Progress::Work(text));

    step("Three reviewers are reading the essay");
    let mut opinions = review(client, &brief, &essay)?;
    step(&scores(&opinions));
    work(&describe(&opinions));
    record(format!("\n## First version\n\n{}", describe(&opinions)))?;
    keep(&brief.title, &essay, &opinions)?;

    // Why the reviewers turned down the last revision, if they did.
    let mut rejected = String::new();
    for round in 1..=MAX_ROUNDS {
        if opinions.iter().all(|opinion| opinion.score >= PASS_SCORE) {
            break;
        }
        step(&format!("Rewriting with their notes, round {round} of up to {MAX_ROUNDS}"));
        let (title, changes) = plan(client, &brief, &essay, &opinions, &rejected)?;
        let renamed = Brief { title, ..brief.clone() };
        let list: Vec<String> = changes
            .iter()
            .map(|change| {
                let changes: Vec<String> = change.changes.iter().map(|change| one_line(change)).collect();
                format!("{}:\n- {}\n", change.heading, changes.join("\n- "))
            })
            .collect();
        let list = list.join("\n");
        step(&format!("Changing {} of {} sections", changes.len(), essay.len()));
        work(&list);
        record(format!("\n## Round {round}\n\n### Plan\n\n{list}"))?;
        let revised = apply(client, &renamed, &essay, &changes)?;

        if texts(&revised) == texts(&essay) {
            record("\nEvery change added a claim the research doesn't back up, so none was kept.\n".into())?;
            step("The changes didn't pass the fact check, so the earlier version stays");
            continue;
        }

        step("The reviewers are comparing both versions");
        let votes = vote(client, (&brief, &essay), (&renamed, &revised), round)?;
        let wins = votes.iter().filter(|vote| vote.for_new).count();
        let list: Vec<String> = votes
            .iter()
            .map(|vote| format!("- {}: {}. {}\n", vote.who, if vote.for_new { "new" } else { "old" }, one_line(&vote.why)))
            .collect();
        let list = list.concat();
        work(&list);
        record(format!("\n### Votes\n\n{list}"))?;
        if wins * 2 <= votes.len() {
            step(&format!("Only {wins} of 3 preferred the new version, so the earlier one stays"));
            let planned: Vec<String> = changes.iter().map(|change| change.changes.join("\n")).collect();
            rejected = format!("The plan was:\n{}\n\nThe votes:\n{list}", planned.join("\n"));
            continue;
        }
        rejected.clear();
        step(&format!("{wins} of 3 reviewers preferred the new version"));
        essay = revised;
        brief = renamed;
        show(Progress::Draft(&join(&texts(&essay))));
        step("Three reviewers are reading the new version");
        opinions = review(client, &brief, &essay)?;
        step(&scores(&opinions));
        work(&describe(&opinions));
        record(format!("\n### Reviews of the new version\n\n{}", describe(&opinions)))?;
        keep(&brief.title, &essay, &opinions)?;
    }
    Ok(Revised { title: brief.title, essay, opinions })
}

fn texts(essay: &Checked) -> Vec<Section> {
    essay.iter().map(|(section, _)| section.clone()).collect()
}

fn scores(opinions: &[Opinion]) -> String {
    let scores: Vec<String> = opinions.iter().map(|o| format!("{} {}/10", o.who, o.score)).collect();
    scores.join(", ")
}

/// The app reads revisions.md and review.md line by line, so every point has to be on one line.
pub(crate) fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn describe(opinions: &[Opinion]) -> String {
    let mut out = String::new();
    for Opinion { who, score, verdict, problems } in opinions {
        out += &format!("{who}, {score}/10: {}\n", one_line(verdict));
        for Problem { section, text, fix } in problems {
            let place = if *section == 0 { "Whole essay".into() } else { format!("Section {section}") };
            out += &format!("- {place}: {} Fix: {}\n", one_line(text), one_line(fix));
        }
        out += "\n";
    }
    out
}

/// The essay with its sections numbered, so the reviewers can point at them.
fn numbered(title: &str, essay: &Checked) -> String {
    let sections = essay.iter().enumerate();
    let sections: String = sections.map(|(i, (s, _))| format!("## Section {}: {}\n\n{}\n\n", i + 1, s.heading, s.text)).collect();
    format!("# {title}\n\n{sections}")
}

/// What this reviewer sees before the essay itself.
fn introduce(reviewer: &Reviewer, brief: &Brief) -> String {
    let notes = brief.notes;
    let notes = match reviewer.sees_notes {
        true => format!("\n\nThe research notes the essay is based on:\n{notes}"),
        false => String::new(),
    };
    let Brief { request, .. } = brief;
    // The reviewers judge the essay as what it was meant to be.
    let (what, style, wishes) = (request.what(), request.style_rules(), request.wishes());
    format!("{} It was written as {what}.{style}{wishes}{notes}", reviewer.job)
}

fn review(client: &OpenRouter, brief: &Brief, essay: &Checked) -> Result<Vec<Opinion>> {
    at_once(reviewers(brief.request).into(), |reviewer: Reviewer| {
        let prompt = format!(
            r#"{intro}

{essay}
Review it honestly. Numbers like [2] are links to sources.

1. Score it from 1 to 10. 5 is competent but forgettable, 7 is good, 8 is ready to publish in {outlet}, 10 is among the best you have read.
2. Give your overall verdict in one or two sentences.
3. List the problems that matter most, at most {most}, worst first. For each, give the section number (0 for the whole essay), what is wrong with the exact words it concerns, and how to fix it. Leave out nitpicks. If nothing serious is wrong, the list is empty.

Reply with only this JSON: {{"score": 6, "verdict": "...", "problems": [{{"section": 1, "problem": "...", "fix": "..."}}]}}"#,
            intro = introduce(&reviewer, brief),
            most = brief.request.most_problems(),
            outlet = brief.request.style.outlet(),
            essay = numbered(&brief.title, essay),
        );
        let text = json!({"type": "string"});
        let problem = object(json!({"section": {"type": "integer"}, "problem": text, "fix": text}));
        let schema = object(json!({
            "score": {"type": "integer"},
            "verdict": text,
            "problems": {"type": "array", "items": problem},
        }));
        client.ask_json(&client.editor, &prompt, schema, |reply| {
            let score = reply["score"].as_i64().context("no score")?;
            ensure!((1..=10).contains(&score), "the score is not between 1 and 10");
            let problems = reply["problems"].as_array().context("no problems list")?;
            let problems = problems
                .iter()
                .map(|problem| {
                    let section = problem["section"].as_u64().context("no section")? as usize;
                    ensure!(section <= essay.len(), "there is no section {section}");
                    Ok(Problem { section, text: string(problem, "problem")?, fix: string(problem, "fix")? })
                })
                .collect::<Result<_>>()?;
            let opinion = Opinion { who: reviewer.name, score, verdict: string(reply, "verdict")?, problems };
            // MiMo Flash has sent a section number where the problem should be.
            let explained = |problem: &Problem| problem.text.split_whitespace().count() > 1;
            ensure!(opinion.problems.iter().all(explained), "a problem without a description");
            // The model sometimes breaks off and fills the rest with markup. Then it has to answer again.
            ensure!(!describe(std::slice::from_ref(&opinion)).contains("</"), "the review is garbled");
            ensure!(score >= PASS_SCORE || !opinion.problems.is_empty(), "a low score without a reason");
            Ok(opinion)
        })
    })
}

/// Turn the three reviews into a title and one list of changes per section.
fn plan(
    client: &OpenRouter,
    brief: &Brief,
    essay: &Checked,
    opinions: &[Opinion],
    rejected: &str,
) -> Result<(String, Vec<Change>)> {
    let lengths: Vec<String> = essay
        .iter()
        .enumerate()
        .map(|(i, (s, review))| format!("Section {}: {} words, should be about {}", i + 1, review.words, s.words))
        .collect();
    let rejected = match rejected {
        "" => String::new(),
        why => format!(
            "\nYou already tried one revision of this version, and the reviewers preferred the essay as it is. \
             Plan fewer, safer changes that keep what they liked.\n{why}\n"
        ),
    };
    let prompt = format!(
        r#"Research notes:
{notes}

The essay "{title}", {what}. Its thesis: {thesis}{style}{wishes}

{essay}
Lengths:
{lengths}

Three reviewers read it:

{reviews}{rejected}
You are the editor in charge. Turn their reviews into one plan the writer can follow.
- Fix what matters most, starting with an argument that doesn't hold or an ending that doesn't land. Merge points that overlap, and where reviewers disagree, decide.
- When a claim is bigger than its evidence, have the writer shrink the claim. Never ask for a sentence about what the sources don't show.
- Only ask for facts that are in the notes. Never ask for new research.
{audience}
- The lengths must hold. Whenever you ask for an explanation or example, say which fact, quote or sentence to cut to make room.
- If something is repeated, say which one section keeps it.
- At most 3 changes per section, each one or two sentences and specific enough to act on without seeing the reviews. Say what to do and leave the wording to the writer. Leave out sections that need no change.
- The writer tends to keep everything. An essay that explains three facts well beats one that lists ten, so be bold about cutting, and quote what goes.
- Put each change under the section whose text it changes, with that section's exact heading. Give a new heading only if the old one is wrong or misleading. Otherwise repeat the old one.

- If the title promises something the essay doesn't show, give a new one that it does. Otherwise repeat the old one.

Reply with only this JSON: {{"title": "...", "sections": [{{"heading": "exact heading, without the number", "new_heading": "...", "changes": ["..."]}}]}}"#,
        notes = brief.notes,
        title = brief.title,
        thesis = brief.thesis,
        what = brief.request.what(),
        style = brief.request.style_rules(),
        wishes = brief.request.wishes(),
        audience = brief.request.reader.revising(),
        essay = numbered(&brief.title, essay),
        lengths = lengths.join("\n"),
        reviews = describe(opinions),
    );
    let changes = json!({"type": "array", "items": {"type": "string"}});
    let section = object(json!({"heading": {"type": "string"}, "new_heading": {"type": "string"}, "changes": changes}));
    let schema = object(json!({"title": {"type": "string"}, "sections": {"type": "array", "items": section}}));
    client.ask_json(&client.editor, &prompt, schema, |reply| {
        // One list per section, in the essay's order, even if the reply splits or shuffles them.
        let sections = essay.iter().enumerate();
        let mut plan: Vec<Change> = sections
            .map(|(section, (s, _))| Change { section, heading: s.heading.clone(), changes: Vec::new() })
            .collect();
        for part in reply["sections"].as_array().context("no sections")? {
            let heading = string(part, "heading")?;
            // By heading, not number: the editor has mixed the numbers up and scrambled an essay.
            let i = essay.iter().position(|(section, _)| section.heading == heading.trim());
            let i = i.with_context(|| format!("there is no section \"{heading}\""))?;
            let new = string(part, "new_heading")?;
            if !new.trim().is_empty() {
                plan[i].heading = new.trim().to_string();
            }
            for change in part["changes"].as_array().context("no changes")? {
                plan[i].changes.push(change.as_str().context("a change is not text")?.to_string());
            }
        }
        plan.retain(|change| !change.changes.is_empty());
        ensure!(!plan.is_empty(), "the plan has no changes");
        let title = string(reply, "title")?.trim().to_string();
        ensure!(!title.is_empty(), "the title is empty");
        Ok((title, plan))
    })
}

/// Rewrite the sections in the plan, in order, each seeing the essay as it stands. Then check their facts.
fn apply(
    client: &OpenRouter,
    brief: &Brief,
    essay: &Checked,
    plan: &[Change],
) -> Result<Checked> {
    let Brief { request, title, thesis, notes } = brief;
    let voice = request.voice();
    let mut sections = texts(essay);
    for Change { section, heading, changes } in plan {
        sections[*section].heading = heading.clone();
        let Section { text, words, .. } = &sections[*section];
        let prompt = format!(
            r#"Research notes:
{notes}

The essay "{title}". Its thesis: {thesis}

{so_far}
Revise only the section "{heading}":
{text}

Make these changes:
- {changes}

Keep what already works. Make it lead on from the section before and into the one after, and don't repeat their facts or points. Aim for {words} words. Return just the paragraphs, with no heading.{ending}"#,
            so_far = join(&sections),
            changes = changes.join("\n- "),
            ending = if section + 1 == sections.len() { ENDING } else { "" },
        );
        let ask = Ask { models: &client.writer, system: Some(&voice), prompt: &prompt, ..Ask::default() };
        sections[*section].text = client.ask(ask)?.text.trim().to_string();
    }

    let whole = join(&sections);
    at_once(sections.into_iter().zip(essay).collect(), |(section, before): (Section, &(Section, Review))| {
        if section.text == before.0.text {
            return Ok(before.clone());
        }
        let after = check_and_fix(client, request, notes, thesis, &whole, section)?;
        // Better writing is no excuse for a new wrong fact.
        let worse = after.1.unsupported.len() > before.1.unsupported.len();
        Ok(if worse { before.clone() } else { after })
    })
}

struct Vote {
    who: &'static str,
    for_new: bool,
    why: String,
}

/// Each reviewer picks the better version without being told which one is new.
fn vote(
    client: &OpenRouter,
    old: (&Brief, &Checked),
    new: (&Brief, &Checked),
    round: usize,
) -> Result<Vec<Vote>> {
    at_once(reviewers(old.0.request).into_iter().enumerate().collect(), |(i, reviewer): (usize, Reviewer)| {
        // Models lean towards one position, so the new version isn't always in the same one.
        let new_first = (i + round).is_multiple_of(2);
        let (a, b) = if new_first { (new, old) } else { (old, new) };
        let prompt = format!(
            r#"{intro}

Here are two versions of the essay.

=== VERSION A ===

{a}
=== VERSION B ===

{b}
=== END ===

Which version is the better essay, judged by your job above? Weigh the whole essay, not one detail, and don't favor a version for being longer.

Reply with only this JSON: {{"why": "one sentence", "better": "A"}}"#,
            intro = introduce(&reviewer, old.0),
            a = numbered(&a.0.title, a.1),
            b = numbered(&b.0.title, b.1),
        );
        let schema = object(json!({
            "why": {"type": "string"},
            "better": {"type": "string", "enum": ["A", "B"]},
        }));
        client.ask_json(&client.editor, &prompt, schema, |reply| {
            let better = string(reply, "better")?;
            ensure!(better == "A" || better == "B", "the vote is not A or B");
            // The log says "new" and "old", so say which letter was which.
            let why = format!("{} (A was the {} version)", string(reply, "why")?, if new_first { "new" } else { "old" });
            Ok(Vote { who: reviewer.name, for_new: (better == "A") == new_first, why })
        })
    })
}

/// A JSON schema for an object that needs all of these properties.
fn object(properties: Value) -> Value {
    let names: Vec<&String> = properties.as_object().into_iter().flat_map(|p| p.keys()).collect();
    json!({"type": "object", "required": names, "properties": properties, "additionalProperties": false})
}

fn string(value: &Value, name: &str) -> Result<String> {
    value[name].as_str().map(str::to_string).with_context(|| format!("no {name}"))
}

/// review.md: what the reviewers think of the finished essay, then what is still wrong in each section.
pub fn report(essay: &Checked, opinions: &[Opinion]) -> String {
    let about = |section: usize| {
        let mut out = String::new();
        for opinion in opinions {
            for problem in opinion.problems.iter().filter(|p| p.section == section) {
                out += &format!("- {}: {}\n", opinion.who, one_line(&problem.text));
            }
        }
        out
    };
    let mut out = String::from("# Review\n\n");
    for Opinion { who, score, verdict, .. } in opinions {
        out += &format!("- {who}, {score}/10: {}\n", one_line(verdict));
    }
    let whole = about(0);
    if !whole.is_empty() {
        out += &format!("\nAbout the whole essay:\n\n{whole}");
    }
    for (i, (section, review)) in essay.iter().enumerate() {
        let mut problems: String = review.problems().iter().map(|p| format!("- {}\n", one_line(p))).collect();
        problems += &about(i + 1);
        if problems.is_empty() {
            problems = "No problems found.\n".into();
        }
        out += &format!("\n## {}\n\n{} words (target {})\n\n{problems}", section.heading, review.words, review.target);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static RUNS: AtomicUsize = AtomicUsize::new(0);

    /// Revises a two-section essay with fake answers. The writer sends ten new words, and
    /// reviewers prefer the new version if `like_new`. Each review takes the next score.
    fn run(scores: Vec<i64>, like_new: bool, wrong_after: bool) -> (Checked, Vec<Opinion>, String) {
        let scores = Mutex::new(scores.into_iter().flat_map(|s| [s; 3]).collect::<Vec<_>>());
        let written = AtomicUsize::new(0);
        let client = OpenRouter::with(move |_, body| {
            let body = body.unwrap();
            let prompt = body["messages"].as_array().unwrap().last().unwrap()["content"].as_str().unwrap();
            let schema = &body["response_format"]["json_schema"]["schema"]["properties"];
            let content = if schema["score"].is_object() {
                let problem = json!({"section": 1, "problem": "Dull opening", "fix": "Cut"});
                json!({"score": scores.lock().unwrap().remove(0), "verdict": "V", "problems": [problem]})
            } else if schema["better"].is_object() {
                let first = prompt.split("=== VERSION B").next().unwrap();
                let new_first = first.contains("new new");
                json!({"why": "W", "better": if new_first == like_new { "A" } else { "B" }})
            } else if schema["sections"].is_object() {
                let heading = if prompt.contains("Section 1: One") { "One" } else { "Uno" };
                json!({"title": "T2", "sections": [{"heading": heading, "new_heading": "Uno", "changes": ["Cut"]}]})
            } else if schema["unsupported"].is_object() {
                let claims = if wrong_after { vec![json!({"claim": "new", "why": "made up"})] } else { vec![] };
                json!({"unsupported": claims})
            } else {
                json!(format!("{}{}", "new ".repeat(9), written.fetch_add(1, Ordering::SeqCst)))
            };
            let content = content.as_str().map(str::to_string).unwrap_or_else(|| content.to_string());
            Ok((200, json!({"choices": [{"message": {"content": content}}]}).to_string()))
        });
        let part = |heading: &str| {
            let text = "old ".repeat(10);
            let section = Section { heading: heading.into(), plan: String::new(), words: 10, text };
            (section, Review { unsupported: vec![], words: 10, target: 10, figures: 0, most_figures: 3 })
        };
        let n = RUNS.fetch_add(1, Ordering::SeqCst);
        let log = std::env::temp_dir().join(format!("autoessay-log-{}-{n}", std::process::id()));
        let request = Request::default();
        let brief = Brief { request: &request, title: "T".into(), thesis: "H", notes: "N" };
        let Revised { essay, opinions, .. } = revise(&client, &brief, vec![part("One"), part("Two")], &log, &|_, _, _| Ok(()), &|_| ()).unwrap();
        let history = fs::read_to_string(&log).unwrap();
        fs::remove_file(log).unwrap();
        (essay, opinions, history)
    }

    #[test]
    fn a_good_essay_is_left_alone() {
        let (essay, _, history) = run(vec![8], true, false);
        assert!(essay[0].0.text.starts_with("old") && !history.contains("Round 1"));
    }

    #[test]
    fn a_preferred_revision_is_kept_and_only_touches_the_planned_section() {
        let (essay, opinions, history) = run(vec![5, 9], true, false);
        assert!(essay[0].0.text.starts_with("new") && essay[1].0.text.starts_with("old"));
        assert_eq!((opinions[0].score, essay[0].0.heading.as_str()), (9, "Uno"));
        assert!(!history.contains("Round 2"), "it stops once the reviewers are satisfied");
    }

    #[test]
    fn a_revision_the_reviewers_dislike_is_thrown_away() {
        let (essay, opinions, history) = run(vec![5], false, false);
        assert!(essay[0].0.text.starts_with("old"));
        assert_eq!(opinions[0].score, 5);
        assert!(history.contains("Round 2"), "it gets one more try");
    }

    #[test]
    fn a_revision_that_adds_a_wrong_fact_is_undone() {
        let (essay, _, history) = run(vec![5], true, true);
        assert!(essay[0].0.text.starts_with("old") && essay[0].1.unsupported.is_empty());
        assert!(!history.contains("Votes"));
    }

    #[test]
    fn revising_stops_after_the_last_round() {
        let (_, _, history) = run(vec![5; 3], true, false);
        assert!(history.contains("Round 2") && !history.contains("Round 3"));
    }

    #[test]
    fn a_review_with_a_number_for_a_problem_is_asked_for_again() {
        let asked = Mutex::new(Vec::new());
        let client = OpenRouter::with(move |_, body| {
            let body = body.unwrap();
            let schema = &body["response_format"]["json_schema"]["schema"]["properties"]["problems"]["items"];
            assert_eq!(schema["required"], json!(["section", "problem", "fix"]), "the order models fill them in");
            let mut asked = asked.lock().unwrap();
            let text = if asked.contains(&body["messages"]) { "Dull opening" } else { "2" };
            asked.push(body["messages"].clone());
            let review = json!({"score": 5, "verdict": "V", "problems": [{"section": 0, "problem": text, "fix": "Cut"}]});
            Ok((200, json!({"choices": [{"message": {"content": review.to_string()}}]}).to_string()))
        });
        let request = Request::default();
        let brief = Brief { request: &request, title: "T".into(), thesis: "H", notes: "N" };
        let opinions = review(&client, &brief, &Vec::new()).unwrap();
        assert!(opinions.iter().all(|opinion| opinion.problems[0].text == "Dull opening"));
    }

    #[test]
    fn the_report_puts_each_problem_in_its_section() {
        let (essay, opinions, _) = run(vec![8], true, false);
        let report = report(&essay, &opinions[..1]);
        let expected = "# Review\n\n- Expert, 8/10: V\n\n## One\n\n10 words (target 10)\n\n- Expert: Dull opening\n\
                        \n## Two\n\n10 words (target 10)\n\nNo problems found.\n";
        assert_eq!(report, expected);
    }
}
