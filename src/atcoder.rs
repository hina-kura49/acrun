//! Fetching and parsing AtCoder pages. AtCoder has no public API, so this reads the HTML.

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use scraper::{ElementRef, Html, Selector};

use crate::config;

pub const BASE_URL: &str = "https://atcoder.jp";

#[derive(Debug, Clone, PartialEq)]
pub struct TaskRef {
    /// Label shown in the task list, e.g. `A`.
    pub label: String,
    /// Task screen name, e.g. `abc387_a`.
    pub id: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    pub input: String,
    pub output: String,
}

/// How the samples of a page were found. Anything other than `Headings` means
/// the page no longer looks the way acrun expects.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Strategy {
    /// `入力例 1` / `Sample Input 1` headings followed by a `<pre>`.
    Headings,
    /// `<pre id="pre-sample0">`, ... The ids are added by AtCoder's script in the
    /// browser, so they show up in pages saved from a browser (or if AtCoder ever
    /// renders them on the server).
    SampleIds,
    /// The blocks AtCoder's script marks as samples (`h3 + pre`, `pre.prettyprint`),
    /// whatever the headings say.
    SampleBlocks,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TaskPage {
    pub samples: Vec<Sample>,
    pub time_limit_ms: Option<u64>,
    /// `None` when no strategy found any sample.
    pub found_by: Option<Strategy>,
    /// The page has a task statement or a time limit, so samples were expected.
    pub looks_like_task: bool,
    /// The statement as Markdown, written to `problem.md`.
    pub statement: Option<String>,
}

pub const ISSUES_URL: &str = "https://github.com/hina-kura49/acrun/issues";

/// A link that opens a prefilled issue about a page acrun could not read.
pub fn layout_change_issue_url(task_url: &str) -> String {
    let task = task_url
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default();
    let title = format!("AtCoder page layout changed ({task})");
    let body = format!(
        "acrun {} could not read the samples of {task_url}",
        env!("CARGO_PKG_VERSION")
    );
    format!(
        "{ISSUES_URL}/new?labels=atcoder-change&title={}&body={}",
        percent_encode(&title),
        percent_encode(&body)
    )
}

fn percent_encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Contest ids, task ids and labels become directory names, URLs and parts of commands,
/// so only plain ids are accepted (`abc387`, `abc387_a`, `adt_easy_20261002_2`, `A`).
/// Anything else (`../x`, `/abs`, `a&calc`) comes from a broken or hostile source.
pub fn is_safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Accepts `abc387`, `https://atcoder.jp/contests/abc387` or any URL under it.
pub fn parse_contest_id(input: &str) -> Result<String> {
    let input = input.trim().trim_end_matches('/');
    let id = match input.split("/contests/").nth(1) {
        Some(rest) => rest.split(['/', '?', '#']).next().unwrap_or_default(),
        None => input,
    };
    if is_safe_id(id) {
        return Ok(id.to_string());
    }
    bail!("could not read a contest id from `{input}`")
}

/// Splits `https://atcoder.jp/contests/<contest>/tasks/<task>` into its parts.
pub fn parse_task_url(url: &str) -> Result<(String, String)> {
    let rest = url.split("/contests/").nth(1).unwrap_or_default();
    let mut parts = rest.split(['/', '?', '#']);
    match (parts.next(), parts.next(), parts.next()) {
        (Some(contest), Some("tasks"), Some(task)) if is_safe_id(contest) && is_safe_id(task) => {
            Ok((contest.to_string(), task.to_string()))
        }
        _ => bail!(
            "`{url}` is not an AtCoder task URL (https://atcoder.jp/contests/<contest>/tasks/<task>)"
        ),
    }
}

/// AtCoder pages are a few hundred KB; anything far larger is not a task page.
const MAX_PAGE_BYTES: u64 = 16 << 20;

