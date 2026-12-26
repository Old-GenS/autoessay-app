//! Finds research papers in OpenAlex, a free index of published research. It includes journals, arXiv,
//! PubMed and working papers. It needs no key for about 100 searches a day, but turns those
//! searches away when it is busy. A free key avoids that.

use std::collections::HashSet;
use std::thread::sleep;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use reqwest::Url;
use serde_json::{Value, json};

use crate::openrouter::{OpenRouter, Source};
use crate::request::Request;

const SEARCH: &str = "https://api.openalex.org/works";
const PER_SEARCH: usize = 8;
/// Characters of an abstract. Some records hold a whole report there.
const LONGEST_ABSTRACT: usize = 1800;

/// Seconds. OpenAlex asks for 10 to 60 when it is busy.
const LONGEST_WAIT: u64 = 60;
const TRIES: u32 = 3;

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

pub struct Found {
    pub papers: Vec<Paper>,
    pub searches: Vec<String>,
    /// What went wrong, if a search failed.
    pub problem: Option<String>,
}

impl Library {
    pub fn new(key: Option<String>) -> Result<Self> {
        let http = reqwest::blocking::Client::builder().timeout(Duration::from_secs(30)).build()?;
        Ok(Self::with(move |url| {
            let fetch = || {
                let mut request = http.get(url);
                if let Some(key) = &key {
                    request = request.bearer_auth(key);
                }
                let reply = request.send().context("Could not reach OpenAlex")?;
                let wait = reply.headers().get("retry-after").and_then(|wait| wait.to_str().ok()?.parse().ok());
                let status = reply.status().as_u16();
                Ok(Reply { status, wait, text: reply.text().context("The connection to OpenAlex dropped")? })
            };
            patiently(fetch, |seconds| sleep(Duration::from_secs(seconds)))
        }))
    }

    /// A library with its own way of fetching, so tests need no network.
    pub fn with(get: impl Fn(&str) -> Result<String> + Send + Sync + 'static) -> Self {
        Self { get: Box::new(get) }
    }

    pub fn find(&self, client: &OpenRouter, request: &Request) -> Result<Found> {
        let searches = choose_searches(client, request)?;
        let mut problem = None;
        let mut lists = Vec::new();
        for search in &searches {
            match self.search_loosely(search) {
                Ok(papers) => lists.push(papers),
                Err(error) => {
                    problem = Some(format!("{error:#}"));
                    // The index is down, so the other searches would only wait for nothing.
                    if lists.is_empty() {
                        break;
                    }
                }
            }
        }
        Ok(Found { papers: merge(lists, request.most_papers()), searches, problem })
    }

    /// Makes one search, which fails if the key is bad.
    pub fn test(&self) -> Result<()> {
        self.search("trees").map(drop)
    }

