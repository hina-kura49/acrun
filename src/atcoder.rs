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

#[derive(Debug, Clone, PartialEq)]
pub struct TaskPage {
    pub samples: Vec<Sample>,
    pub time_limit_ms: Option<u64>,
}

/// Accepts `abc387`, `https://atcoder.jp/contests/abc387` or any URL under it.
pub fn parse_contest_id(input: &str) -> Result<String> {
    let input = input.trim().trim_end_matches('/');
    if let Some(rest) = input.split("/contests/").nth(1) {
        let id = rest.split(['/', '?', '#']).next().unwrap_or_default();
        if !id.is_empty() {
            return Ok(id.to_string());
        }
    } else if !input.is_empty()
        && input
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Ok(input.to_string());
    }
    bail!("could not read a contest id from `{input}`")
}

/// Splits `https://atcoder.jp/contests/<contest>/tasks/<task>` into its parts.
pub fn parse_task_url(url: &str) -> Result<(String, String)> {
    let rest = url.split("/contests/").nth(1).unwrap_or_default();
    let mut parts = rest.split(['/', '?', '#']);
    match (parts.next(), parts.next(), parts.next()) {
        (Some(contest), Some("tasks"), Some(task)) if !contest.is_empty() && !task.is_empty() => {
            Ok((contest.to_string(), task.to_string()))
        }
        _ => bail!(
            "`{url}` is not an AtCoder task URL (https://atcoder.jp/contests/<contest>/tasks/<task>)"
        ),
    }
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
        Ok(response.text()?)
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
        if label.is_empty() || tasks.iter().any(|t: &TaskRef| t.id == id) {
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

fn normalize_sample(text: &str) -> String {
    let mut text = text.replace("\r\n", "\n");
    while text.starts_with('\n') {
        text.remove(0);
    }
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

pub fn parse_task_page(html: &str) -> TaskPage {
    let doc = Html::parse_document(html);
    let lang_ja = selector("span.lang-ja");
    let h3 = selector("h3");
    let pre_sel = selector("pre");
    // Newer pages have both Japanese and English statements; read one of them only.
    let scope = doc
        .select(&lang_ja)
        .next()
        .unwrap_or_else(|| doc.root_element());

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
    let samples = inputs
        .into_iter()
        .filter_map(|(n, input)| {
            let output = outputs.iter().find(|(m, _)| *m == n)?.1.clone();
            Some(Sample { input, output })
        })
        .collect();

    TaskPage {
        samples,
        time_limit_ms: parse_time_limit(&text_of(doc.root_element())),
    }
}

/// Reads `実行時間制限: 2 sec` / `Time Limit: 2000 msec` (old pages put a space before the colon).
fn parse_time_limit(text: &str) -> Option<u64> {
    let start = ["実行時間制限", "Time Limit"]
        .iter()
        .find_map(|p| text.find(p).map(|i| i + p.len()))?;
    let rest = text[start..].trim_start().strip_prefix(':')?.trim_start();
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

    const NEW_TASK: &str = r#"<html><body>
<p>実行時間制限: 2 sec / メモリ制限: 1024 MiB</p>
<span class="lang">
<span class="lang-ja">
<div class="part"><section><h3>入力</h3><pre><var>A</var> <var>B</var></pre></section></div>
<div class="part"><section><h3>入力例 1</h3><pre>20 25
</pre></section></div>
<div class="part"><section><h3>出力例 1</h3><pre>2025
</pre><p>説明</p></section></div>
<div class="part"><section><h3>入力例 2</h3><pre>3 &lt; 4
</pre></section></div>
<div class="part"><section><h3>出力例 2</h3><pre>Yes
</pre></section></div>
</span>
<span class="lang-en">
<div class="part"><section><h3>Sample Input 1</h3><pre>20 25
</pre></section></div>
<div class="part"><section><h3>Sample Output 1</h3><pre>2025
</pre></section></div>
</span>
</span></body></html>"#;

    const OLD_TASK: &str = r#"<html><body>
<p>実行時間制限 : 2 sec / メモリ制限 : 64 MB</p>
<div class="part"><section>
<h3>入力例 1</h3>
<pre class="prettyprint linenums">
15
10
</pre>
</section></div>
<div class="part">
<h3>出力例 1</h3>
<section>
<pre class="prettyprint linenums">
5
</pre>
<ul><li>15-10=5</li></ul>
</section>
</div>
</body></html>"#;

    #[test]
    fn parses_samples_from_bilingual_page_once() {
        let page = parse_task_page(NEW_TASK);
        assert_eq!(
            page.samples,
            vec![
                Sample {
                    input: "20 25\n".into(),
                    output: "2025\n".into()
                },
                Sample {
                    input: "3 < 4\n".into(),
                    output: "Yes\n".into()
                },
            ]
        );
        assert_eq!(page.time_limit_ms, Some(2000));
    }

    #[test]
    fn parses_samples_from_old_page() {
        let page = parse_task_page(OLD_TASK);
        assert_eq!(
            page.samples,
            vec![Sample {
                input: "15\n10\n".into(),
                output: "5\n".into()
            }]
        );
        assert_eq!(page.time_limit_ms, Some(2000));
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
