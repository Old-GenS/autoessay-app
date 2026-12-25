//! Finds research papers in OpenAlex, a free index of published research. It includes journals, arXiv,
//! PubMed and working papers. It needs no key for about 100 searches a day.

use std::collections::HashSet;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use reqwest::Url;
use serde_json::{Value, json};

use crate::check::at_once;
use crate::openrouter::{OpenRouter, Source};
use crate::request::Request;

const SEARCH: &str = "https://api.openalex.org/works";
const PER_SEARCH: usize = 8;
const MOST_PAPERS: usize = 20;
/// Characters of an abstract. Some records hold a whole report there.
const LONGEST_ABSTRACT: usize = 1800;

/// Fetches a URL and returns the reply's text.
type Get = Box<dyn Fn(&str) -> Result<String> + Send + Sync>;

pub struct Library {
    get: Get,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Paper {
    pub url: String,
    /// "Cats et al. (2016). The prospects of fare-free public transport. Transportation"
    pub reference: String,
    title: String,
    cited: u64,
    summary: String,
}

impl Library {
    pub fn new() -> Result<Self> {
        let http = reqwest::blocking::Client::builder().timeout(Duration::from_secs(30)).build()?;
        Ok(Self::with(move |url| {
            let reply = http.get(url).send().context("Could not reach OpenAlex")?;
            let status = reply.status();
            let text = reply.text().context("The connection to OpenAlex dropped")?;
            match status.as_u16() {
                200 => Ok(text),
                429 => bail!("OpenAlex has no free searches left today"),
                _ => bail!("OpenAlex answered HTTP {status}"),
            }
        }))
    }

    /// A library with its own way of fetching, so tests need no network.
    pub fn with(get: impl Fn(&str) -> Result<String> + Send + Sync + 'static) -> Self {
        Self { get: Box::new(get) }
    }

    /// Papers on the topic, and what went wrong if a search failed.
    pub fn find(&self, client: &OpenRouter, request: &Request) -> Result<(Vec<Paper>, Option<String>)> {
        let searches = choose_searches(client, request)?;
        let found = at_once(searches, |search| Ok(self.search(&search)))?;
        let mut problem = None;
        let mut lists = Vec::new();
        for result in found {
            match result {
                Ok(papers) => lists.push(papers),
                Err(error) => problem = Some(format!("{error:#}")),
            }
        }
        Ok((merge(lists), problem))
    }

