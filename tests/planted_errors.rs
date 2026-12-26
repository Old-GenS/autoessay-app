//! Puts errors into a correct section and a plan, and checks that the real models catch them.
//! Uses your OpenRouter key and costs about a cent: `cargo test --test planted_errors -- --ignored`
//! Put `REVIEWER=free WRITER=free` in front to use the free models instead.

use autoessay::check::{check_section, count_words};
use autoessay::key::{Service, find_key};
use autoessay::openrouter::OpenRouter;
use autoessay::request::Request;
use autoessay::write::{Outline, Section, check_plan};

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

fn client() -> OpenRouter {
    let (key, _) = find_key(Service::OpenRouter).unwrap().expect("no key: run autoessay keys add");
    let pick = |name: &str| std::env::var(name).ok();
    OpenRouter::new(&key).unwrap().choose(pick("WRITER"), pick("REVIEWER")).unwrap()
}

/// A real run once planned a whole essay as sums about a restaurant bill.
#[test]
#[ignore = "calls the real OpenRouter"]
fn the_writer_turns_down_a_plan_that_is_off_the_topic() {
    let client = client();
    let request = Request { topic: "Should employers try a four-day week?".into(), words: 600, ..Request::default() };
    let good = [
        ("What the pilot showed", "Claim: most employers who tried it kept it, 56 of 61 in the UK pilot [1]."),
        ("The case against", "Claim: the gains may fade [2], and resignations did not change in Sweden [4], so a trial must be reviewed."),
        ("Why a trial is worth it", "Claim: a trial can be undone, so the risk is small next to what the UK firms gained."),
    ];
    let sums = [
        ("Calculating a 20% tip on $58", "0.20 × 58 = 11.60. Tip is $11.60; total is $69.60 [1]."),
        ("Splitting $69.60 four ways", "69.60 ÷ 4 = 17.40. Each person pays $17.40 [2]."),
        ("Rounding and the remainder", "$17.63 × 4 = $70.52, a $0.02 overcharge [3]."),
    ];
    for (name, plan, fit) in [("good", good, true), ("sums", sums, false)] {
        let section = |(heading, plan): (&str, &str)| Section { heading: heading.into(), plan: plan.into(), words: 200, text: String::new() };
        let sections = plan.map(section).to_vec();
        let outline = Outline { title: "The Shorter Week".into(), thesis: "Employers should try it.".into(), sections };
        let problems = check_plan(&client, &request, NOTES, &outline).unwrap();
        println!("{name}: {problems:?}");
        assert_eq!(problems.is_empty(), fit, "{name}: {problems:?}");
    }
    println!("Cost ${:.4}", client.spent());
}

#[test]
#[ignore = "calls the real OpenRouter"]
fn the_editor_catches_planted_errors() {
    let client = client();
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