/// Reads a response body, refusing more than `limit` bytes (a huge or endless
/// response, or a compressed one that expands to gigabytes).
pub fn read_body(response: reqwest::blocking::Response, limit: u64) -> Result<String> {
    use std::io::Read;
    let url = response.url().to_string();
    let mut body = Vec::new();
    response
        .take(limit + 1)
        .read_to_end(&mut body)
        .with_context(|| format!("failed to read {url}"))?;
    if body.len() as u64 > limit {
        bail!("{url} sent more than {} MB; giving up", limit >> 20);
    }
    Ok(String::from_utf8_lossy(&body).into_owned())
}

pub struct Client {
    http: reqwest::blocking::Client,
    session: Option<String>,
}

impl Client {
    pub fn new() -> Result<Self> {
        let http = reqwest::blocking::Client::builder()
            .user_agent(concat!(
                "acrun/",
                env!("CARGO_PKG_VERSION"),
                " (+https://github.com/hina-kura49/acrun)"
            ))
            .timeout(Duration::from_secs(20))
            .build()?;
        Ok(Client {
            http,
            session: read_session(),
        })
    }

    pub fn get(&self, url: &str) -> Result<String> {
        let mut request = self.http.get(url);
        if let Some(session) = &self.session {
            request = request.header(reqwest::header::COOKIE, format!("REVEL_SESSION={session}"));
        }
        let response = request
            .send()
            .with_context(|| format!("failed to fetch {url}"))?;
        let status = response.status();
        if !status.is_success() {
            let hint = if status == reqwest::StatusCode::NOT_FOUND && self.session.is_none() {
                " (if the contest is running, you may need `acrun login`)"
            } else {
                ""
            };
            bail!("{url} returned {status}{hint}");
        }
        read_body(response, MAX_PAGE_BYTES)
    }

    pub fn tasks(&self, contest: &str) -> Result<Vec<TaskRef>> {
        let url = format!("{BASE_URL}/contests/{contest}/tasks");
        let tasks = parse_task_list(&self.get(&url)?, contest);
        if tasks.is_empty() {
            bail!(
                "no tasks found at {url} (the contest may not have started, or you may need `acrun login`)"
            );
        }
        Ok(tasks)
    }

    pub fn task_page(&self, url: &str) -> Result<TaskPage> {
        Ok(parse_task_page(&self.get(url)?))
    }
}

/// Where `acrun login` stores the copied `REVEL_SESSION` cookie.
pub fn session_file() -> PathBuf {
    config::config_dir().join("session")
}

fn read_session() -> Option<String> {
    let value = fs::read_to_string(session_file()).ok()?;
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_string())
}

fn selector(css: &str) -> Selector {
    Selector::parse(css).expect("valid selector")
}

fn text_of(element: ElementRef) -> String {
    element.text().collect::<String>()
}

pub fn parse_task_list(html: &str, contest: &str) -> Vec<TaskRef> {
    let doc = Html::parse_document(html);
    let row = selector("table tbody tr");
    let first_link = selector("td a");
    let prefix = format!("/contests/{contest}/tasks/");
    let mut tasks = Vec::new();
    for tr in doc.select(&row) {
        let Some(link) = tr.select(&first_link).next() else {
            continue;
        };
        let Some(href) = link.value().attr("href") else {
            continue;
        };
        let Some(id) = href.strip_prefix(&prefix) else {
            continue;
        };
        let label = text_of(link).trim().to_string();
        if !is_safe_id(&label) || !is_safe_id(id) || tasks.iter().any(|t: &TaskRef| t.id == id) {
            continue;
        }
        tasks.push(TaskRef {
            label,
            id: id.to_string(),
            url: format!("{BASE_URL}{href}"),
        });
    }
    tasks
}

#[derive(Debug, PartialEq)]
enum SampleKind {
    Input,
    Output,
}

/// Reads headings like `入力例 1`, `出力例 2`, `Sample Input 3`.
fn sample_heading(title: &str) -> Option<(SampleKind, usize)> {
    const PREFIXES: [(&str, SampleKind); 4] = [
        ("入力例", SampleKind::Input),
        ("出力例", SampleKind::Output),
        ("Sample Input", SampleKind::Input),
        ("Sample Output", SampleKind::Output),
    ];
    let title = title.trim();
    let (kind, rest) = PREFIXES
        .into_iter()
        .find_map(|(p, kind)| title.strip_prefix(p).map(|rest| (kind, rest)))?;
    let digits: String = rest
        .trim()
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    Some((kind, digits.parse().ok()?))
}

