//! The problem list behind `acrun problems`, from the AtCoder Problems API (kenkoooo.com).
//!
//! The API asks clients not to hit it often, so every response is cached on disk and
//! refreshed at most once a day (unless `--refresh`), requests are at least a second
//! apart, and submissions are fetched incrementally with `from_second`.
//! Problem statements are never downloaded here; `acrun new` / `fetch` get one task at a time.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

pub const API_BASE: &str = "https://kenkoooo.com/atcoder";

/// `$ACRUN_PROBLEMS_API` (for tests), or the real API.
fn api_base() -> String {
    std::env::var("ACRUN_PROBLEMS_API").unwrap_or_else(|_| API_BASE.to_string())
}
/// Cached data younger than this is used without asking the API.
pub const MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);
/// The API asks for at least a second between requests.
const REQUEST_GAP: Duration = Duration::from_millis(1100);
/// The submissions API returns at most this many submissions per request.
const SUBMISSIONS_PAGE: usize = 500;
/// The largest resource (merged-problems.json) is about 5 MB today.
const MAX_RESPONSE_BYTES: u64 = 128 << 20;
/// 2000 pages of 500 is a million submissions, far more than any user has;
/// a server that keeps sending full pages is not believed beyond that.
const MAX_SUBMISSION_PAGES: usize = 2000;

#[derive(Deserialize)]
struct RawProblem {
    id: String,
    contest_id: String,
    problem_index: String,
    name: String,
}

#[derive(Deserialize)]
struct RawContest {
    id: String,
    start_epoch_second: i64,
}

/// One row of `contest-problem.json`: a problem can appear in several contests
/// (AtCoder Daily Training reuses old problems, ABC and ARC used to share some).
#[derive(Deserialize)]
struct RawPair {
    contest_id: String,
    problem_id: String,
    problem_index: String,
}

#[derive(Deserialize)]
struct RawModel {
    difficulty: Option<f64>,
    #[serde(default)]
    is_experimental: bool,
}

/// The fields of a submission that acrun keeps in its cache.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Submission {
    pub id: u64,
    pub epoch_second: i64,
    pub problem_id: String,
    pub result: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// At least one AC.
    Ac,
    /// Submitted, never AC.
    Tried,
    /// No submission (or no user given).
    #[serde(rename = "none")]
    Untried,
}

