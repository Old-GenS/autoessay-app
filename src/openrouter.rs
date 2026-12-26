//! The only code that talks to OpenRouter.

use std::sync::Mutex;
use std::thread::sleep;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail, ensure};
use serde::Serialize;
use serde_json::{Value, json};

use crate::{EDITOR, FREE_EDITORS, FREE_WRITERS, WRITER};

/// A run makes dozens of calls, so one dropped connection must not end it.
const TRIES: u32 = 5;
/// A model sometimes sends nothing at all. Each try is paid for, so there are fewer.
const EMPTY_TRIES: u32 = 3;
const BASE_URL: &str = "https://openrouter.ai/api/v1";

/// Sends one request (path, JSON body) and returns the HTTP status and the reply's text.
type Send = Box<dyn Fn(&str, Option<&Value>) -> Result<(u16, String)> + std::marker::Send + Sync>;

pub struct OpenRouter {
    /// The models that write, in order of preference.
    pub writer: Vec<String>,
    /// The models that research, plan, check and review.
    pub editor: Vec<String>,
    send: Send,
    spent: Mutex<f64>,
    /// How long to wait before trying again. Doubles each time.
    pause: Duration,
}

#[derive(Debug)]
pub struct Source {
    pub url: String,
    pub title: String,
}

#[derive(Debug)]
pub struct Answer {
    pub text: String,
    pub model: String,
    /// The pages a web search used.
    pub sources: Vec<Source>,
}

#[derive(Debug, Serialize)]
pub struct Model {
    pub id: String,
    pub name: String,
    /// Dollars for a million tokens in and out.
    pub input: f64,
    pub output: f64,
    /// Whether it can search and fill in forms, which the editor's work needs.
    pub can_edit: bool,
}

#[derive(Default)]
pub struct Ask<'a> {
    /// In order of preference. The next one is used when one is busy or down.
    pub models: &'a [String],
    pub system: Option<&'a str>,
    pub prompt: &'a str,
    pub tools: Option<Value>,
    pub schema: Option<Value>,
}

