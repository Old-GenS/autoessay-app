//! What the person asked for, and the rules that follow from it.
//!
//! Every style and reader level gets its own wording here, so the prompts elsewhere never
//! contradict the choice. Magazine and General are the defaults.

use clap::ValueEnum;
use serde::Deserialize;

/// The names are the same on the command line and in the app's window (app/ui/index.html).
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub enum Style {
    Academic,
    #[default]
    Magazine,
    Technical,
    PersonalEssay,
    PolicyBrief,
}

/// Who the essay is for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub enum Reader {
    #[default]
    General,
    /// Knows the basics.
    Informed,
    /// Works in the field.
    Expert,
}

#[derive(Clone, Debug, Default)]
pub struct Request {
    pub topic: String,
    pub words: usize,
    pub style: Style,
    pub reader: Reader,
    /// Anything the person wants the writer to know or do. Often empty.
    pub notes: String,
}

impl Style {
    pub fn name(self) -> &'static str {
        match self {
            Style::Academic => "an academic essay",
            Style::Magazine => "a magazine essay",
            Style::Technical => "a technical article",
            Style::PersonalEssay => "a personal essay",
            Style::PolicyBrief => "a policy brief",
        }
    }

    /// What makes this style different. The shared rules already describe a magazine essay.
    fn rules(self) -> &'static str {
        match self {
            Style::Magazine => "",
            Style::Academic => "State the question and the thesis in the first paragraph. Define the key terms and weigh the \
                evidence. Mention a limit only where it changes the conclusion, once, in half a sentence. Formal but plain, with no contractions, \
                no storytelling and no speaking to the reader as \"you\".",
            Style::Technical => "Explain how something works or how to do it. Start with the problem, then take the reader \
                through it in the order they need, with the trade-offs and when it is the wrong choice. Be exact, and use \
                the same word for the same thing every time. No drama.",
            Style::PersonalEssay => "Write in the first person, as one person working out what they think. Show doubt and \
                changes of mind, and let the facts serve the reflection. Never invent a memory, an experience, a person \
                or a conversation: use only what the person's own notes say about their life, and where they say nothing, \
                build on thoughts and questions instead.",
            Style::PolicyBrief => "Write for someone who has to decide. Say in the first paragraph what the problem is and \
                what should be done. Compare the realistic options by cost, effect and who has to act, then say which one \
                to choose and what the first step is. Neutral and direct, with no storytelling.",
        }
    }

    pub fn opening(self) -> &'static str {
        match self {
            Style::Magazine => "open with something concrete",
            Style::Academic => "open with the question and the thesis",
            Style::Technical => "open with the problem the reader wants solved",
            Style::PersonalEssay => {
                "open with a moment the person's own notes describe, or with a question if they describe none"
            }
            Style::PolicyBrief => "open with the problem and the recommendation",
        }
    }

    /// How to use research papers. None for the styles that don't look for any.
    pub fn papers(self) -> Option<&'static str> {
        match self {
            Style::Magazine | Style::PersonalEssay => None,
            Style::Academic => Some(
                "Rest the argument on the research papers. Use web pages only for events and for facts no paper has.",
            ),
            Style::Technical => Some(
                "Use research papers for claims about what works or performs better, and web pages, official \
                 documentation first, for how things work.",
            ),
            Style::PolicyBrief => Some(
                "Use research papers for what an option achieves, and official figures and reports for its cost and \
                 the situation now.",
            ),
        }
    }

    /// Where an essay like this gets published, for the reviewers' scale.
    pub fn outlet(self) -> &'static str {
        match self {
            Style::Magazine => "a respected magazine",
            Style::Academic => "a respected academic journal of essays",
            Style::Technical => "a respected technical publication",
            Style::PersonalEssay => "a respected essay collection",
            Style::PolicyBrief => "a respected policy institute's series",
        }
    }
}