    fn search(&self, search: &str) -> Result<Vec<Paper>> {
        let url = Url::parse_with_params(SEARCH, [
            ("search", search),
            ("filter", "is_retracted:false,has_abstract:true,has_doi:true"),
            ("per-page", &PER_SEARCH.to_string()),
            ("select", "title,doi,publication_year,cited_by_count,authorships,primary_location,abstract_inverted_index"),
        ])?;
        let reply: Value = serde_json::from_str(&(self.get)(url.as_str())?).context("OpenAlex sent something else than JSON")?;
        let results = reply["results"].as_array().context("OpenAlex sent no results list")?;
        Ok(results.iter().filter_map(read_paper).collect())
    }
}

/// The papers, for the researcher to read.
pub fn describe(papers: &[Paper]) -> String {
    let one = |paper: &Paper| {
        format!("{}\nURL: {}\nCited {} times\nAbstract: {}", paper.reference, paper.url, paper.cited, paper.summary)
    };
    papers.iter().map(one).collect::<Vec<_>>().join("\n\n")
}

pub fn sources(papers: &[Paper]) -> Vec<Source> {
    papers.iter().map(|paper| Source { url: paper.url.clone(), title: paper.reference.clone() }).collect()
}

/// An index matches words, so it needs short searches in the words researchers use.
fn choose_searches(client: &OpenRouter, request: &Request) -> Result<Vec<String>> {
    let prompt = format!(
        "Essay topic: {topic}{wishes}\n\n\
         Write 4 searches for an index of research papers, to find studies this essay can rest on. Each is 2 to 6 \
         words that would appear in a paper's title or abstract, in the terms researchers use, with no quotes, \
         years or operators. Cover different angles: the main effect, how it works, the strongest case against, and \
         reviews of the research.\n\n\
         Reply with only this JSON: {{\"searches\": [\"...\"]}}",
        topic = request.topic,
        wishes = request.wishes(),
    );
    let schema = json!({
        "type": "object",
        "properties": {"searches": {"type": "array", "items": {"type": "string"}}},
        "required": ["searches"],
        "additionalProperties": false,
    });
    client.ask_json(&client.editor, &prompt, schema, |reply| {
        let searches = reply["searches"].as_array().context("no searches")?.iter();
        let searches: Vec<String> =
            searches.filter_map(|s| s.as_str()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).take(4).collect();
        ensure!(!searches.is_empty(), "no searches");
        Ok(searches)
    })
}

fn read_paper(work: &Value) -> Option<Paper> {
    let clean = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let title = clean(work["title"].as_str()?);
    let names: Vec<&str> =
        work["authorships"].as_array()?.iter().filter_map(|a| a["author"]["display_name"].as_str()).collect();
    let last = |name: &str| {
        let last = name.split_whitespace().last().unwrap_or(name);
        last.trim_matches(|c: char| !c.is_alphanumeric()).to_string()
    };
    let authors = match names[..] {
        [] => return None,
        [one] => last(one),
        [one, two] => format!("{} & {}", last(one), last(two)),
        [first, ..] => format!("{} et al.", last(first)),
    };
    let year = work["publication_year"].as_u64()?;
    let place = work["primary_location"]["source"]["display_name"].as_str().map(|name| format!(". {}", clean(name)));
    let summary: String = abstract_text(&work["abstract_inverted_index"])?.chars().take(LONGEST_ABSTRACT).collect();
    Some(Paper {
        url: work["doi"].as_str()?.to_string(),
        reference: format!("{authors} ({year}). {title}{}", place.unwrap_or_default()),
        title: title.to_lowercase(),
        cited: work["cited_by_count"].as_u64().unwrap_or(0),
        summary,
    })
}

/// OpenAlex stores an abstract as each word with its places in the text.
fn abstract_text(index: &Value) -> Option<String> {
    let mut words: Vec<(u64, &str)> = Vec::new();
    for (word, places) in index.as_object()? {
        words.extend(places.as_array()?.iter().filter_map(Value::as_u64).map(|place| (place, word.as_str())));
    }
    words.sort();
    Some(words.iter().map(|(_, word)| *word).collect::<Vec<_>>().join(" "))
}

/// The best of every search first. A working paper and its journal version count as one: the most cited.
fn merge(lists: Vec<Vec<Paper>>) -> Vec<Paper> {
    let mut best: Vec<Paper> = Vec::new();
    for place in 0..PER_SEARCH {
        for paper in lists.iter().filter_map(|list| list.get(place)) {
            match best.iter_mut().find(|seen| seen.title == paper.title || seen.url == paper.url) {
                Some(seen) if seen.cited < paper.cited => *seen = paper.clone(),
                Some(_) => {}
                None => best.push(paper.clone()),
            }
        }
    }
    let mut urls = HashSet::new();
    best.retain(|paper| urls.insert(paper.url.clone()));
    best.truncate(MOST_PAPERS);
    best
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn work(title: &str, doi: &str, cited: u64) -> Value {
        json!({"title": title, "doi": format!("https://doi.org/{doi}"), "publication_year": 2016, "cited_by_count": cited,
            "authorships": [{"author": {"display_name": "Oded Cats"}}, {"author": {"display_name": "Yusak (Susilo)"}}],
            "primary_location": {"source": {"display_name": "Transportation"}},
            "abstract_inverted_index": {"rose": [1], "Ridership": [0], "3%": [2, 4], "then": [3]}})
    }

    #[test]
    fn papers_are_read_and_their_versions_merged() {
        let first = read_paper(&work("Free  transit", "10.1/a", 5)).unwrap();
        assert_eq!(first.reference, "Cats & Susilo (2016). Free transit. Transportation");
        assert_eq!(first.summary, "Ridership rose 3% then 3%");
        let journal = read_paper(&work("Free Transit", "10.1/b", 50)).unwrap();
        let other = read_paper(&work("Other", "10.1/c", 1)).unwrap();
        assert_eq!(merge(vec![vec![first], vec![journal.clone(), other.clone()]]), [journal, other]);
        assert!(read_paper(&json!({"title": "No abstract", "doi": "https://doi.org/1"})).is_none());
    }

    #[test]
    fn a_failed_search_is_reported_and_the_others_still_count() {
        let client = OpenRouter::with(|_, _| {
            let content = json!({"searches": ["free transit", "down"]}).to_string();
            Ok((200, json!({"choices": [{"message": {"content": content}}]}).to_string()))
        });
        let library = Library::with(|url| {
            ensure!(!url.contains("search=down"), "OpenAlex answered HTTP 500");
            assert!(url.contains("search=free+transit") && url.contains("is_retracted%3Afalse"), "{url}");
            Ok(json!({"results": [work("Free transit", "10.1/a", 5)]}).to_string())
        });
        let (papers, problem) = library.find(&client, &Request::default()).unwrap();
        assert_eq!((papers.len(), problem.unwrap().as_str()), (1, "OpenAlex answered HTTP 500"));
    }
}
