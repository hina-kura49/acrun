//! Live checks against atcoder.jp, run by `.github/workflows/atcoder-canary.yml`.
//!
//! They are `#[ignore]`d, so `cargo test` never touches the network. Run them with
//! `cargo test --test canary -- --ignored --test-threads=1`. Requests are kept at
//! least `GAP` apart and a full run makes 5 of them.

use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use serde::Deserialize;

const GAP: Duration = Duration::from_millis(1500);
const USER_AGENT: &str = concat!(
    "acrun/",
    env!("CARGO_PKG_VERSION"),
    " canary (+https://github.com/hina-kura49/acrun)"
);

static LAST_REQUEST: Mutex<Option<Instant>> = Mutex::new(None);

/// Waits until `GAP` has passed since the previous request of this run.
fn polite() {
    let mut last = LAST_REQUEST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(at) = *last {
        let elapsed = at.elapsed();
        if elapsed < GAP {
            thread::sleep(GAP - elapsed);
        }
    }
    *last = Some(Instant::now());
}

#[derive(Deserialize)]
struct Expected {
    task: Vec<Task>,
}

#[derive(Deserialize)]
struct Task {
    url: String,
    samples: Vec<(String, String)>,
}

/// Runs `acrun fetch <url>` into `dir` and returns its stderr.
fn fetch(url: &str, dir: &Path) -> String {
    polite();
    let config = dir.join("config");
    fs::create_dir_all(&config).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_acrun"))
        .args(["fetch", url, "--dir"])
        .arg(dir.join("task"))
        .env("ACRUN_CONFIG_DIR", &config)
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        output.status.success(),
        "acrun fetch {url} failed:\n{stderr}"
    );
    stderr
}

/// Reads `sample-N.in` / `sample-N.out` written by `acrun fetch`.
fn samples(dir: &Path) -> Vec<(String, String)> {
    let tests = dir.join("task/tests");
    (1..)
        .map_while(|n| {
            let input = fs::read_to_string(tests.join(format!("sample-{n}.in"))).ok()?;
            let output = fs::read_to_string(tests.join(format!("sample-{n}.out"))).ok()?;
            Some((input, output))
        })
        .collect()
}

#[test]
#[ignore = "fetches atcoder.jp"]
fn known_tasks_parse_as_expected() {
    let text = fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/canary.toml"
    ))
    .unwrap();
    let expected: Expected = toml::from_str(&text).unwrap();
    let mut failures = Vec::new();
    for task in &expected.task {
        let dir = tempfile::tempdir().unwrap();
        let stderr = fetch(&task.url, dir.path());
        if stderr.contains("warning:") {
            failures.push(format!("{}: acrun warned:\n{stderr}", task.url));
        }
        let got = samples(dir.path());
        if got != task.samples {
            failures.push(format!(
                "{}: samples differ\nexpected: {:?}\n     got: {got:?}",
                task.url, task.samples
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// Finds the newest finished ABC on the contest archive.
fn latest_abc() -> String {
    polite();
    let html = reqwest::blocking::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(20))
        .build()
        .unwrap()
        .get("https://atcoder.jp/contests/archive")
        .send()
        .and_then(|r| r.error_for_status())
        .and_then(|r| r.text())
        .expect("failed to fetch the contest archive");
    html.split("href=\"/contests/")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .find(|id| {
            id.strip_prefix("abc")
                .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
        })
        .expect("no ABC found on https://atcoder.jp/contests/archive")
        .to_string()
}

#[test]
#[ignore = "fetches atcoder.jp"]
fn latest_abc_a_has_samples() {
    let contest = latest_abc();
    let url = format!("https://atcoder.jp/contests/{contest}/tasks/{contest}_a");
    let dir = tempfile::tempdir().unwrap();
    let stderr = fetch(&url, dir.path());
    assert!(
        !stderr.contains("warning:"),
        "{url}: acrun warned:\n{stderr}"
    );
    let got = samples(dir.path());
    assert!(
        !got.is_empty()
            && got
                .iter()
                .all(|(i, o)| !i.trim().is_empty() && !o.trim().is_empty()),
        "{url}: no usable samples: {got:?}"
    );
}