impl Status {
    pub fn mark(self) -> &'static str {
        match self {
            Status::Ac => "✓",
            Status::Tried => "✗",
            Status::Untried => "·",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum ContestType {
    Abc,
    Arc,
    Agc,
    Other,
}

impl ContestType {
    pub fn of(contest: &str) -> Self {
        let numbered = |prefix: &str| {
            contest
                .strip_prefix(prefix)
                .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
        };
        if numbered("abc") {
            ContestType::Abc
        } else if numbered("arc") {
            ContestType::Arc
        } else if numbered("agc") {
            ContestType::Agc
        } else {
            ContestType::Other
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ContestType::Abc => "ABC",
            ContestType::Arc => "ARC",
            ContestType::Agc => "AGC",
            ContestType::Other => "Others",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Problem {
    pub id: String,
    pub contest: String,
    pub index: String,
    pub title: String,
    /// Clipped like AtCoder Problems shows it (never below 0).
    pub difficulty: Option<i32>,
    #[serde(skip)]
    pub experimental: bool,
    /// Start of the contest (Unix seconds).
    #[serde(skip)]
    pub start: i64,
    pub date: String,
    pub status: Status,
    pub url: String,
}

/// AtCoder Problems maps low difficulties into (0, 400) so they stay positive.
pub fn clip_difficulty(raw: f64) -> i32 {
    if raw >= 400.0 {
        raw.round() as i32
    } else {
        (400.0 / ((400.0 - raw) / 400.0).exp()).round() as i32
    }
}

/// The color bands of AtCoder Problems.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffColor {
    Gray,
    Brown,
    Green,
    Cyan,
    Blue,
    Yellow,
    Orange,
    Red,
}

impl DiffColor {
    pub const ALL: [DiffColor; 8] = [
        DiffColor::Gray,
        DiffColor::Brown,
        DiffColor::Green,
        DiffColor::Cyan,
        DiffColor::Blue,
        DiffColor::Yellow,
        DiffColor::Orange,
        DiffColor::Red,
    ];

    pub fn of(difficulty: i32) -> Self {
        let band = (difficulty.max(0) / 400).min(7) as usize;
        Self::ALL[band]
    }

    pub fn name(self) -> &'static str {
        match self {
            DiffColor::Gray => "gray",
            DiffColor::Brown => "brown",
            DiffColor::Green => "green",
            DiffColor::Cyan => "cyan",
            DiffColor::Blue => "blue",
            DiffColor::Yellow => "yellow",
            DiffColor::Orange => "orange",
            DiffColor::Red => "red",
        }
    }

    /// The difficulties in this band, as an inclusive range.
    pub fn range(self) -> DiffRange {
        let band = Self::ALL.iter().position(|c| *c == self).unwrap_or(0) as i32;
        DiffRange {
            min: (band > 0).then_some(band * 400),
            max: (band < 7).then_some(band * 400 + 399),
        }
    }

    /// Colors of AtCoder Problems, a little lighter where the originals are too dark on a
    /// black terminal.
    pub fn rgb(self) -> (u8, u8, u8) {
        match self {
            DiffColor::Gray => (0x9a, 0x9a, 0x9a),
            DiffColor::Brown => (0xb0, 0x6a, 0x2c),
            DiffColor::Green => (0x2e, 0xa0, 0x43),
            DiffColor::Cyan => (0x00, 0xc0, 0xc0),
            DiffColor::Blue => (0x4d, 0x7c, 0xff),
            DiffColor::Yellow => (0xc0, 0xc0, 0x00),
            DiffColor::Orange => (0xff, 0x80, 0x00),
            DiffColor::Red => (0xff, 0x33, 0x33),
        }
    }
}

/// An inclusive difficulty range, e.g. `800-1200`, `2000-` or `-399`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DiffRange {
    pub min: Option<i32>,
    pub max: Option<i32>,
}

impl DiffRange {
    pub fn parse(text: &str) -> Result<Self, String> {
        let number = |s: &str| -> Result<Option<i32>, String> {
            let s = s.trim();
            if s.is_empty() {
                return Ok(None);
            }
            s.parse()
                .map(Some)
                .map_err(|_| format!("`{s}` is not a number"))
        };
        let range = match text.split_once('-') {
            Some((min, max)) => DiffRange {
                min: number(min)?,
                max: number(max)?,
            },
            None => {
                let value = number(text)?;
                DiffRange {
                    min: value,
                    max: value,
                }
            }
        };
        if let (Some(min), Some(max)) = (range.min, range.max)
            && min > max
        {
            return Err(format!("{min} is larger than {max}"));
        }
        Ok(range)
    }

    pub fn is_any(&self) -> bool {
        self.min.is_none() && self.max.is_none()
    }

    /// Problems without a difficulty only match the unrestricted range.
    pub fn contains(&self, difficulty: Option<i32>) -> bool {
        if self.is_any() {
            return true;
        }
        let Some(d) = difficulty else { return false };
        self.min.is_none_or(|min| d >= min) && self.max.is_none_or(|max| d <= max)
    }

    pub fn label(&self) -> String {
        if let Some(color) = DiffColor::ALL.iter().find(|c| c.range() == *self) {
            return color.name().to_string();
        }
        match (self.min, self.max) {
            (None, None) => "any".into(),
            (Some(min), None) => format!("{min}-"),
            (None, Some(max)) => format!("-{max}"),
            (Some(min), Some(max)) => format!("{min}-{max}"),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Filter {
    /// Words that must all appear in the id or the title (case-insensitive); a single
    /// letter must be the problem index.
    pub query: String,
    pub kind: Option<ContestType>,
    pub diff: DiffRange,
    pub unsolved: bool,
    /// Also list problems with Korean titles (contests by Korean universities hosted on
    /// AtCoder, whose statements are in Korean). Hidden by default.
    pub korean: bool,
}

/// True if the text contains Hangul syllables or jamo.
pub fn has_hangul(text: &str) -> bool {
    text.chars()
        .any(|c| matches!(c, '\u{AC00}'..='\u{D7AF}' | '\u{1100}'..='\u{11FF}' | '\u{3130}'..='\u{318F}'))
}

impl Filter {
    pub fn matches(&self, p: &Problem) -> bool {
        if self.kind.is_some_and(|k| ContestType::of(&p.contest) != k) {
            return false;
        }
        if !self.korean && has_hangul(&p.title) {
            return false;
        }
        if self.unsolved && p.status == Status::Ac {
            return false;
        }
        if !self.diff.contains(p.difficulty) {
            return false;
        }
        if self.query.trim().is_empty() {
            return true;
        }
        let id = p.id.to_lowercase();
        let title = p.title.to_lowercase();
        let index = p.index.to_lowercase();
        let short = format!("{}{index}", p.contest.to_lowercase());
        self.query.to_lowercase().split_whitespace().all(|word| {
            // A single ASCII letter is a problem index (`abc300 c`), not part of a word.
            // `h` also finds the `Ex` problem whose id ends in `_h` (abc233_h).
            // Other single characters (a kanji such as `木`) are searched in the title.
            if word.len() == 1 && word.as_bytes()[0].is_ascii_alphabetic() {
                return word == index || id.ends_with(&format!("_{word}"));
            }
            id.contains(word) || short.contains(word) || title.contains(word)
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, clap::ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sort {
    #[default]
    Newest,
    Oldest,
    Easiest,
    Hardest,
}

impl Sort {
    pub fn next(self) -> Self {
        match self {
            Sort::Newest => Sort::Oldest,
            Sort::Oldest => Sort::Easiest,
            Sort::Easiest => Sort::Hardest,
            Sort::Hardest => Sort::Newest,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Sort::Newest => "newest first",
            Sort::Oldest => "oldest first",
            Sort::Easiest => "easiest first",
            Sort::Hardest => "hardest first",
        }
    }
}

/// Indices into `problems` that pass `filter`, in `sort` order.
pub fn select(problems: &[Problem], filter: &Filter, sort: Sort) -> Vec<usize> {
    let mut view: Vec<usize> = (0..problems.len())
        .filter(|&i| filter.matches(&problems[i]))
        .collect();
    let by_date = |a: &Problem, b: &Problem| {
        a.start
            .cmp(&b.start)
            .then_with(|| a.contest.cmp(&b.contest))
    };
    let by_index = |a: &Problem, b: &Problem| {
        (a.index.len(), &a.index)
            .cmp(&(b.index.len(), &b.index))
            .then_with(|| a.id.cmp(&b.id))
    };
    view.sort_by(|&a, &b| {
        let (a, b) = (&problems[a], &problems[b]);
        match sort {
            Sort::Newest => by_date(b, a).then_with(|| by_index(a, b)),
            Sort::Oldest => by_date(a, b).then_with(|| by_index(a, b)),
            Sort::Easiest | Sort::Hardest => {
                let order = match (a.difficulty, b.difficulty) {
                    (Some(x), Some(y)) if sort == Sort::Easiest => x.cmp(&y),
                    (Some(x), Some(y)) => y.cmp(&x),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => std::cmp::Ordering::Equal,
                };
                order
                    .then_with(|| by_date(b, a))
                    .then_with(|| by_index(a, b))
            }
        }
    });
    view
}

/// AC wins over anything else; any other submission counts as tried.
pub fn statuses(submissions: &[Submission]) -> HashMap<&str, Status> {
    let mut map = HashMap::new();
    for s in submissions {
        let status = if s.result == "AC" {
            Status::Ac
        } else {
            Status::Tried
        };
        let entry = map.entry(s.problem_id.as_str()).or_insert(status);
        if status == Status::Ac {
            *entry = Status::Ac;
        }
    }
    map
}

/// Adds newly fetched submissions to the cached ones, without duplicates, oldest first.
pub fn merge_submissions(old: Vec<Submission>, mut new: Vec<Submission>) -> Vec<Submission> {
    // Fresher records first: the stable sort and dedup keep the first copy of an id,
    // so a submission cached while judging (`WJ`) gets its final result.
    new.extend(old);
    new.sort_by_key(|s| (s.epoch_second, s.id));
    new.dedup_by_key(|s| s.id);
    new
}

/// `from_second` for the next request: the newest cached second, so submissions made in
/// that same second are not missed (duplicates are removed by `merge_submissions`).
pub fn next_from_second(submissions: &[Submission]) -> i64 {
    submissions
        .iter()
        .map(|s| s.epoch_second)
        .max()
        .unwrap_or(0)
}

/// Whether data fetched at `fetched` can be used at `now` without asking the API again.
pub fn is_fresh(fetched: Option<SystemTime>, now: SystemTime, refresh: bool) -> bool {
    if refresh {
        return false;
    }
    match fetched {
        Some(t) => now.duration_since(t).is_ok_and(|age| age < MAX_AGE),
        None => false,
    }
}

/// `YYYY-MM-DD` of a Unix time in Japan time, when AtCoder contests are held.
pub fn jst_date(epoch: i64) -> String {
    if epoch <= 0 {
        return "-".into();
    }
    let days = (epoch + 9 * 3600).div_euclid(86_400);
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn task_url(contest: &str, id: &str) -> String {
    format!("{}/contests/{contest}/tasks/{id}", crate::atcoder::BASE_URL)
}

/// The contest a problem comes from: the one its id is named after, otherwise the earliest
/// one it appeared in. `merged-problems.json` often names a later contest that reused it.
fn home_contest<'a>(
    problem_id: &str,
    pairs: &[&'a RawPair],
    starts: &HashMap<&str, i64>,
) -> Option<&'a RawPair> {
    let id = problem_id.to_lowercase();
    let start = |p: &RawPair| {
        let s = starts.get(p.contest_id.as_str()).copied().unwrap_or(0);
        // Unknown or undated contests (start 0) only win when nothing else is left.
        (s <= 0, s, p.contest_id.clone())
    };
    let named = pairs
        .iter()
        .copied()
        .filter(|p| {
            id.starts_with(&format!(
                "{}_",
                p.contest_id.to_lowercase().replace('-', "_")
            ))
        })
        .min_by_key(|p| start(p));
    named.or_else(|| pairs.iter().copied().min_by_key(|p| start(p)))
}

/// Joins the API resources and the user's submissions into one list.
pub fn build(
    problems_json: &str,
    contests_json: &str,
    models_json: &str,
    pairs_json: &str,
    submissions: &[Submission],
) -> Result<Vec<Problem>> {
    let raw: Vec<RawProblem> =
        serde_json::from_str(problems_json).context("could not read the problem list")?;
    let contests: Vec<RawContest> =
        serde_json::from_str(contests_json).context("could not read the contest list")?;
    let models: HashMap<String, RawModel> =
        serde_json::from_str(models_json).context("could not read the difficulties")?;
    let starts: HashMap<&str, i64> = contests
        .iter()
        .map(|c| (c.id.as_str(), c.start_epoch_second))
        .collect();
    let pairs: Vec<RawPair> =
        serde_json::from_str(pairs_json).context("could not read the contest problems")?;
    let mut by_problem: HashMap<&str, Vec<&RawPair>> = HashMap::new();
    for pair in &pairs {
        by_problem
            .entry(pair.problem_id.as_str())
            .or_default()
            .push(pair);
    }
    let status = statuses(submissions);
    Ok(raw
        .into_iter()
        .map(|mut p| {
            if let Some(home) = by_problem
                .get(p.id.as_str())
                .and_then(|pairs| home_contest(&p.id, pairs, &starts))
            {
                p.contest_id = home.contest_id.clone();
                p.problem_index = home.problem_index.clone();
            }
            let model = models.get(&p.id);
            let start = starts.get(p.contest_id.as_str()).copied().unwrap_or(0);
            Problem {
                url: task_url(&p.contest_id, &p.id),
                status: status
                    .get(p.id.as_str())
                    .copied()
                    .unwrap_or(Status::Untried),
                difficulty: model.and_then(|m| m.difficulty).map(clip_difficulty),
                experimental: model.is_some_and(|m| m.is_experimental),
                date: jst_date(start),
                start,
                id: p.id,
                contest: p.contest_id,
                index: p.problem_index,
                title: p.name.trim().to_string(),
            }
        })
        // Ids become directories, URLs and commands; drop anything that is not a plain id.
        .filter(|p| {
            [&p.id, &p.contest, &p.index]
                .iter()
                .all(|s| crate::atcoder::is_safe_id(s))
        })
        .collect())
}

/// A small xorshift generator; good enough to pick a problem.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.max(1))
    }

    pub fn from_time() -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1);
        Rng::new(nanos ^ (u64::from(std::process::id()) << 32))
    }

    pub fn below(&mut self, n: usize) -> usize {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        (x % n.max(1) as u64) as usize
    }
}

/// Choices remembered between runs of `acrun problems` (`<config dir>/state.toml`).
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
struct State {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sort: Option<Sort>,
}

fn state_file() -> PathBuf {
    crate::config::config_dir().join("state.toml")
}

/// The order picked the last time the problem picker was closed.
pub fn saved_sort() -> Option<Sort> {
    let text = fs::read_to_string(state_file()).ok()?;
    toml::from_str::<State>(&text).ok()?.sort
}

pub fn save_sort(sort: Sort) -> Result<()> {
    let path = state_file();
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(&path, toml::to_string(&State { sort: Some(sort) })?)?;
    Ok(())
}

pub fn validate_user(user: &str) -> Result<()> {
    if user.is_empty() || !user.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        bail!("`{user}` is not an AtCoder user id");
    }
    Ok(())
}

/// `$ACRUN_CACHE_DIR`, or the platform cache directory (`~/.cache/acrun`,
/// `~/Library/Caches/acrun`, `%LOCALAPPDATA%\acrun`).
pub fn cache_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("ACRUN_CACHE_DIR") {
        return PathBuf::from(dir);
    }
    dirs::cache_dir()
        .unwrap_or_else(|| crate::config::config_dir().join("cache"))
        .join("acrun")
}

#[derive(Serialize, Deserialize)]
struct SubmissionCache {
    /// Unix seconds of the last complete update.
    fetched_at: u64,
    submissions: Vec<Submission>,
}

/// The loaded list, plus what the user should know about where it came from.
pub struct Loaded {
    pub problems: Vec<Problem>,
    pub notes: Vec<String>,
}

struct Api {
    http: reqwest::blocking::Client,
    last: Cell<Option<Instant>>,
    /// Set after the first failed request; later requests are not tried.
    failed: RefCell<Option<String>>,
}

impl Api {
    fn new() -> Result<Self> {
        let http = reqwest::blocking::Client::builder()
            .user_agent(concat!(
                "acrun/",
                env!("CARGO_PKG_VERSION"),
                " (+https://github.com/hina-kura49/acrun)"
            ))
            .gzip(true)
            .timeout(Duration::from_secs(60))
            .build()?;
        Ok(Api {
            http,
            last: Cell::new(None),
            failed: RefCell::new(None),
        })
    }

    fn failure(&self) -> Option<String> {
        self.failed.borrow().clone()
    }

    fn get(&self, url: &str) -> Result<String> {
        if let Some(reason) = self.failure() {
            bail!("{reason}");
        }
        let result = self.request(url);
        if let Err(err) = &result {
            *self.failed.borrow_mut() = Some(root_cause(err));
        }
        result
    }

    fn request(&self, url: &str) -> Result<String> {
        if let Some(last) = self.last.get() {
            let elapsed = last.elapsed();
            if elapsed < REQUEST_GAP {
                thread::sleep(REQUEST_GAP - elapsed);
            }
        }
        self.last.set(Some(Instant::now()));
        let response = self
            .http
            .get(url)
            .send()
            .with_context(|| format!("failed to fetch {url}"))?;
        let status = response.status();
        if !status.is_success() {
            bail!("{url} returned {status}");
        }
        crate::atcoder::read_body(response, MAX_RESPONSE_BYTES)
    }
}

fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Writes through a temporary file so an interrupted download never leaves a broken cache.
fn write_atomic(path: &Path, text: &str) -> Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, text)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Loads the problem list from the cache, refreshing what is older than a day.
pub fn load(user: Option<&str>, refresh: bool) -> Result<Loaded> {
    let dir = cache_dir();
    let api = Api::new()?;
    let mut stale_since: Option<u64> = None;
    let mut resource = |file: &str, what: &str| -> Result<String> {
        let path = dir.join(file);
        if is_fresh(modified(&path), SystemTime::now(), refresh) {
            return fs::read_to_string(&path)
                .with_context(|| format!("failed to read {}", path.display()));
        }
        if api.failure().is_none() {
            eprintln!("downloading {what} from AtCoder Problems...");
        }
        // A maintenance or proxy page answered with 200 must not replace a good cache.
        let downloaded = api
            .get(&format!("{}/resources/{file}", api_base()))
            .and_then(|text| {
                serde_json::from_str::<serde::de::IgnoredAny>(&text)
                    .context("the response was not JSON")?;
                Ok(text)
            });
        match downloaded {
            Ok(text) => {
                write_atomic(&path, &text)?;
                Ok(text)
            }
            Err(_) if path.exists() => {
                let when = modified(&path)
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_secs());
                stale_since = Some(stale_since.map_or(when, |s| s.min(when)));
                Ok(fs::read_to_string(&path)?)
            }
            Err(err) => bail!(
                "could not download {what} from AtCoder Problems ({}) and there is no cached copy yet; check your connection and try again",
                root_cause(&err)
            ),
        }
    };
    let problems = resource("merged-problems.json", "the problem list")?;
    let contests = resource("contests.json", "the contest list")?;
    let models = resource("problem-models.json", "the difficulties")?;
    let pairs = resource("contest-problem.json", "the contest problems")?;
    let submissions = match user {
        Some(user) => load_submissions(&api, &dir, user, refresh)?,
        None => Vec::new(),
    };
    let mut notes = Vec::new();
    if let Some(reason) = api.failure() {
        let since = stale_since
            .map(|s| format!(" from {}", jst_date(s as i64)))
            .unwrap_or_default();
        let marks = if user.is_some() {
            "; AC marks may be out of date"
        } else {
            ""
        };
        notes.push(format!(
            "offline ({reason}): showing the cached list{since}{marks}"
        ));
    }
    Ok(Loaded {
        problems: build(&problems, &contests, &models, &pairs, &submissions).with_context(
            || {
                format!(
                    "the cached data in {} looks broken; try `acrun problems --refresh`",
                    dir.display()
                )
            },
        )?,
        notes,
    })
}

fn root_cause(err: &anyhow::Error) -> String {
    err.root_cause().to_string()
}

fn load_submissions(api: &Api, dir: &Path, user: &str, refresh: bool) -> Result<Vec<Submission>> {
    validate_user(user)?;
    let path = dir.join("submissions").join(format!("{user}.json"));
    let cached: Option<SubmissionCache> = fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok());
    let fetched = cached
        .as_ref()
        .map(|c| UNIX_EPOCH + Duration::from_secs(c.fetched_at));
    let mut submissions = cached.map(|c| c.submissions).unwrap_or_default();
    if is_fresh(fetched, SystemTime::now(), refresh) {
        return Ok(submissions);
    }
    if api.failure().is_none() {
        eprintln!("downloading the submissions of {user}...");
    }
    let mut from = next_from_second(&submissions);
    for _ in 0..MAX_SUBMISSION_PAGES {
        let url = format!(
            "{}/atcoder-api/v3/user/submissions?user={user}&from_second={from}",
            api_base()
        );
        let page: Vec<Submission> = match api
            .get(&url)
            .and_then(|text| serde_json::from_str(&text).context("unexpected response"))
        {
            Ok(page) => page,
            Err(err) => {
                if api.failure().is_none() {
                    *api.failed.borrow_mut() = Some(root_cause(&err));
                }
                // Keep what was fetched so far, but try again next time.
                let cache = SubmissionCache {
                    fetched_at: fetched
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map_or(0, |d| d.as_secs()),
                    submissions,
                };
                if !cache.submissions.is_empty() {
                    write_atomic(&path, &serde_json::to_string(&cache)?)?;
                }
                return Ok(cache.submissions);
            }
        };
        let full = page.len() >= SUBMISSIONS_PAGE;
        submissions = merge_submissions(submissions, page);
        let next = next_from_second(&submissions);
        if !full {
            break;
        }
        // A full page from a single second would repeat forever.
        from = if next > from { next } else { from + 1 };
    }
    let cache = SubmissionCache {
        fetched_at: now_secs(),
        submissions,
    };
    write_atomic(&path, &serde_json::to_string(&cache)?)?;
    Ok(cache.submissions)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> String {
        let path = format!(
            "{}/tests/fixtures/problems/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
    }

    fn submission(id: u64, at: i64, problem: &str, result: &str) -> Submission {
        Submission {
            id,
            epoch_second: at,
            problem_id: problem.into(),
            result: result.into(),
        }
    }

    fn fixture_problems() -> Vec<Problem> {
        let subs: Vec<Submission> = serde_json::from_str(&fixture("submissions.json")).unwrap();
        build(
            &fixture("merged-problems.json"),
            &fixture("contests.json"),
            &fixture("problem-models.json"),
            &fixture("contest-problem.json"),
            &subs,
        )
        .unwrap()
    }

    fn ids(problems: &[Problem], view: &[usize]) -> Vec<String> {
        view.iter().map(|&i| problems[i].id.clone()).collect()
    }

    #[test]
    fn builds_the_list_from_the_api_resources() {
        let problems = fixture_problems();
        let c = problems.iter().find(|p| p.id == "abc300_c").unwrap();
        // merged-problems.json names a later training contest that reused it.
        assert_eq!(c.contest, "abc300");
        assert_eq!(c.index, "C");
        assert_eq!(c.title, "Cross");
        assert_eq!(c.difficulty, Some(812));
        assert_eq!(c.date, "2023-04-29");
        assert_eq!(c.status, Status::Ac);
        assert_eq!(c.url, "https://atcoder.jp/contests/abc300/tasks/abc300_c");
        let d = problems.iter().find(|p| p.id == "abc300_d").unwrap();
        assert_eq!(d.status, Status::Tried);
        // Shared by two contests, named after neither: the earlier dated one wins.
        let shared = problems.iter().find(|p| p.id == "arc150_b").unwrap();
        assert_eq!(
            (shared.contest.as_str(), shared.index.as_str()),
            ("arc150", "B")
        );
        let practice = problems.iter().find(|p| p.id == "practice_1").unwrap();
        assert_eq!(practice.difficulty, None);
        assert_eq!(practice.status, Status::Untried);
    }

    #[test]
    fn clips_low_difficulties_like_atcoder_problems() {
        assert_eq!(clip_difficulty(1234.4), 1234);
        assert_eq!(clip_difficulty(400.0), 400);
        assert_eq!(clip_difficulty(0.0), 147);
        assert_eq!(clip_difficulty(-848.0), 18);
    }

    #[test]
    fn maps_difficulties_to_colors() {
        assert_eq!(DiffColor::of(0), DiffColor::Gray);
        assert_eq!(DiffColor::of(399), DiffColor::Gray);
        assert_eq!(DiffColor::of(400), DiffColor::Brown);
        assert_eq!(DiffColor::of(812), DiffColor::Green);
        assert_eq!(DiffColor::of(1200), DiffColor::Cyan);
        assert_eq!(DiffColor::of(1999), DiffColor::Blue);
        assert_eq!(DiffColor::of(2000), DiffColor::Yellow);
        assert_eq!(DiffColor::of(2799), DiffColor::Orange);
        assert_eq!(DiffColor::of(2800), DiffColor::Red);
        assert_eq!(DiffColor::of(4500), DiffColor::Red);
        assert_eq!(
            DiffColor::Green.range(),
            DiffRange {
                min: Some(800),
                max: Some(1199)
            }
        );
        assert_eq!(DiffColor::Gray.range().min, None);
        assert_eq!(DiffColor::Red.range().max, None);
        for color in DiffColor::ALL {
            assert_eq!(color.range().label(), color.name());
        }
    }

    #[test]
    fn parses_difficulty_ranges() {
        let r = |min, max| DiffRange { min, max };
        assert_eq!(DiffRange::parse("800-1200"), Ok(r(Some(800), Some(1200))));
        assert_eq!(DiffRange::parse("2000-"), Ok(r(Some(2000), None)));
        assert_eq!(DiffRange::parse("-399"), Ok(r(None, Some(399))));
        assert_eq!(DiffRange::parse("1000"), Ok(r(Some(1000), Some(1000))));
        assert!(DiffRange::parse("1200-800").is_err());
        assert!(DiffRange::parse("easy").is_err());
        assert!(r(Some(800), Some(1200)).contains(Some(1200)));
        assert!(!r(Some(800), Some(1200)).contains(Some(1201)));
        assert!(!r(Some(800), None).contains(None));
        assert!(DiffRange::default().contains(None));
        assert_eq!(r(Some(800), Some(1200)).label(), "800-1200");
    }

    #[test]
    fn tells_contest_types_apart() {
        assert_eq!(ContestType::of("abc300"), ContestType::Abc);
        assert_eq!(ContestType::of("arc150"), ContestType::Arc);
        assert_eq!(ContestType::of("agc064"), ContestType::Agc);
        assert_eq!(ContestType::of("abc"), ContestType::Other);
        assert_eq!(ContestType::of("abcxyz"), ContestType::Other);
        assert_eq!(ContestType::of("practice"), ContestType::Other);
    }

    #[test]
    fn drops_problems_with_unsafe_ids() {
        let problems = r#"[
            {"id": "abc1_a", "contest_id": "abc1", "problem_index": "A", "name": "ok"},
            {"id": "x_a", "contest_id": "../../etc", "problem_index": "A", "name": "up"},
            {"id": "y_a", "contest_id": "y", "problem_index": "/tmp/x", "name": "abs"},
            {"id": "z&calc", "contest_id": "z", "problem_index": "A", "name": "amp"}
        ]"#;
        let built = build(problems, "[]", "{}", "[]", &[]).unwrap();
        let ids: Vec<_> = built.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["abc1_a"]);
    }

    #[test]
    fn hides_korean_titles_unless_asked() {
        let mut problems = fixture_problems();
        problems[0].title = "마지막 치팅".into();
        let korean_id = problems[0].id.clone();
        let shown = |korean: bool| {
            let filter = Filter {
                korean,
                ..Filter::default()
            };
            ids(&problems, &select(&problems, &filter, Sort::Oldest))
        };
        assert!(!shown(false).contains(&korean_id));
        assert!(shown(true).contains(&korean_id));
        assert!(has_hangul("오fill"));
        assert!(!has_hangul("木の高さ"));
    }

    #[test]
    fn searches_a_single_kanji_in_titles() {
        let mut problems = fixture_problems();
        problems[0].title = "木の高さ".into();
        let id = problems[0].id.clone();
        let filter = Filter {
            query: "木".into(),
            ..Filter::default()
        };
        assert_eq!(
            ids(&problems, &select(&problems, &filter, Sort::Oldest)),
            [id]
        );
    }

    #[test]
    fn remembered_sort_round_trips() {
        let state = State {
            sort: Some(Sort::Easiest),
        };
        let text = toml::to_string(&state).unwrap();
        assert_eq!(text.trim(), "sort = \"easiest\"");
        assert_eq!(toml::from_str::<State>(&text).unwrap(), state);
        assert_eq!(toml::from_str::<State>("").unwrap(), State::default());
    }

    #[test]
    fn filters_by_type_difficulty_status_and_words() {
        let problems = fixture_problems();
        let pick = |filter: Filter| ids(&problems, &select(&problems, &filter, Sort::Oldest));
        assert_eq!(
            pick(Filter {
                kind: Some(ContestType::Arc),
                ..Filter::default()
            }),
            ["arc150_a", "arc150_b"]
        );
        assert_eq!(
            pick(Filter {
                kind: Some(ContestType::Abc),
                diff: DiffRange::parse("800-1600").unwrap(),
                ..Filter::default()
            }),
            ["abc300_c", "abc300_d"]
        );
        assert_eq!(
            pick(Filter {
                kind: Some(ContestType::Abc),
                unsolved: true,
                ..Filter::default()
            }),
            ["abc300_b", "abc300_d"]
        );
        assert_eq!(
            pick(Filter {
                query: "ABC300 cro".into(),
                ..Filter::default()
            }),
            ["abc300_c"]
        );
        assert_eq!(
            pick(Filter {
                query: "abc300 b".into(),
                ..Filter::default()
            }),
            ["abc300_b"]
        );
        assert_eq!(
            pick(Filter {
                query: "abc300d".into(),
                ..Filter::default()
            }),
            ["abc300_d"]
        );
        assert_eq!(
            pick(Filter {
                query: "welcome".into(),
                ..Filter::default()
            }),
            ["practice_1"]
        );
    }

    #[test]
    fn sorts_by_date_and_difficulty() {
        let problems = fixture_problems();
        let all = Filter::default();
        assert_eq!(
            ids(&problems, &select(&problems, &all, Sort::Newest)),
            [
                "abc300_a",
                "abc300_b",
                "abc300_c",
                "abc300_d",
                "arc150_a",
                "arc150_b",
                "practice_1"
            ]
        );
        assert_eq!(
            ids(&problems, &select(&problems, &all, Sort::Oldest))[..3],
            ["practice_1", "arc150_a", "arc150_b"]
        );
        assert_eq!(
            ids(&problems, &select(&problems, &all, Sort::Easiest)),
            [
                "abc300_a",
                "abc300_b",
                "abc300_c",
                "arc150_a",
                "abc300_d",
                "arc150_b",
                "practice_1"
            ]
        );
        let hardest = ids(&problems, &select(&problems, &all, Sort::Hardest));
        assert_eq!(hardest.first().unwrap(), "arc150_b");
        assert_eq!(hardest.last().unwrap(), "practice_1");
    }

    #[test]
    fn orders_long_indices_after_short_ones() {
        let mut problems = fixture_problems();
        for (id, index) in [("abc300_ex", "Ex"), ("abc300_h", "H")] {
            let mut p = problems[0].clone();
            p.id = id.into();
            p.index = index.into();
            problems.push(p);
        }
        let filter = Filter {
            query: "abc300".into(),
            ..Filter::default()
        };
        let view = ids(&problems, &select(&problems, &filter, Sort::Newest));
        assert_eq!(view[view.len() - 2..], ["abc300_h", "abc300_ex"]);
    }

    #[test]
    fn ac_wins_over_other_results() {
        let subs = [
            submission(1, 10, "x", "WA"),
            submission(2, 11, "x", "AC"),
            submission(3, 12, "x", "TLE"),
            submission(4, 13, "y", "CE"),
        ];
        let map = statuses(&subs);
        assert_eq!(map["x"], Status::Ac);
        assert_eq!(map["y"], Status::Tried);
        assert!(!map.contains_key("z"));
    }

    #[test]
    fn merges_incremental_submissions_without_duplicates() {
        let old = vec![submission(1, 100, "a", "WA"), submission(2, 200, "a", "AC")];
        assert_eq!(next_from_second(&old), 200);
        // The next request starts at second 200 and returns submission 2 again.
        let new = vec![submission(2, 200, "a", "AC"), submission(3, 200, "b", "WA")];
        let merged = merge_submissions(old, new);
        assert_eq!(merged.iter().map(|s| s.id).collect::<Vec<_>>(), [1, 2, 3]);
        assert_eq!(next_from_second(&[]), 0);
    }

    #[test]
    fn a_fresher_result_replaces_a_cached_one() {
        let old = vec![submission(1, 100, "a", "WJ")];
        let new = vec![submission(1, 100, "a", "AC")];
        let merged = merge_submissions(old, new);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].result, "AC");
    }

    #[test]
    fn a_single_letter_finds_ex_problems_by_their_id() {
        let mut problems = fixture_problems();
        problems[0].id = "abc233_h".into();
        problems[0].contest = "abc233".into();
        problems[0].index = "Ex".into();
        let filter = Filter {
            query: "abc233 h".into(),
            ..Filter::default()
        };
        assert_eq!(
            ids(&problems, &select(&problems, &filter, Sort::Oldest)),
            ["abc233_h"]
        );
    }

    #[test]
    fn cache_is_fresh_for_a_day() {
        let now = UNIX_EPOCH + Duration::from_secs(1_000_000);
        let hours = |h: u64| Some(now - Duration::from_secs(h * 3600));
        assert!(is_fresh(hours(1), now, false));
        assert!(is_fresh(hours(23), now, false));
        assert!(!is_fresh(hours(24), now, false));
        assert!(!is_fresh(hours(1), now, true));
        assert!(!is_fresh(None, now, false));
    }

    #[test]
    fn formats_dates_in_japan_time() {
        // 2023-04-29 21:00 JST
        assert_eq!(jst_date(1_682_769_600), "2023-04-29");
        // 2024-12-31 23:30 JST is still the 31st
        assert_eq!(jst_date(1_735_655_400), "2024-12-31");
        assert_eq!(jst_date(0), "-");
    }

    #[test]
    fn random_picks_stay_in_range() {
        let mut rng = Rng::new(42);
        for _ in 0..1000 {
            assert!(rng.below(7) < 7);
        }
        assert_eq!(rng.below(0), 0);
    }

    #[test]
    fn checks_user_ids() {
        assert!(validate_user("kura_49").is_ok());
        assert!(validate_user("").is_err());
        assert!(validate_user("a&b=c").is_err());
    }
}
