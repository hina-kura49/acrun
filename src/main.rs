mod atcoder;
mod config;
mod judge;
mod platform;
mod problems;
mod statement;
mod tui;

use std::fs;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};

use crate::config::{Config, Language, TaskMeta};
use crate::judge::Verdict;
use crate::problems::{ContestType, DiffColor, DiffRange, Filter, Problem, Sort};

/// Fetch AtCoder samples, test your solution locally, and get ready to submit.
#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Create a directory per task with a solution file and the samples
    New {
        /// Contest id (e.g. abc387) or any URL of the contest
        contest: String,
        /// Language from the config (default: `default_language`)
        #[arg(short, long)]
        lang: Option<String>,
        /// Only these tasks, by label (e.g. `-o a,b`)
        #[arg(short, long, value_delimiter = ',')]
        only: Vec<String>,
    },
    /// Fetch the samples of one task into a directory
    Fetch {
        /// Task URL (https://atcoder.jp/contests/<contest>/tasks/<task>)
        url: String,
        /// Directory to write into (default: current directory)
        #[arg(short, long)]
        dir: Option<PathBuf>,
        #[arg(short, long)]
        lang: Option<String>,
    },
    /// Run the solution against the samples
    #[command(alias = "t")]
    Test {
        /// Solution file (default: the language's file in the current directory)
        file: Option<PathBuf>,
        /// Accept numeric answers within this absolute or relative error (e.g. 1e-6)
        #[arg(short, long)]
        error: Option<f64>,
        /// Time limit per sample in milliseconds (default: the task's limit)
        #[arg(short, long)]
        timeout: Option<u64>,
        /// Samples run at the same time (default: the number of CPUs; 1 for exact timings)
        #[arg(short, long)]
        jobs: Option<usize>,
    },
    /// Copy the solution to the clipboard and open the submit page
    #[command(alias = "s")]
    Submit {
        file: Option<PathBuf>,
        /// Only open the page, do not copy
        #[arg(long)]
        no_copy: bool,
    },
    /// Save the REVEL_SESSION cookie from your browser (needed for running contests)
    Login,
    /// Remove the saved cookie
    Logout,
    /// Write the default config file and a templates directory
    Init,
    /// Print a shell function that moves you into the task directory after `acrun problems`
    ///
    /// Add `eval "$(acrun shell-init zsh)"` to ~/.zshrc (bash: ~/.bashrc;
    /// fish: `acrun shell-init fish | source` in config.fish).
    ShellInit {
        #[arg(value_enum)]
        shell: Shell,
    },
    /// Browse AtCoder problems by difficulty and pick the next one to solve
    #[command(alias = "p")]
    Problems(ProblemsArgs),
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum Shell {
    Zsh,
    Bash,
    Fish,
}

/// Set by the `shell-init` function: where to write the directory to move into.
const CD_FILE_ENV: &str = "ACRUN_CD_FILE";

const POSIX_INIT: &str = r#"# acrun: move into the task directory picked in `acrun problems`.
acrun() {
  local acrun_cd_file acrun_ret acrun_dir
  acrun_cd_file="$(mktemp "${TMPDIR:-/tmp}/acrun-cd.XXXXXX")" || return
  ACRUN_CD_FILE="$acrun_cd_file" command acrun "$@"
  acrun_ret=$?
  acrun_dir="$(cat -- "$acrun_cd_file" 2>/dev/null)"
  rm -f -- "$acrun_cd_file"
  if [ -n "$acrun_dir" ] && [ -d "$acrun_dir" ]; then
    cd -- "$acrun_dir" || return
  fi
  return $acrun_ret
}
"#;

