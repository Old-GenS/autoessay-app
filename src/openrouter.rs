//! The only code that talks to OpenRouter.

use std::sync::Mutex;
use std::thread::sleep;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};

/// A run makes dozens of calls, so one dropped connection must not end it.
const TRIES: u32 = 5;
const BASE_URL: &str = "https://openrouter.ai/api/v1";

/// Sends one request (path, JSON body) and returns the HTTP status and the reply's text.
type Send = Box<dyn Fn(&str, Option<&Value>) -> Result<(u16, String)> + std::marker::Send + Sync>;

pub struct OpenRouter {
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

#[derive(Default)]
pub struct Ask<'a> {
    /// In order of preference. The next one is used when one is busy or down.
    pub models: &'a [&'a str],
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
        Self { send: Box::new(send), spent: Mutex::new(0.0), pause: Duration::ZERO }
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

        let reply = self.call("/chat/completions", Some(&body))?;
        *self.spent.lock().unwrap() += reply["usage"]["cost"].as_f64().unwrap_or(0.0);

        let choice = &reply["choices"][0];
        let model = reply["model"].as_str().map_or_else(|| ask.models.join(" or "), str::to_string);
        let reason = choice["finish_reason"].as_str().unwrap_or("none given");
        let text = choice["message"]["content"].as_str().unwrap_or_default();
        if text.trim().is_empty() {
            bail!("{model} sent an empty answer (finish_reason: {reason})");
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
        models: &[&str],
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
    fn call(&self, path: &str, body: Option<&Value>) -> Result<Value> {
        for tried in 1.. {
            match self.call_once(path, body) {
                Err((_, true)) if tried < TRIES => sleep(self.pause * 2u32.pow(tried - 1)),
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
                return Err((explain(error), passing(error["code"].as_i64().unwrap_or(0))));
            }
        }
        if status >= 400 {
            return Err((anyhow!("OpenRouter answered HTTP {status}: {start}"), passing(status.into())));
        }
        Ok(reply)
    }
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
            .ask(Ask { models: &["m/x"], prompt: "Hello", ..Ask::default() })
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
        let ask = Ask { models: &["m/x"], system: Some("Be brief"), prompt: "Hello", ..Ask::default() };
        let answer = client.ask(ask).unwrap();
        assert_eq!((answer.text.as_str(), answer.model.as_str()), ("Hi", "m/x-1"));
        assert_eq!(answer.sources.len(), 1);
        assert_eq!(answer.sources[0].title, "A page");
        assert_eq!(client.spent(), 0.1);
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
            let answer = client.ask(Ask { models: &["m/x"], prompt: "Hello", ..Ask::default() });
            assert_eq!(answer.is_ok(), expected_tries == 2);
            assert_eq!(*tries.lock().unwrap(), expected_tries);
        }
    }

    #[test]
    fn json_in_the_wrong_format_is_asked_for_once_more() {
        let replies = Mutex::new(vec![r#"{"b": 2}"#, r#"{"a": 1}"#]);
        let client = OpenRouter::with(move |_, _| {
            let text = replies.lock().unwrap().remove(0);
            Ok((200, json!({"choices": [{"message": {"content": text}}]}).to_string()))
        });
        let read = |reply: &Value| reply["a"].as_i64().context("no a");
        assert_eq!(client.ask_json(&["m/x"], "p", json!({}), read).unwrap(), 1);
    }
}