/// The HTML parser already drops the newline right after `<pre>`, so a leading empty
/// line left here is part of the sample (an output whose first line is empty).
fn normalize_sample(text: &str) -> String {
    let mut text = text.replace("\r\n", "\n");
    let trimmed = text.trim_end_matches(['\n', ' ']).len();
    text.truncate(trimmed);
    text.push('\n');
    text
}

/// Finds the `<pre>` after a sample heading: either a sibling (`<h3/><pre/>`)
/// or inside a following sibling (`<h3/><section><pre/></section>`, used by old contests).
fn sample_block<'a>(heading: ElementRef<'a>, pre: &Selector) -> Option<ElementRef<'a>> {
    for sibling in heading.next_siblings().filter_map(ElementRef::wrap) {
        match sibling.value().name() {
            "pre" => return Some(sibling),
            "h3" => return None,
            _ => {
                if let Some(found) = sibling.select(pre).next() {
                    return Some(found);
                }
            }
        }
    }
    None
}

type FindSamples = fn(ElementRef) -> Vec<Sample>;

pub fn parse_task_page(html: &str) -> TaskPage {
    let doc = Html::parse_document(html);
    let statement = doc.select(&selector("#task-statement")).next();
    // Newer pages have both Japanese and English statements; read one of them only.
    let scope = doc
        .select(&selector("span.lang-ja"))
        .next()
        .or(statement)
        .unwrap_or_else(|| doc.root_element());

    let strategies: [(Strategy, FindSamples); 3] = [
        (Strategy::Headings, samples_by_headings),
        (Strategy::SampleIds, samples_by_ids),
        (Strategy::SampleBlocks, samples_by_blocks),
    ];
    let (samples, found_by) = strategies
        .into_iter()
        .map(|(strategy, find)| (find(scope), strategy))
        .find(|(samples, _)| !samples.is_empty())
        .map_or((Vec::new(), None), |(samples, strategy)| {
            (samples, Some(strategy))
        });

    let time_limit_ms = parse_time_limit(&text_of(doc.root_element()));
    TaskPage {
        samples,
        time_limit_ms,
        found_by,
        looks_like_task: statement.is_some() || time_limit_ms.is_some(),
        statement: crate::statement::to_markdown(html),
    }
}

fn samples_by_headings(scope: ElementRef) -> Vec<Sample> {
    let h3 = selector("h3");
    let pre_sel = selector("pre");
    let mut inputs: Vec<(usize, String)> = Vec::new();
    let mut outputs: Vec<(usize, String)> = Vec::new();
    for heading in scope.select(&h3) {
        let Some((kind, n)) = sample_heading(&text_of(heading)) else {
            continue;
        };
        let Some(pre) = sample_block(heading, &pre_sel) else {
            continue;
        };
        let list = if kind == SampleKind::Input {
            &mut inputs
        } else {
            &mut outputs
        };
        if !list.iter().any(|(m, _)| *m == n) {
            list.push((n, normalize_sample(&text_of(pre))));
        }
    }
    inputs.sort_by_key(|(n, _)| *n);
    inputs
        .into_iter()
        .filter_map(|(n, input)| {
            let output = outputs.iter().find(|(m, _)| *m == n)?.1.clone();
            Some(Sample { input, output })
        })
        .collect()
}