const FISH_INIT: &str = r#"# acrun: move into the task directory picked in `acrun problems`.
function acrun
    set -l tmp /tmp
    set -q TMPDIR; and set tmp $TMPDIR
    set -l cd_file (mktemp "$tmp/acrun-cd.XXXXXX"); or return
    ACRUN_CD_FILE=$cd_file command acrun $argv
    set -l ret $status
    set -l dir (cat -- $cd_file 2>/dev/null)
    rm -f -- $cd_file
    if test -n "$dir"; and test -d "$dir"
        cd -- $dir
    end
    return $ret
end
"#;

#[derive(clap::Args)]
struct ProblemsArgs {
    /// Your AtCoder user id, to mark solved problems (default: `atcoder_user` in the config)
    #[arg(long)]
    user: Option<String>,
    /// Print the matching problems instead of opening the picker
    #[arg(long, conflicts_with = "random")]
    list: bool,
    /// Print one random problem from the matching ones
    #[arg(long)]
    random: bool,
    /// Print JSON (with --list or --random)
    #[arg(long)]
    json: bool,
    /// Difficulty range, e.g. 800-1200, 2000- or -399
    #[arg(long, value_name = "MIN-MAX", value_parser = DiffRange::parse, allow_hyphen_values = true)]
    diff: Option<DiffRange>,
    /// Only one kind of contest
    #[arg(long = "type", value_enum, value_name = "TYPE")]
    kind: Option<ContestType>,
    /// Hide problems you already solved (needs a user id)
    #[arg(long)]
    unsolved: bool,
    /// Only problems whose id or title contains these words
    #[arg(long, short = 's')]
    search: Option<String>,
    /// Order of the list (default: the order you used last time in the picker, else newest)
    #[arg(long, value_enum)]
    sort: Option<Sort>,
    /// Also list problems with Korean titles (contests by Korean universities on AtCoder)
    #[arg(long)]
    korean: bool,
    /// Print at most this many problems (with --list)
    #[arg(long, short = 'n')]
    limit: Option<usize>,
    /// Download the problem list and your submissions again, even if the cache is recent
    #[arg(long)]
    refresh: bool,
    /// Language for the problem you pick (default: `default_language`)
    #[arg(short, long)]
    lang: Option<String>,
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(err) => {
            eprintln!("{} {err:#}", paint("error:", "31"));
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<ExitCode> {
    match cli.command {
        Cmd::New {
            contest,
            lang,
            only,
        } => new(&contest, lang.as_deref(), &only)?,
        Cmd::Fetch { url, dir, lang } => fetch(&url, dir, lang.as_deref())?,
        Cmd::Test {
            file,
            error,
            timeout,
            jobs,
        } => return test(file, error, timeout, jobs),
        Cmd::Submit { file, no_copy } => submit(file, no_copy)?,
        Cmd::Login => login()?,
        Cmd::Logout => logout()?,
        Cmd::Init => init()?,
        Cmd::ShellInit { shell } => print!(
            "{}",
            match shell {
                Shell::Zsh | Shell::Bash => POSIX_INIT,
                Shell::Fish => FISH_INIT,
            }
        ),
        Cmd::Problems(args) => problems(args)?,
    }
    Ok(ExitCode::SUCCESS)
}

fn paint(text: &str, color: &str) -> String {
    if std::io::stderr().is_terminal() && std::env::var_os("NO_COLOR").is_none() {
        format!("\x1b[{color}m{text}\x1b[0m")
    } else {
        text.to_string()
    }
}

/// The language to use and its key in the config.
fn pick_language<'a>(config: &'a Config, name: Option<&str>) -> Result<(String, &'a Language)> {
    let name = name.unwrap_or(&config.default_language);
    Ok((name.to_string(), config.language(name)?))
}

/// The task statement in Markdown, next to the solution file.
const PROBLEM_FILE: &str = "problem.md";

/// Writes the samples, the statement, the metadata and (if missing) the solution file into `dir`.
fn prepare_task(
    client: &atcoder::Client,
    dir: &Path,
    meta: TaskMeta,
    lang: &Language,
) -> Result<usize> {
    let page = client.task_page(&meta.url)?;
    warn_about_layout(&page, &meta.url);
    let tests = dir.join("tests");
    platform::refuse_symlink(dir)?;
    platform::refuse_symlink(&tests)?;
    fs::create_dir_all(&tests)?;
    // Samples of another task fetched into the same directory must not be judged.
    // Your own cases (`my-1.in`, ...) are kept.
    for entry in fs::read_dir(&tests)? {
        let path = entry?.path();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        if name.starts_with("sample-") && (name.ends_with(".in") || name.ends_with(".out")) {
            fs::remove_file(&path)?;
        }
    }
    for (i, sample) in page.samples.iter().enumerate() {
        platform::write_file(&tests.join(format!("sample-{}.in", i + 1)), &sample.input)?;
        platform::write_file(&tests.join(format!("sample-{}.out", i + 1)), &sample.output)?;
    }
    TaskMeta {
        time_limit_ms: page.time_limit_ms,
        ..meta
    }
    .write(dir)?;
    if let Some(statement) = &page.statement {
        platform::write_file(&dir.join(PROBLEM_FILE), statement)?;
    }
    let solution = dir.join(&lang.file);
    if !solution.exists() {
        platform::write_file(&solution, config::template_for(lang).unwrap_or_default())?;
    }
    Ok(page.samples.len())
}

/// Tells the user when the page did not look the way acrun expects.
fn warn_about_layout(page: &atcoder::TaskPage, url: &str) {
    let report = || {
        eprintln!(
            "  If AtCoder's page layout changed, please report it: {}",
            atcoder::layout_change_issue_url(url)
        );
    };
    match page.found_by {
        Some(atcoder::Strategy::Headings) => {}
        Some(_) => {
            eprintln!(
                "{} the sample headings of {url} were not recognized, so the samples were read with a fallback; check them against the page.",
                paint("warning:", "33")
            );
            report();
        }
        None if page.looks_like_task => {
            eprintln!(
                "{} no samples found on {url}. AtCoder's page layout may have changed (or this task has no samples, e.g. an interactive task).",
                paint("warning:", "33")
            );
            report();
        }
        None => eprintln!(
            "{} {url} does not look like a task page (you may need `acrun login`)",
            paint("warning:", "33")
        ),
    }
}

fn new(contest: &str, lang: Option<&str>, only: &[String]) -> Result<()> {
    let config = Config::load()?;
    let (lang_name, lang) = pick_language(&config, lang)?;
    let contest = atcoder::parse_contest_id(contest)?;
    let client = atcoder::Client::new()?;
    let tasks: Vec<_> = client
        .tasks(&contest)?
        .into_iter()
        .filter(|t| only.is_empty() || only.iter().any(|o| o.eq_ignore_ascii_case(&t.label)))
        .collect();
    if tasks.is_empty() {
        bail!("no tasks matched {only:?}");
    }
    for label in only {
        if !tasks.iter().any(|t| t.label.eq_ignore_ascii_case(label)) {
            eprintln!("{} no task `{label}` in {contest}", paint("warning:", "33"));
        }
    }
    for (i, task) in tasks.iter().enumerate() {
        if i > 0 {
            // Be gentle with AtCoder.
            thread::sleep(Duration::from_millis(500));
        }
        let dir = Path::new(&contest).join(task.label.to_lowercase());
        let meta = TaskMeta {
            contest: contest.clone(),
            task: task.id.clone(),
            url: task.url.clone(),
            time_limit_ms: None,
            language: Some(lang_name.clone()),
        };
        let count = prepare_task(&client, &dir, meta, lang)?;
        eprintln!(
            "{} {} ({count} samples)",
            paint("created", "32"),
            dir.join(&lang.file).display()
        );
    }
    Ok(())
}

fn fetch(url: &str, dir: Option<PathBuf>, lang: Option<&str>) -> Result<()> {
    let config = Config::load()?;
    let (lang_name, lang) = pick_language(&config, lang)?;
    let (contest, task) = atcoder::parse_task_url(url)?;
    let dir = dir.unwrap_or_else(|| PathBuf::from("."));
    let url = format!("{}/contests/{contest}/tasks/{task}", atcoder::BASE_URL);
    let client = atcoder::Client::new()?;
    let count = prepare_task(
        &client,
        &dir,
        TaskMeta {
            contest,
            task,
            url,
            time_limit_ms: None,
            language: Some(lang_name),
        },
        lang,
    )?;
    eprintln!(
        "{} {count} samples into {}",
        paint("fetched", "32"),
        dir.join("tests").display()
    );
    Ok(())
}

/// Resolves the solution file and its task directory. Without a file, the file of the
/// language recorded in `.acrun.toml` is tried first, then the default language's.
fn locate(config: &Config, file: Option<PathBuf>) -> Result<(PathBuf, PathBuf)> {
    if let Some(file) = file {
        let file =
            fs::canonicalize(&file).with_context(|| format!("{} not found", file.display()))?;
        let dir = file
            .parent()
            .context("file has no parent directory")?
            .to_path_buf();
        return Ok((file, dir));
    }
    let dir = std::env::current_dir()?;
    let recorded = TaskMeta::read(&dir)
        .ok()
        .and_then(|m| m.language)
        .and_then(|k| config.languages.get(&k));
    let default = config.languages.get(&config.default_language);
    let found = recorded
        .into_iter()
        .chain(default)
        .chain(config.languages.values())
        .map(|l| dir.join(&l.file))
        .find(|p| p.exists())
        .context("no solution file found in the current directory; pass it as an argument")?;
    Ok((found, dir))
}

fn test(
    file: Option<PathBuf>,
    error: Option<f64>,
    timeout: Option<u64>,
    jobs: Option<usize>,
) -> Result<ExitCode> {
    let config = Config::load()?;
    let (file, dir) = locate(&config, file)?;
    let meta = TaskMeta::read(&dir).ok();
    let recorded = meta.as_ref().and_then(|m| m.language.as_deref());
    let (_, lang) = config
        .language_for_file(&file, recorded)
        .with_context(|| format!("no language in the config matches {}", file.display()))?;
    let limit = timeout
        .or(meta.as_ref().and_then(|m| m.time_limit_ms))
        .unwrap_or(config.timeout_ms);
    // Interpreters need some slack locally; report TLE only well above the limit.
    let timeout = Duration::from_millis(limit * 2);

    if let Some(build) = &lang.build {
        judge::build(&judge::expand(build, &file, &dir), &dir)?;
    }
    let command = judge::expand(&lang.run, &file, &dir);
    let cases = judge::collect_cases(&dir)?;
    if cases.is_empty() {
        bail!("no samples in {}", dir.join("tests").display());
    }

    let jobs = jobs.unwrap_or_else(|| thread::available_parallelism().map_or(1, |n| n.get()));
    let results = judge::run_cases(&command, &dir, &cases, timeout, error, jobs);
    let mut passed = 0;
    for (case, result) in cases.iter().zip(results) {
        let result = result?;
        let color = if result.verdict == Verdict::Ac {
            "32"
        } else {
            "31"
        };
        let slow = if result.verdict == Verdict::Ac && result.elapsed.as_millis() as u64 > limit {
            "  (slower than the limit)"
        } else {
            ""
        };
        eprintln!(
            "{:<12} {}  {} ms{slow}",
            case.name,
            paint(result.verdict.label(), color),
            result.elapsed.as_millis()
        );
        if result.verdict == Verdict::Ac {
            passed += 1;
            continue;
        }
        show("input", &read_lossy(&case.input)?);
        if result.verdict == Verdict::Wa {
            show("expected", &read_lossy(&case.output)?);
            show("actual", &result.stdout);
        }
        if let Some(code) = result.exit_code.filter(|_| result.verdict == Verdict::Re) {
            eprintln!("  exit code: {code}");
        }
        if !result.stderr.trim().is_empty() {
            show("stderr", &result.stderr);
        }
    }
    let summary = format!("{passed}/{} passed", cases.len());
    if passed == cases.len() {
        eprintln!("{}", paint(&summary, "32"));
        Ok(ExitCode::SUCCESS)
    } else {
        eprintln!("{}", paint(&summary, "31"));
        Ok(ExitCode::FAILURE)
    }
}

/// Reads a sample file for display; bytes that are not UTF-8 are replaced.
fn read_lossy(path: &Path) -> Result<String> {
    Ok(String::from_utf8_lossy(&fs::read(path)?).into_owned())
}

fn show(title: &str, text: &str) {
    const MAX_LINES: usize = 30;
    eprintln!("  {}", paint(&format!("{title}:"), "33"));
    let text = platform::printable(text);
    let lines: Vec<_> = text.lines().collect();
    for line in lines.iter().take(MAX_LINES) {
        eprintln!("    {line}");
    }
    if lines.len() > MAX_LINES {
        eprintln!("    ... ({} more lines)", lines.len() - MAX_LINES);
    }
}

fn submit(file: Option<PathBuf>, no_copy: bool) -> Result<()> {
    let config = Config::load()?;
    let (file, dir) = locate(&config, file)?;
    let meta = TaskMeta::read(&dir)?;
    if !no_copy {
        let code = fs::read_to_string(&file)?;
        platform::copy_to_clipboard(&code)?;
        eprintln!(
            "{} {} to the clipboard",
            paint("copied", "32"),
            file.display()
        );
    }
    let url = meta.submit_url();
    platform::open_in_browser(&url)?;
    eprintln!("{} {url}", paint("opened", "32"));
    Ok(())
}

fn login() -> Result<()> {
    eprintln!("AtCoder's login page uses a CAPTCHA, so acrun cannot log in with your password.");
    eprintln!(
        "Log in with your browser, then copy the value of the `REVEL_SESSION` cookie for atcoder.jp."
    );
    let value = rpassword::prompt_password("REVEL_SESSION: ")?;
    let value = value.trim().trim_start_matches("REVEL_SESSION=");
    if value.is_empty() {
        bail!("empty value");
    }
    let path = atcoder::session_file();
    fs::create_dir_all(path.parent().context("invalid config dir")?)?;
    platform::write_secret(&path, value)?;
    eprintln!("{} {}", paint("saved", "32"), path.display());
    Ok(())
}

fn logout() -> Result<()> {
    let path = atcoder::session_file();
    if path.exists() {
        fs::remove_file(&path)?;
        eprintln!("{} {}", paint("removed", "32"), path.display());
    } else {
        eprintln!("not logged in");
    }
    Ok(())
}

fn init() -> Result<()> {
    let path = config::config_file();
    if path.exists() {
        eprintln!("{} already exists", path.display());
    } else {
        fs::create_dir_all(config::config_dir())?;
        fs::write(&path, toml::to_string(&Config::default())?)?;
        eprintln!("{} {}", paint("created", "32"), path.display());
    }
    let templates = config::config_dir().join("templates");
    fs::create_dir_all(&templates)?;
    eprintln!("put templates in {} (e.g. main.py)", templates.display());
    Ok(())
}

fn problems(args: ProblemsArgs) -> Result<()> {
    let config = Config::load()?;
    let user = args.user.clone().or(config.atcoder_user.clone());
    if args.unsolved && user.is_none() {
        bail!(
            "--unsolved needs your AtCoder user id: pass --user <id> or add `atcoder_user = \"<id>\"` to {}",
            config::config_file().display()
        );
    }
    let interactive = !args.list && !args.random;
    if interactive && !(std::io::stdout().is_terminal() && std::io::stdin().is_terminal()) {
        bail!("the problem picker needs a terminal; use --list or --random in scripts");
    }
    let loaded = problems::load(user.as_deref(), args.refresh)?;
    let filter = Filter {
        query: args.search.clone().unwrap_or_default(),
        kind: args.kind,
        diff: args.diff.unwrap_or_default(),
        unsolved: args.unsolved,
        korean: args.korean,
    };
    let sort = args.sort.or_else(problems::saved_sort).unwrap_or_default();

    if interactive {
        let outcome = tui::run(loaded.problems, filter, sort, user, loaded.notes)?;
        if let tui::Outcome::Setup(problem) = outcome {
            set_up_problem(&config, &problem, args.lang.as_deref())?;
        }
        return Ok(());
    }

    for note in &loaded.notes {
        eprintln!("{} {note}", paint("note:", "33"));
    }
    let mut view = problems::select(&loaded.problems, &filter, sort);
    if args.random {
        if view.is_empty() {
            bail!("no problem matches these filters");
        }
        let pick = view[problems::Rng::from_time().below(view.len())];
        view = vec![pick];
    } else if let Some(limit) = args.limit {
        view.truncate(limit);
    }
    let picked: Vec<&Problem> = view.iter().map(|&i| &loaded.problems[i]).collect();
    if args.json {
        let text = if args.random {
            serde_json::to_string_pretty(picked[0])?
        } else {
            serde_json::to_string_pretty(&picked)?
        };
        println!("{text}");
        return Ok(());
    }
    let color = std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none();
    for p in &picked {
        println!("{}", list_line(p, color));
    }
    if args.random {
        let p = picked[0];
        println!("{}", p.url);
        eprintln!(
            "set it up with: acrun new {} -o {}",
            p.contest,
            p.index.to_lowercase()
        );
    } else if picked.is_empty() {
        eprintln!("no problem matches these filters");
    }
    Ok(())
}

/// One line of `acrun problems --list`: contest, index, difficulty, status, date and title.
fn list_line(p: &Problem, color: bool) -> String {
    let diff = p.difficulty.map_or("-".to_string(), |d| d.to_string());
    let diff = format!("{diff:>5}");
    let diff = match p.difficulty {
        Some(d) if color => {
            let (r, g, b) = DiffColor::of(d).rgb();
            format!("\x1b[38;2;{r};{g};{b}m{diff}\x1b[0m")
        }
        _ => diff,
    };
    let status = p.status.mark();
    format!(
        "{:<14} {:<3} {diff}  {status}  {}  {}",
        p.contest,
        p.index,
        p.date,
        platform::printable(&p.title)
    )
}

/// What Enter in the picker does: the same files as `acrun new <contest> -o <task>`.
fn set_up_problem(config: &Config, problem: &Problem, lang: Option<&str>) -> Result<()> {
    let (lang_name, lang) = pick_language(config, lang)?;
    let dir = Path::new(&problem.contest).join(problem.index.to_lowercase());
    let client = atcoder::Client::new()?;
    let meta = TaskMeta {
        contest: problem.contest.clone(),
        task: problem.id.clone(),
        url: problem.url.clone(),
        time_limit_ms: None,
        language: Some(lang_name),
    };
    let count = prepare_task(&client, &dir, meta, lang)?;
    eprintln!(
        "{} {} ({count} samples) for {} {}",
        paint("created", "32"),
        dir.join(&lang.file).display(),
        problem.id,
        platform::printable(&problem.title)
    );
    // With the shell function from `acrun shell-init`, the shell moves into the directory.
    match std::env::var_os(CD_FILE_ENV).filter(|f| !f.is_empty()) {
        Some(cd_file) => {
            let abs = fs::canonicalize(&dir)?;
            fs::write(&cd_file, abs.to_string_lossy().as_bytes())?;
            eprintln!("{} {}", paint("moved to", "32"), dir.display());
        }
        None => eprintln!(
            "next: cd {}   (run `acrun shell-init --help` to move there automatically)",
            dir.display()
        ),
    }
    Ok(())
}
