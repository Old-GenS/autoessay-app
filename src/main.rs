use std::io::{IsTerminal, Read};
use std::path::Path;
use std::process::ExitCode;

use anyhow::{Context, Result};
use autoessay::key::{Service, add_key, find_key};
use autoessay::openrouter::{Ask, OpenRouter};
use autoessay::panel::Opinion;
use autoessay::papers::Library;
use autoessay::request::{Reader, Request, Style};
use autoessay::write::{Finished, Progress, essay_folder, write_essay};
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Manage your keys
    Keys {
        #[command(subcommand)]
        action: Keys,
    },
    /// Make real calls to prove OpenRouter works
    Check,
    /// Write an essay on a topic
    Write {
        topic: String,
        #[arg(long, default_value_t = 1000, value_parser = clap::value_parser!(u32).range(100..=10_000))]
        words: u32,
        #[arg(long, value_enum, default_value_t)]
        style: Style,
        /// Who it is for
        #[arg(long, value_enum, default_value_t)]
        reader: Reader,
        /// Anything the writer should know or do, like "focus on Canada"
        #[arg(long, default_value = "")]
        notes: String,
        /// The OpenRouter model that writes, or "free" for free ones. DeepSeek V4.1 Flash 1214 if left out
        #[arg(long)]
        writer: Option<String>,
        /// The OpenRouter model that researches, checks and reviews, or "free". MiMo V2.6 Flash if left out
        #[arg(long)]
        reviewer: Option<String>,
    },
}

#[derive(Subcommand)]
enum Keys {
    /// Paste your key: it is tested, then saved
    Add {
        /// openalex is optional: a free key for finding research papers
        #[arg(value_enum, default_value = "openrouter")]
        service: Service,
    },
}

fn main() -> ExitCode {
    let done = match Cli::parse().command {
        Command::Keys { action: Keys::Add { service } } => paste_key(service),
        Command::Check => check(),
        Command::Write { topic, words, style, reader, notes, writer, reviewer } => {
            write(&Request { topic, words: words as usize, style, reader, notes }, writer, reviewer)
        }
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("FAILED: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn connect() -> Result<(OpenRouter, String)> {
    let (key, source) = find_key(Service::OpenRouter)?.context("No key yet. Run: autoessay keys add")?;
    Ok((OpenRouter::new(&key)?, source))
}

fn paste_key(service: Service) -> Result<()> {
    let key = if std::io::stdin().is_terminal() {
        rpassword::prompt_password(format!("Paste the {service:?} API key (it stays hidden), then press Return: "))?
    } else {
        let mut piped = String::new();
        std::io::stdin().read_to_string(&mut piped)?;
        piped
    };
    let file = add_key(service, &key).context("Nothing was saved")?;
    println!("The key works. Saved it to {}", file.display());
    match service {
        Service::OpenRouter => check(),
        Service::OpenAlex => Ok(()),
    }
}

/// Prove the connection works, one step at a time.
fn check() -> Result<()> {
    let (client, source) = connect()?;
    println!("1. Key: found in {source}");
    let left = match client.key_info()?["limit_remaining"].as_f64() {
        Some(left) => format!("${left:.2} left on this key"),
        None => "no key limit".to_string(),
    };
    println!("2. Key accepted by OpenRouter ({left})");
    for (step, job, models) in [(3, "Writer", &client.writer), (4, "Editor", &client.editor)] {
        let prompt = "In one short sentence, say why city trees matter.";
        let answer = client.ask(Ask { models, prompt, ..Ask::default() })?;
        println!("{step}. {job} {} answered: {}", answer.model, answer.text.trim());
    }
    println!("Everything works. (${:.6})", client.spent());
    Ok(())
}

fn write(request: &Request, writer: Option<String>, reviewer: Option<String>) -> Result<()> {
    let client = connect()?.0.choose(writer, reviewer)?;
    let folder = essay_folder(Path::new("essays"), &request.topic);
    let show = |progress: Progress| {
        match progress {
            Progress::Step(text) => println!("\n{text}..."),
            Progress::Work(text) => println!("\n{text}"),
            _ => {}
        }
    };
    let library = Library::new(find_key(Service::OpenAlex)?.map(|(key, _)| key))?;
    let Finished { essay, reviews, opinions } = write_essay(&client, &library, request, &folder, &show).with_context(|| {
        let (folder, spent) = (folder.display(), client.spent());
        format!("Anything finished so far is in {folder} (${spent:.4} spent)")
    })?;
    let total: usize = reviews.iter().map(|review| review.words).sum();
    println!("Done: {} ({total} words, ${:.4})", essay.display(), client.spent());
    for Opinion { who, score, verdict, .. } in &opinions {
        println!("{who}: {score}/10. {verdict}");
    }
    let weak = reviews.iter().filter(|review| !review.problems().is_empty()).count();
    if weak > 0 {
        let claims: usize = reviews.iter().map(|review| review.unsupported.len()).sum();
        println!("{weak} of {} sections still have problems, {claims} unsupported claims.", reviews.len());
    }
    println!("Review: {}", folder.join("review.md").display());
    Ok(())
}