fn samples_by_ids(scope: ElementRef) -> Vec<Sample> {
    pair_blocks(scope.select(&selector(r#"pre[id^="pre-sample"]"#)))
}

fn samples_by_blocks(scope: ElementRef) -> Vec<Sample> {
    pair_blocks(scope.select(&selector("h3 + pre, pre.prettyprint")))
}

/// Pairs sample blocks in page order as input, output, input, output, ...
/// Input/output format blocks (inside `.io-style` or containing `<var>`) are skipped.
fn pair_blocks<'a>(blocks: impl Iterator<Item = ElementRef<'a>>) -> Vec<Sample> {
    let var = selector("var");
    let texts: Vec<String> = blocks
        .filter(|pre| !pre.value().classes().any(|c| c == "source-code-for-copy"))
        .filter(|pre| pre.select(&var).next().is_none())
        .filter(|pre| {
            !pre.ancestors()
                .filter_map(ElementRef::wrap)
                .any(|a| a.value().classes().any(|c| c == "io-style"))
        })
        .map(|pre| normalize_sample(&text_of(pre)))
        .collect();
    if !texts.len().is_multiple_of(2) {
        return Vec::new();
    }
    texts
        .chunks(2)
        .map(|pair| Sample {
            input: pair[0].clone(),
            output: pair[1].clone(),
        })
        .collect()
}

/// Reads `実行時間制限: 2 sec` / `Time Limit: 2000 msec` (old pages put a space before the colon).
fn parse_time_limit(text: &str) -> Option<u64> {
    // Every place a prefix appears, in page order: statements also say things like
    // `実行時間制限が通常と異なります`, which must not hide the real `Time Limit: 4 sec`.
    let mut starts: Vec<usize> = ["実行時間制限", "Time Limit"]
        .iter()
        .flat_map(|p| text.match_indices(p).map(|(i, m)| i + m.len()))
        .collect();
    starts.sort_unstable();
    starts
        .into_iter()
        .find_map(|start| time_limit_at(&text[start..]))
}

fn time_limit_at(text: &str) -> Option<u64> {
    let rest = text.trim_start().strip_prefix(':')?.trim_start();
    let number: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let value: f64 = number.parse().ok()?;
    let unit = rest[number.len()..].trim_start();
    if unit.starts_with("msec") || unit.starts_with("ms") {
        Some(value as u64)
    } else if unit.starts_with("sec") || unit.starts_with('s') {
        Some((value * 1000.0) as u64)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> String {
        let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
    }

    fn sample(input: &str, output: &str) -> Sample {
        Sample {
            input: input.into(),
            output: output.into(),
        }
    }

    #[test]
    fn parses_new_style_page_once() {
        let page = parse_task_page(&fixture("new_style.html"));
        assert_eq!(
            page.samples,
            vec![sample("20 25\n", "2025\n"), sample("3 < 4\n", "Yes\n")]
        );
        assert_eq!(page.found_by, Some(Strategy::Headings));
        assert_eq!(page.time_limit_ms, Some(2000));
        assert!(page.looks_like_task);
    }

    #[test]
    fn parses_old_style_page() {
        let page = parse_task_page(&fixture("old_style.html"));
        assert_eq!(
            page.samples,
            vec![sample("15\n10\n", "5\n"), sample("5\n20\n", "-15\n")]
        );
        assert_eq!(page.found_by, Some(Strategy::Headings));
        assert_eq!(page.time_limit_ms, Some(2000));
    }

    #[test]
    fn falls_back_to_sample_ids() {
        let page = parse_task_page(&fixture("sample_ids.html"));
        assert_eq!(
            page.samples,
            vec![sample("3\n1 2 3\n", "6\n"), sample("1\n100\n", "100\n")]
        );
        assert_eq!(page.found_by, Some(Strategy::SampleIds));
    }

    #[test]
    fn falls_back_to_sample_blocks() {
        let page = parse_task_page(&fixture("sample_blocks.html"));
        assert_eq!(page.samples, vec![sample("abc\n", "cba\n")]);
        assert_eq!(page.found_by, Some(Strategy::SampleBlocks));
    }

    #[test]
    fn reports_a_changed_layout() {
        let page = parse_task_page(&fixture("layout_changed.html"));
        assert!(page.samples.is_empty());
        assert_eq!(page.found_by, None);
        assert!(page.looks_like_task);
    }

    #[test]
    fn tells_other_pages_apart() {
        let page = parse_task_page("<html><body><h1>Sign In</h1></body></html>");
        assert!(page.samples.is_empty());
        assert!(!page.looks_like_task);
    }

    #[test]
    fn builds_issue_links() {
        let url = layout_change_issue_url("https://atcoder.jp/contests/abc387/tasks/abc387_a");
        assert!(url.starts_with(
            "https://github.com/hina-kura49/acrun/issues/new?labels=atcoder-change&title=AtCoder%20page%20layout%20changed%20%28abc387_a%29&body="
        ));
        assert!(url.contains("https%3A%2F%2Fatcoder.jp%2Fcontests%2Fabc387%2Ftasks%2Fabc387_a"));
    }

    #[test]
    fn parses_task_list() {
        let html = r#"<table><tbody>
<tr><td class="text-center"><a href="/contests/abc387/tasks/abc387_a">A</a></td><td><a href="/contests/abc387/tasks/abc387_a">Happy New Year 2025</a></td></tr>
<tr><td class="text-center"><a href="/contests/abc387/tasks/abc387_b">B</a></td><td><a href="/contests/abc387/tasks/abc387_b">9x9 Sum</a></td></tr>
</tbody></table>"#;
        let tasks = parse_task_list(html, "abc387");
        assert_eq!(tasks.len(), 2);
        assert_eq!(tasks[1].label, "B");
        assert_eq!(tasks[1].id, "abc387_b");
        assert_eq!(
            tasks[1].url,
            "https://atcoder.jp/contests/abc387/tasks/abc387_b"
        );
    }

    #[test]
    fn rejects_ids_that_could_escape_a_directory_or_a_command() {
        for bad in [
            "", "..", "../x", "/abs", "a b", "a&calc", "a;b", "a|b", "a{dir}", "あ",
        ] {
            assert!(!is_safe_id(bad), "{bad:?}");
        }
        for good in [
            "abc387",
            "abc387_a",
            "adt_easy_20261002_2",
            "A",
            "Ex",
            "abc-x",
        ] {
            assert!(is_safe_id(good), "{good:?}");
        }
        assert!(parse_contest_id("https://atcoder.jp/contests/..%2F/tasks").is_err());
        assert!(parse_task_url("https://atcoder.jp/contests/abc1/tasks/a&calc").is_err());
        let html = r#"<table><tbody>
<tr><td><a href="/contests/abc1/tasks/abc1_a">../../x</a></td></tr>
<tr><td><a href="/contests/abc1/tasks/abc1_b">B</a></td></tr>
</tbody></table>"#;
        let tasks = parse_task_list(html, "abc1");
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].label, "B");
    }

    #[test]
    fn reads_contest_ids_and_task_urls() {
        assert_eq!(parse_contest_id("abc387").unwrap(), "abc387");
        assert_eq!(
            parse_contest_id("https://atcoder.jp/contests/adt_easy_20261002_2/tasks/abc387_a")
                .unwrap(),
            "adt_easy_20261002_2"
        );
        assert!(parse_contest_id("not a contest").is_err());
        assert_eq!(
            parse_task_url("https://atcoder.jp/contests/abc387/tasks/abc387_a?lang=en").unwrap(),
            ("abc387".to_string(), "abc387_a".to_string())
        );
        assert!(parse_task_url("https://atcoder.jp/contests/abc387").is_err());
    }

    #[test]
    fn reads_the_time_limit_after_other_mentions() {
        let text = "実行時間制限が通常と異なります。 Time Limit: 4 sec / Memory Limit: 1024 MiB";
        assert_eq!(parse_time_limit(text), Some(4000));
    }

    #[test]
    fn keeps_a_leading_empty_line_of_a_sample() {
        assert_eq!(normalize_sample("\n3\n"), "\n3\n");
        assert_eq!(normalize_sample("3\r\n\r\n"), "3\n");
    }

    #[test]
    fn reads_time_limits() {
        assert_eq!(
            parse_time_limit("Time Limit: 2000 msec / Memory Limit: 1024 MiB"),
            Some(2000)
        );
        assert_eq!(parse_time_limit("実行時間制限: 0.5 sec"), Some(500));
        assert_eq!(parse_time_limit("nothing here"), None);
    }

    #[test]
    fn reads_sample_headings() {
        assert_eq!(sample_heading("入力例 3"), Some((SampleKind::Input, 3)));
        assert_eq!(
            sample_heading("Sample Output 12"),
            Some((SampleKind::Output, 12))
        );
        assert_eq!(sample_heading("入力"), None);
    }
}