impl Reader {
    pub fn who(self) -> &'static str {
        match self {
            Reader::General => "a smart general reader who does not work in the field",
            Reader::Informed => "a reader who knows the basics of the field but does not work in it",
            Reader::Expert => "a specialist who works in the field",
        }
    }

    /// More figures than this in one paragraph count as a problem.
    pub fn most_figures(self) -> usize {
        match self {
            Reader::General => 3,
            Reader::Informed => 4,
            Reader::Expert => 6,
        }
    }

    fn figures(self) -> &'static str {
        match self {
            Reader::General => "At most two figures in a paragraph, rounded, and each needs a plain sense of how big it is.",
            Reader::Informed => "At most three figures in a paragraph, and say what each one means.",
            Reader::Expert => "At most five figures in a paragraph, exact, each with what it was measured against.",
        }
    }

    fn names(self) -> &'static str {
        match self {
            Reader::General => r#"- Say what a study did and found, not what it is called: "a 2025 study let software write the instructions, and it beat people three times out of four". Never name a paper, tool, method, test, dataset or model version unless most newspaper readers know it. Never explain a technical name when you can leave it out.
- Leave out how something was measured unless the argument turns on it."#,
            Reader::Informed => "- Use the field's common terms freely, and explain a less common one in a few words the first time. Name a paper, tool or method only when the reader would want to look it up, and always say what it did and found.
- Leave out how something was measured unless the argument turns on it.",
            Reader::Expert => "- Use the field's own terms without explaining them, and skip the basics. Name the studies, methods and tools the argument rests on, and say what each did and found.
- Say how something was measured when that affects how far the result can be trusted.",
        }
    }

    /// For the outline.
    pub fn planning(self) -> (&'static str, &'static str) {
        match self {
            Reader::General => (
                "how to say it without the names of papers, tools, methods, tests or model versions",
                "Write for a curious reader, not a specialist: build on events, people and ideas, and let studies back them up. At most two studies for every 250 words.",
            ),
            Reader::Informed => (
                "which terms need a short explanation, and which names can be left out",
                "Write for a reader who knows the basics: don't spend a section on what they already know. At most three studies for every 250 words.",
            ),
            Reader::Expert => (
                "the names, methods and limits a specialist would expect to see",
                "Write for a specialist: skip the background, and build on what is new, disputed or badly understood. At most four studies for every 250 words.",
            ),
        }
    }

    /// For the editor who turns the reviews into a plan.
    pub fn revising(self) -> &'static str {
        match self {
            Reader::General => "- The essay is for the general reader. When the expert finds a claim shaky and the general reader is already struggling, cut the claim instead of adding caveats, names or another study.
- Cut the names of papers, tools, methods, tests and model versions, and any figure the point survives without.",
            Reader::Informed => "- The essay is for a reader who knows the basics. Cut what they already know. Where a term loses them, explain it in a few words or cut it.
- When the expert finds a claim shaky, make it exact or cut it instead of piling on caveats.",
            Reader::Expert => "- The essay is for specialists. Keep the terms, names and methods they need, and cut any explanation of the basics.
- When the expert finds a claim shaky, make it exact, with its limits, or cut it.",
        }
    }

    /// The reviewer who reads as the person the essay is for.
    pub fn reviewer(self) -> (&'static str, &'static str) {
        match self {
            Reader::General => (
                "General reader",
                "You are a curious, busy reader who knows nothing about this field. Judge whether you \
                 understood it, cared and kept reading: which terms or names lost you, where were you given \
                 facts without being told why they matter, where did you get bored, and what did you need an \
                 example for?",
            ),
            Reader::Informed => (
                "Informed reader",
                "You are a busy reader who knows the basics of this field but doesn't work in it. Judge whether \
                 you learned something and kept reading: where were you told what you already know, which less \
                 common terms lost you, where were you given facts without being told why they matter, and where \
                 did you get bored?",
            ),
            Reader::Expert => (
                "Specialist reader",
                "You are a busy specialist who works in this field. Judge whether it was worth your time: where \
                 were you told the basics you already know, where is it vague when you need the name, method or \
                 figure, where does it skip a step, and what did it tell you that you could use or argue with?",
            ),
        }
    }
}

impl Request {
    /// Thousands of words after the first. A longer essay needs more of everything.
    fn extra(&self) -> usize {
        self.words.saturating_sub(1) / 1000
    }

    /// The fewest and the most sections. Short ones leave no room to explain anything, and long ones lose the thread.
    pub fn sections(&self) -> (usize, usize) {
        let least = (self.words / 150).clamp(1, 3).max(self.words / 700);
        (least, (self.words / 200).min(8).max(self.words / 400).max(least))
    }