impl OpenRouter {
    pub fn new(key: &str) -> Result<Self> {
        let http = reqwest::blocking::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(600))
            .build()?;
        let key = key.to_string();
        let client = Self::with(move |path, body| {
            let url = format!("{BASE_URL}{path}");
            let request = match body {
                Some(body) => http.post(url).json(body),
                None => http.get(url),
            };
            let reply = request.bearer_auth(&key).send().context("Could not reach OpenRouter")?;
            let status = reply.status().as_u16();
            let text = reply.text().context("The connection to OpenRouter dropped mid-answer")?;
            Ok((status, text))
        });
        Ok(Self { pause: Duration::from_secs(10), ..client })
    }

    /// A client with its own way of sending, so tests need no network.
    pub fn with(
        send: impl Fn(&str, Option<&Value>) -> Result<(u16, String)> + std::marker::Send + Sync + 'static,
    ) -> Self {
        Self { writer: owned(&[WRITER]), editor: owned(&[EDITOR]), send: Box::new(send), spent: Mutex::new(0.0), pause: Duration::ZERO }
    }

    /// Use the models the person picked: an id, or "free" for the free ones. Without a pick, the
    /// default stays.
    pub fn choose(mut self, writer: Option<String>, editor: Option<String>) -> Result<Self> {
        let list = |pick: Option<String>, default: Vec<String>, free: &[&str]| match pick {
            None => default,
            Some(pick) if pick == "free" => owned(free),
            Some(pick) => vec![pick],
        };
        self.writer = list(writer, self.writer, FREE_WRITERS);
        self.editor = list(editor, self.editor, FREE_EDITORS);
        // The free and the paid version of a model are the same model.
        let same = |a: &str, b: &str| a.trim_end_matches(":free") == b.trim_end_matches(":free");
        // A list of free models can do without the one that has the other job.
        if self.writer.len() > 1 {
            self.writer.retain(|a| !self.editor.iter().any(|b| same(a, b)));
        } else {
            self.editor.retain(|a| !self.writer.iter().any(|b| same(a, b)));
        }
        ensure!(
            !self.writer.is_empty() && !self.editor.is_empty(),
            "Pick two different models, so the reviewer doesn't grade its own writing."
        );
        Ok(self)
    }

    /// Every model on OpenRouter that can write an essay, cheapest first.
    pub fn models(&self) -> Result<Vec<Model>> {
        let reply = self.call("/models", None)?;
        let mut models: Vec<Model> =
            reply["data"].as_array().context("OpenRouter sent no model list")?.iter().filter_map(read_model).collect();
        models.sort_by(|a, b| a.output.total_cmp(&b.output).then_with(|| a.name.cmp(&b.name)));
        Ok(models)
    }

    /// Dollars spent through this client, including answers that were thrown away.
    pub fn spent(&self) -> f64 {
        *self.spent.lock().unwrap()
    }

    /// Ask OpenRouter about the key. Free, and fails if the key is bad.
    pub fn key_info(&self) -> Result<Value> {
        Ok(self.call("/key", None)?["data"].take())
    }

    pub fn ask(&self, ask: Ask) -> Result<Answer> {
        let mut messages = Vec::new();
        if let Some(system) = ask.system {
            messages.push(json!({"role": "system", "content": system}));
        }
        messages.push(json!({"role": "user", "content": ask.prompt}));
        let mut body = json!({"models": ask.models, "messages": messages});
        if let Some(tools) = ask.tools {
            body["tools"] = tools;
        }
        if let Some(schema) = ask.schema {
            let schema = json!({"name": "answer", "strict": true, "schema": schema});
            body["response_format"] = json!({"type": "json_schema", "json_schema": schema});
            body["provider"] = json!({"require_parameters": true});
        }

        let mut tried = 0;
        let reply = loop {
            let reply = self.call("/chat/completions", Some(&body))?;
            *self.spent.lock().unwrap() += reply["usage"]["cost"].as_f64().unwrap_or(0.0);
            tried += 1;
            let text = reply["choices"][0]["message"]["content"].as_str().unwrap_or_default();
            if !text.trim().is_empty() || tried == EMPTY_TRIES {
                break reply;
            }
        };

        let choice = &reply["choices"][0];
        let model = reply["model"].as_str().map_or_else(|| ask.models.join(" or "), str::to_string);
        let reason = choice["finish_reason"].as_str().unwrap_or("none given");
        let text = choice["message"]["content"].as_str().unwrap_or_default();
        if text.trim().is_empty() {
            bail!("{model} sent an empty answer {EMPTY_TRIES} times (finish_reason: {reason})");
        }
        if reason == "length" {
            bail!("{model} was cut off before it finished its answer");
        }

        let mut sources: Vec<Source> = Vec::new();
        for note in choice["message"]["annotations"].as_array().into_iter().flatten() {
            let cited = &note["url_citation"];
            let Some(url) = cited["url"].as_str() else { continue };
            if !sources.iter().any(|source| source.url == url) {
                let title = cited["title"].as_str().filter(|title| !title.trim().is_empty()).unwrap_or(url);
                let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
                sources.push(Source { url: url.to_string(), title });
            }
        }
        Ok(Answer { text: text.to_string(), model, sources })
    }

    /// Ask for JSON and return `read(reply)`. Some providers ignore the schema, so ask twice.
    pub fn ask_json<T>(
        &self,
        models: &[String],
        prompt: &str,
        schema: Value,
        read: impl Fn(&Value) -> Result<T>,
    ) -> Result<T> {
        let ask = || self.ask(Ask { models, prompt, schema: Some(schema.clone()), ..Ask::default() });
        let parse = |text: &str| read(&serde_json::from_str(text)?);
        if let Ok(value) = parse(&ask()?.text) {
            return Ok(value);
        }
        let text = ask()?.text;
        parse(&text).with_context(|| {
            let start: String = text.chars().take(300).collect();
            format!("{} answered in the wrong format twice: {start}", models.join(" or "))
        })
    }

    /// Tries again if the trouble is likely to pass: a dropped connection, a rate limit or a server error.
    /// The next model on the list goes first then, because one that hangs would only hang again.
    fn call(&self, path: &str, body: Option<&Value>) -> Result<Value> {
        let mut body = body.cloned();
        for tried in 1.. {
            match self.call_once(path, body.as_ref()) {
                Err((_, true)) if tried < TRIES => {
                    sleep(self.pause * 2u32.pow(tried - 1));
                    if let Some(models) = body.as_mut().and_then(|body| body["models"].as_array_mut()) {
                        models.rotate_left(1);
                    }
                }
                done => return done.map_err(|(error, _)| error),
            }
        }
        unreachable!()
    }

    /// An error comes with whether it is worth trying again.
    fn call_once(&self, path: &str, body: Option<&Value>) -> Result<Value, (anyhow::Error, bool)> {
        let passing = |code: i64| code == 408 || code == 429 || code >= 500;
        let (status, text) = (self.send)(path, body).map_err(|error| (error, true))?;
        let start: String = text.chars().take(300).collect();
        let Ok(reply) = serde_json::from_str::<Value>(&text) else {
            return Err((anyhow!("OpenRouter answered HTTP {status}, not JSON: {start}"), passing(status.into())));
        };
        // A model can fail part way through, and that arrives with HTTP 200 inside the choice.
        for error in [&reply["error"], &reply["choices"][0]["error"]] {
            if error.is_object() {
                let code = error["code"].as_i64().unwrap_or(0);
                // The company running the model lost it. A model OpenRouter doesn't know names no provider.
                let lost = code == 404 && error["metadata"]["provider_name"].is_string();
                return Err((explain(error), passing(code) || lost));
            }
        }
        if status >= 400 {
            return Err((anyhow!("OpenRouter answered HTTP {status}: {start}"), passing(status.into())));
        }
        Ok(reply)
    }
}