    /// Without the exact phrase if nothing has it.
    fn search_loosely(&self, search: &str) -> Result<Vec<Paper>> {
        let found = self.search(search)?;
        if found.is_empty() { self.search(&search.replace('"', "")) } else { Ok(found) }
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

struct Reply {
    status: u16,
    /// Seconds OpenAlex asks us to wait before trying again.
    wait: Option<u64>,
    text: String,
}

/// OpenAlex turns searches without a key away for a few seconds when it is busy, and says how long to wait.
/// A long wait means the day's free searches are used up.
fn patiently(fetch: impl Fn() -> Result<Reply>, wait: impl Fn(u64)) -> Result<String> {
    for tried in 1.. {
        let reply = fetch()?;
        match (reply.status, reply.wait) {
            (200, _) => return Ok(reply.text),
            (429, Some(seconds)) if seconds > LONGEST_WAIT => bail!("OpenAlex has no free searches left today"),
            (429 | 500.., seconds) if tried < TRIES => wait(seconds.unwrap_or(10).min(LONGEST_WAIT) + 1),
            (429 | 500.., _) => bail!("OpenAlex is too busy right now"),
            (401, _) => bail!("OpenAlex does not accept this key"),
            (status, _) => bail!("OpenAlex answered HTTP {status}"),
        }
    }
    unreachable!()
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

/// An index matches words, so it needs short searches in the words researchers use. The subject is searched
/// as an exact phrase. Without that, "prompt engineering office workers" finds studies of sit-stand desks.
fn choose_searches(client: &OpenRouter, request: &Request) -> Result<Vec<String>> {
    let prompt = format!(
        "Essay topic: {topic}{wishes}\n\n\
         Write {count} searches for an index of research papers, to find studies this essay can rest on. Each has two parts:\n\
         - subject: the essay's exact subject, 1 to 3 words, as researchers write it in a title. It is matched as an \
         exact phrase, so use different names for the same subject across the searches if researchers do.\n\
         - angle: 1 to 3 more words that narrow it down.\n\
         If the topic or the notes say which people or setting the essay is about, use them as the angle of at least half the \
         searches, because other searches mostly find papers on the subject's inner workings. Stay away from anything the \
         notes leave out. Cover the main effect, what people do with it, the strongest case against, and reviews of \
         the research. No quotes, years or operators.\n\n\
         Reply with only this JSON: {{\"searches\": [{{\"subject\": \"...\", \"angle\": \"...\"}}]}}",
        count = request.paper_searches(),
        topic = request.topic,
        wishes = request.wishes(),
    );
    let text = json!({"type": "string"});
    let search = json!({
        "type": "object",
        "properties": {"subject": text, "angle": text},
        "required": ["subject", "angle"],
        "additionalProperties": false,
    });
    let schema = json!({
        "type": "object",
        "properties": {"searches": {"type": "array", "items": search}},
        "required": ["searches"],
        "additionalProperties": false,
    });
    client.ask_json(&client.editor, &prompt, schema, |reply| {
        let part = |search: &Value, name: &str| {
            let text = search[name].as_str().unwrap_or_default().replace('"', " ");
            text.split_whitespace().collect::<Vec<_>>().join(" ")
        };
        let searches = reply["searches"].as_array().context("no searches")?.iter();
        let searches: Vec<String> = searches
            .map(|search| (part(search, "subject"), part(search, "angle")))
            .filter(|(subject, _)| !subject.is_empty())
            .map(|(subject, angle)| format!("\"{subject}\" {angle}").trim_end().to_string())
            .take(request.paper_searches())
            .collect();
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
fn merge(lists: Vec<Vec<Paper>>, most: usize) -> Vec<Paper> {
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
    best.truncate(most);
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
        assert_eq!(merge(vec![vec![first], vec![journal.clone(), other.clone()]], 20), [journal, other]);
        assert!(read_paper(&json!({"title": "No abstract", "doi": "https://doi.org/1"})).is_none());
    }

    #[test]
    fn a_failed_search_is_reported_and_the_others_still_count() {
        let client = OpenRouter::with(|_, _| {
            let content = json!({"searches": [
                {"subject": "free \"transit\"", "angle": "equity"}, {"subject": "rare", "angle": "phrase"}, {"subject": "down", "angle": ""}]}).to_string();
            Ok((200, json!({"choices": [{"message": {"content": content}}]}).to_string()))
        });
        let library = Library::with(|url| {
            ensure!(!url.contains("search=%22down%22&"), "OpenAlex answered HTTP 500");
            assert!(url.contains("is_retracted%3Afalse"), "{url}");
            let results = if url.contains("search=%22free+transit%22+equity&") {
                json!([work("Free transit", "10.1/a", 5)])
            } else if url.contains("search=rare+phrase&") {
                json!([work("Rare", "10.1/b", 5)])
            } else {
                json!([])
            };
            Ok(json!({"results": results}).to_string())
        });
        let Found { papers, problem, .. } = library.find(&client, &Request::default()).unwrap();
        assert_eq!((papers.len(), problem.unwrap().as_str()), (2, "OpenAlex answered HTTP 500"));
    }

    #[test]
    fn a_busy_index_is_asked_again_but_not_forever() {
        let run = |replies: &[(u16, Option<u64>)]| {
            let (replies, waited) = (std::cell::RefCell::new(replies.to_vec()), std::cell::RefCell::new(Vec::new()));
            let fetch = || {
                let (status, wait) = replies.borrow_mut().remove(0);
                Ok(Reply { status, wait, text: "papers".into() })
            };
            let result = patiently(fetch, |seconds| waited.borrow_mut().push(seconds));
            (result.map_err(|error| error.to_string()), waited.into_inner())
        };
        assert_eq!(run(&[(429, Some(11)), (429, None), (200, None)]), (Ok("papers".into()), vec![12, 11]));
        assert_eq!(run(&[(429, Some(40_000))]), (Err("OpenAlex has no free searches left today".into()), vec![]));
        assert_eq!(run(&[(503, Some(60)); 3]), (Err("OpenAlex is too busy right now".into()), vec![61; 2]));
        assert_eq!(run(&[(401, None)]).0, Err("OpenAlex does not accept this key".into()));
    }
}