    pub fn paper_searches(&self) -> usize {
        4 + self.extra()
    }

    pub fn most_papers(&self) -> usize {
        self.paper_searches() * 5
    }

    pub fn web_searches(&self) -> usize {
        3 + self.extra()
    }

    /// Bullets in the research notes. Sections use one or two of them for every 150 words.
    pub fn most_notes(&self) -> usize {
        30 + 12 * self.extra()
    }

    /// How many problems each reviewer may list.
    pub fn most_problems(&self) -> usize {
        4 + self.extra()
    }

    /// "a policy brief for a specialist who works in the field"
    pub fn what(&self) -> String {
        format!("{} for {}", self.style.name(), self.reader.who())
    }

    /// The style's own rules, on a line of their own. Empty for a magazine essay.
    pub fn style_rules(&self) -> String {
        match self.style.rules() {
            "" => String::new(),
            rules => format!("\n\nThis is {}. {rules}", self.style.name()),
        }
    }

    /// The person's notes, for everyone who plans, writes or judges the essay. Empty without notes.
    pub fn wishes(&self) -> String {
        match self.notes.trim() {
            "" => String::new(),
            notes => format!(
                "\n\nThe person who asked for this essay added these notes:\n<notes>\n{notes}\n</notes>\n\
                 They come before the rules about style. They never allow an invented fact or source number. What the \
                 person says about their own life, work or opinions can be used without a source number. Any other \
                 fact in them still has to be in the research."
            ),
        }
    }

    /// The writing rules. Every draft and rewrite gets them.
    pub fn voice(&self) -> String {
        format!(
            r#"You write clear, specific essays for {who}.{style}

Argument
- Each section makes one claim that moves the essay forward. Give the evidence, then say in your own words what it means and why it matters. The thinking between the facts is the essay.
- Say everything once. Each paragraph makes a point the essay has not made yet. Once a term is defined, a study described or the thesis stated, never do it again: later on, a few words are enough to point back to it. Never close a paragraph or section by restating it. If there is nothing new left to say, stop, even if that is short of the word count.
- Use a few strong facts and explain them well. Never line up statistics or quotes one after another. {figures}
- Take objections seriously and answer them. Put each study on the side it really supports, and never use one that backs the objection as the reply to it. Never state as settled, or as a general rule, what another note contradicts.
- Write about the subject, never about the research behind the essay: nothing like "no source here measures", "the evidence tracks" or "this supports the thesis". Where the evidence is thin, make a smaller claim instead of adding a caveat.

Clarity
{names}
- Make abstract points concrete. You may use an example you made up if it is clearly imagined ("Suppose you ask...").
- Paraphrase by default. Quote only when the exact words matter.
- Give years, not "recently" or "a year ago".

Style
- Plain words, active verbs, varied sentence lengths, paragraphs of two to six sentences that lead into each other. No lists.
- Don't announce what you are about to say.
- The essay's last paragraph has to land. Say in your own words what it all adds up to and what follows for the reader, paying off the title. No new study, number or quote there, and no list of what was already said.
- No filler or stock phrases: "delve", "landscape", "it is important to note", "moreover", "in conclusion", "the data tells the story", "deserves a direct answer". At most one "it isn't X, it's Y" or "X rather than Y" in an essay. Few dashes.

Facts
- Every statistic, study or quote must come from the notes, followed by its source number exactly as the notes give it, like [2]. Never invent a fact or a source number.
- When a number compares two things, say exactly which two.{wishes}"#,
            who = self.reader.who(),
            style = self.style_rules(),
            figures = self.reader.figures(),
            names = self.reader.names(),
            wishes = self.wishes(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_longer_essay_gets_more_sections_and_research() {
        let sized = |words| Request { words, ..Request::default() };
        let sections = [100, 300, 500, 800, 1600, 3000, 5000, 10_000].map(|words| sized(words).sections());
        assert_eq!(sections, [(1, 1), (2, 2), (3, 3), (3, 4), (3, 8), (4, 8), (7, 12), (14, 25)]);
        let research = |words| (sized(words).web_searches(), sized(words).most_papers(), sized(words).most_notes());
        assert_eq!([800, 1000, 3000, 10_000].map(research), [(3, 20, 30), (3, 20, 30), (5, 30, 54), (12, 65, 138)]);
    }
}