fn owned(models: &[&str]) -> Vec<String> {
    models.iter().map(|id| id.to_string()).collect()
}

/// None for models that make something other than text, and for routers, which pick a model themselves
/// and so have no price and could pick the same one twice.
fn read_model(model: &Value) -> Option<Model> {
    let price = |kind: &str| model["pricing"][kind].as_str()?.parse::<f64>().ok().map(|price| price * 1e6);
    let (input, output) = (price("prompt")?, price("completion")?);
    let id = model["id"].as_str()?;
    let only_text = model["architecture"]["output_modalities"] == json!(["text"]);
    if !only_text || input < 0.0 || output < 0.0 || id.starts_with("openrouter/") {
        return None;
    }
    let can = |what: &str| model["supported_parameters"].as_array().is_some_and(|all| all.contains(&json!(what)));
    let can_edit = can("tools") && can("structured_outputs");
    Some(Model { id: id.into(), name: model["name"].as_str().unwrap_or(id).into(), input, output, can_edit })
}

fn explain(error: &Value) -> anyhow::Error {
    let message = error["message"].as_str().unwrap_or("no message");
    let advice = match error["code"].as_i64() {
        Some(401) => "\nOpenRouter does not accept this key. Make a new one at https://openrouter.ai/keys",
        Some(402) => "\nOut of credits, or the key hit its limit. See https://openrouter.ai/credits",
        Some(429) => "\nRate limited. Wait a minute and try again.",
        _ => "",
    };
    anyhow!("OpenRouter error {}: {message}{advice}", error["code"])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hello(status: u16, reply: &str) -> Result<Answer> {
        let reply = reply.to_string();
        OpenRouter::with(move |_, _| Ok((status, reply.clone())))
            .ask(Ask { models: &["m/x".into()], prompt: "Hello", ..Ask::default() })
    }

    #[test]
    fn sends_the_documented_request_and_reads_the_answer() {
        let client = OpenRouter::with(|path, body| {
            assert_eq!(path, "/chat/completions");
            let expected = json!({"models": ["m/x"], "messages": [
                {"role": "system", "content": "Be brief"}, {"role": "user", "content": "Hello"}]});
            assert_eq!(body, Some(&expected));
            let link = json!({"url_citation": {"url": "https://a.example", "title": "A\n  page"}});
            let message = json!({"content": "Hi", "annotations": [link, link]});
            let reply = json!({"model": "m/x-1", "choices": [{"message": message}], "usage": {"cost": 0.1}});
            Ok((200, reply.to_string()))
        });
        let ask = Ask { models: &["m/x".into()], system: Some("Be brief"), prompt: "Hello", ..Ask::default() };
        let answer = client.ask(ask).unwrap();
        assert_eq!((answer.text.as_str(), answer.model.as_str()), ("Hi", "m/x-1"));
        assert_eq!(answer.sources.len(), 1);
        assert_eq!(answer.sources[0].title, "A page");
        assert_eq!(client.spent(), 0.1);
    }

    #[test]
    fn picked_models_are_used_and_never_grade_themselves() {
        let client = || OpenRouter::with(|_, _| bail!("no calls"));
        let id = |id: &str| Some(id.to_string());
        let picked = client().choose(id("a/b"), None).unwrap();
        assert_eq!((picked.writer, picked.editor), (vec!["a/b".to_string()], client().editor));
        let picked = client().choose(id("free"), id("free")).unwrap();
        assert_eq!((picked.writer, picked.editor), (owned(FREE_WRITERS), owned(FREE_EDITORS)));
        let picked = client().choose(id(FREE_EDITORS[0].trim_end_matches(":free")), id("free")).unwrap();
        assert_eq!(picked.editor, FREE_EDITORS[1..]);
        let picked = client().choose(id("free"), id(FREE_WRITERS[0])).unwrap();
        assert_eq!(picked.writer, FREE_WRITERS[1..]);
        for (writer, editor) in [(id("a/b"), id("a/b:free")), (id(EDITOR), None), (None, id(WRITER))] {
            assert!(client().choose(writer, editor).is_err());
        }
    }

    #[test]
    fn the_model_list_has_prices_and_leaves_out_what_cannot_write() {
        let model = |id: &str, price: &str, makes: &str, can: Value| {
            json!({"id": id, "name": id, "pricing": {"prompt": price, "completion": price},
                "architecture": {"output_modalities": [makes]}, "supported_parameters": can})
        };
        let list = json!({"data": [
            model("a/paid", "0.000002", "text", json!(["tools", "structured_outputs"])),
            model("b/free:free", "0", "text", json!(["tools"])),
            model("c/music", "0", "audio", json!([])),
            model("openrouter/auto", "-1", "text", json!([]))]});
        let models = OpenRouter::with(move |_, _| Ok((200, list.to_string()))).models().unwrap();
        let got: Vec<_> = models.iter().map(|m| (m.id.as_str(), m.output, m.can_edit)).collect();
        assert_eq!(got, [("b/free:free", 0.0, false), ("a/paid", 2.0, true)]);
    }

    #[test]
    fn every_failure_says_what_went_wrong() {
        for (status, reply, expected) in [
            (401, r#"{"error": {"code": 401, "message": "User not found."}}"#, "does not accept this key"),
            (402, r#"{"error": {"code": 402, "message": "No credits"}}"#, "Out of credits"),
            (200, r#"{"error": {"code": 502, "message": "Model down"}}"#, "Model down"),
            (200, r#"{"choices": [{"error": {"code": 502, "message": "Died"}}]}"#, "Died"),
            (200, r#"{"choices": [{"message": {"content": null}, "finish_reason": "length"}]}"#, "length"),
            (200, r#"{"choices": [{"message": {"content": "Hal"}, "finish_reason": "length"}]}"#, "cut off"),
            (502, "<html>bad gateway</html>", "HTTP 502"),
        ] {
            let error = hello(status, reply).unwrap_err().to_string();
            assert!(error.contains(expected), "{error}");
        }
    }

    #[test]
    fn passing_trouble_is_tried_again_but_a_bad_key_is_not() {
        for (first, expected_tries) in [
            (None, 2),
            (Some((429, r#"{"error": {"code": 429, "message": "Slow down"}}"#)), 2),
            (Some((200, r#"{"choices": [{"error": {"code": 502, "message": "Died"}}]}"#)), 2),
            (Some((200, r#"{"choices": [{"message": {"content": ""}, "finish_reason": "stop"}]}"#)), 2),
            (Some((404, r#"{"error": {"code": 404, "message": "Provider returned error", "metadata": {"provider_name": "P"}}}"#)), 2),
            (Some((404, r#"{"error": {"code": 404, "message": "No such model"}}"#)), 1),
            (Some((401, r#"{"error": {"code": 401, "message": "User not found."}}"#)), 1),
        ] {
            let tries = std::sync::Arc::new(Mutex::new(0));
            let counted = tries.clone();
            let client = OpenRouter::with(move |_, _| {
                *counted.lock().unwrap() += 1;
                match (*counted.lock().unwrap(), first) {
                    (1, None) => bail!("connection reset"),
                    (1, Some((status, reply))) => Ok((status, reply.to_string())),
                    _ => Ok((200, r#"{"choices": [{"message": {"content": "Hi"}}]}"#.to_string())),
                }
            });
            let answer = client.ask(Ask { models: &["m/x".into()], prompt: "Hello", ..Ask::default() });
            assert_eq!(answer.is_ok(), expected_tries == 2);
            assert_eq!(*tries.lock().unwrap(), expected_tries);
        }
    }

    #[test]
    fn the_next_model_goes_first_after_a_failure() {
        let client = OpenRouter::with(|_, body| match body.unwrap()["models"][0].as_str() {
            Some("m/hangs") => bail!("timed out"),
            _ => Ok((200, r#"{"choices": [{"message": {"content": "Hi"}}]}"#.to_string())),
        });
        let models = ["m/hangs".to_string(), "m/works".to_string()];
        assert_eq!(client.ask(Ask { models: &models, prompt: "Hello", ..Ask::default() }).unwrap().text, "Hi");
    }

    #[test]
    fn a_model_that_only_sends_nothing_is_given_up_on_and_every_try_is_counted() {
        let client = OpenRouter::with(|_, _| {
            Ok((200, r#"{"choices": [{"message": {"content": ""}}], "usage": {"cost": 0.5}}"#.to_string()))
        });
        let error = client.ask(Ask { models: &["m/x".into()], prompt: "Hello", ..Ask::default() }).unwrap_err();
        assert!(error.to_string().contains("empty answer 3 times"), "{error}");
        assert_eq!(client.spent(), 1.5);
    }

    #[test]
    fn json_in_the_wrong_format_is_asked_for_once_more() {
        let replies = Mutex::new(vec![r#"{"b": 2}"#, r#"{"a": 1}"#]);
        let client = OpenRouter::with(move |_, _| {
            let text = replies.lock().unwrap().remove(0);
            Ok((200, json!({"choices": [{"message": {"content": text}}]}).to_string()))
        });
        let read = |reply: &Value| reply["a"].as_i64().context("no a");
        assert_eq!(client.ask_json(&["m/x".into()], "p", json!({}), read).unwrap(), 1);
    }
}
