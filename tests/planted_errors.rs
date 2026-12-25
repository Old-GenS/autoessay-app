//! Puts errors into a correct section and checks that the real editor model catches them.
//! Uses your OpenRouter key and costs about a cent: `cargo test --test planted_errors -- --ignored`
//! Put `REVIEWER=free` in front to use the free models instead.

use autoessay::check::{check_section, count_words};
use autoessay::key::{Service, find_key};
use autoessay::openrouter::OpenRouter;
use autoessay::request::Request;
use autoessay::write::Section;

const NOTES: &str = "\
- In the UK pilot, 61 companies and about 2,900 workers tried a four-day week from June to December 2022 [1]
- 56 of the 61 companies (92%) continued with it after the pilot [1]
- Resignations fell 57% over the trial period [1]
- A review of 31 academic studies found benefits may fade and monitoring can intensify [2]
- In 12 firms, output per hour rose while weekly hours fell 18.9% [3]
- A 2023 trial in 40 Swedish offices found no change in resignations [4]";

const GOOD: &str = "\
In the UK pilot, 61 companies and about 2,900 workers tried a four-day week, and 56 of the companies \
kept it [1]. Resignations fell 57% [1]. The case is not closed: a review of 31 academic studies found \
that benefits may fade [2]. Still, a policy that most employers choose to keep deserves a serious look.";

#[test]
#[ignore = "calls the real OpenRouter"]
fn the_editor_catches_planted_errors() {
    let (key, _) = find_key(Service::OpenRouter).unwrap().expect("no key: run autoessay keys add");
    let client = OpenRouter::new(&key).unwrap().choose(None, std::env::var("REVIEWER").ok()).unwrap();
    let cases = [
        ("nothing planted", GOOD.to_string(), None),
        ("changed number", GOOD.replace("57%", "75%"), Some("75%")),
        ("swapped source", GOOD.replace("fade [2]", "fade [3]"), Some("fade")),
        ("invented study", format!("{GOOD} A 2021 Harvard study agreed [1]."), Some("Harvard")),
        ("invented figure", format!("{GOOD} Heart attacks fell 31% [3]."), Some("31%")),
        ("ignored evidence", format!("{GOOD} A shorter week makes fewer people quit wherever it is tried [1]."), Some("fewer people quit")),
        ("overclaim", format!("{GOOD} Every trial ever run has raised profits."), Some("Every trial")),
    ];
    let failures: Vec<String> = std::thread::scope(|scope| {
        let client = &client;
        let running: Vec<_> = cases
            .into_iter()
            .map(|(name, text, planted)| {
                scope.spawn(move || {
                    let words = count_words(&text);
                    let section = Section { heading: "The pilot".into(), plan: String::new(), words, text };
                    let review = check_section(client, &Request::default(), NOTES, "Employers should try it.", &section).unwrap();
                    let claims: Vec<&str> = review.unsupported.iter().map(|c| c.text.as_str()).collect();
                    println!("{name}: flagged {claims:?}");
                    let right = match planted {
                        None => claims.is_empty(),
                        Some(error) => claims.iter().any(|claim| claim.contains(error)),
                    };
                    (!right).then(|| format!("{name}: {claims:?}"))
                })
            })
            .collect();
        running.into_iter().filter_map(|thread| thread.join().unwrap()).collect()
    });
    println!("Cost ${:.4}", client.spent());
    assert!(failures.is_empty(), "{failures:#?}");
}
