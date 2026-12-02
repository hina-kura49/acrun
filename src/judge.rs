//! Running a solution against the samples in `tests/` and comparing the output.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use wait_timeout::ChildExt;

#[derive(Debug, Clone, PartialEq)]
pub struct Case {
    pub name: String,
    pub input: PathBuf,
    pub output: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Ac,
    Wa,
    Re,
    Tle,
}

impl Verdict {
    pub fn label(self) -> &'static str {
        match self {
            Verdict::Ac => "AC",
            Verdict::Wa => "WA",
            Verdict::Re => "RE",
            Verdict::Tle => "TLE",
        }
    }
}

#[derive(Debug)]
pub struct CaseResult {
    pub verdict: Verdict,
    pub elapsed: Duration,
    pub stdout: String,
    pub stderr: String,
    pub exit_code: Option<i32>,
}

/// Lists `tests/*.in` that have a matching `.out`, sorted by sample number.
pub fn collect_cases(dir: &Path) -> Result<Vec<Case>> {
    let tests = dir.join("tests");
    let entries = fs::read_dir(&tests).with_context(|| {
        format!(
            "{} not found; fetch the samples with `acrun new` or `acrun fetch`",
            tests.display()
        )
    })?;
    let mut cases = Vec::new();
    for entry in entries {
        let path = entry?.path();
        if path.extension().and_then(|e| e.to_str()) != Some("in") {
            continue;
        }
        let output = path.with_extension("out");
        if !output.exists() {
            continue;
        }
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_string();
        cases.push(Case {
            name,
            input: path,
            output,
        });
    }
    cases.sort_by_key(|c| natural_key(&c.name));
    Ok(cases)
}

/// Sorts `sample-10` after `sample-2`.
fn natural_key(name: &str) -> (String, u64) {
    let digits: String = name
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit())
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let prefix = name[..name.len() - digits.len()].to_string();
    (prefix, digits.parse().unwrap_or(0))
}

/// Replaces `{file}` and `{dir}` in a configured command. Paths are shell-quoted.
///
/// One pass from left to right: a path that contains `{dir}` (a directory named
/// `x{dir}$(cmd)`) must not be expanded again, or its text would escape the quotes.
pub fn expand(template: &str, file: &Path, dir: &Path) -> String {
    let (file, dir) = (shell_quote(file), shell_quote(dir));
    let mut out = String::with_capacity(template.len() + file.len() + dir.len());
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let tail = &rest[start..];
        if let Some(after) = tail.strip_prefix("{file}") {
            out.push_str(&file);
            rest = after;
        } else if let Some(after) = tail.strip_prefix("{dir}") {
            out.push_str(&dir);
            rest = after;
        } else {
            out.push('{');
            rest = &tail[1..];
        }
    }
    out.push_str(rest);
    out
}

fn shell_quote(path: &Path) -> String {
    let s = path.to_string_lossy();
    if cfg!(windows) {
        format!("\"{s}\"")
    } else if s
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "/._-+".contains(c))
    {
        s.into_owned()
    } else {
        format!("'{}'", s.replace('\'', r"'\''"))
    }
}

#[cfg(windows)]
pub fn shell(command: &str) -> Command {
    use std::os::windows::process::CommandExt;
    // Pass the line to cmd as-is: the default argument quoting would turn the
    // quotes around paths into `\"`, which cmd does not understand.
    let mut c = Command::new("cmd");
    c.arg("/C").raw_arg(command);
    c
}

#[cfg(not(windows))]
pub fn shell(command: &str) -> Command {
    let mut c = Command::new("sh");
    c.args(["-c", command]);
    c
}

/// Puts the solution in its own process group, so that a timeout can stop
/// everything it started (e.g. `ulimit -s unlimited; ./a.out` runs under a shell).
#[cfg(unix)]
fn isolate(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    command.process_group(0);
}

#[cfg(not(unix))]
fn isolate(_command: &mut Command) {}

/// Runs the build command, failing with its output when it does not succeed.
pub fn build(command: &str, dir: &Path) -> Result<()> {
    let status = shell(command)
        .current_dir(dir)
        .status()
        .with_context(|| format!("failed to start `{command}`"))?;
    if !status.success() {
        bail!("build failed: `{command}`");
    }
    Ok(())
}

fn read_pipe<R: Read + Send + 'static>(pipe: Option<R>) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut buf);
        }
        buf
    })
}

/// Stops everything left in the solution's process group (on Unix).
fn kill_group(child: &Child) {
    #[cfg(unix)]
    if let Ok(pid) = i32::try_from(child.id()) {
        // SAFETY: plain syscall; a negative pid targets the group created by `isolate`.
        unsafe {
            libc::kill(-pid, libc::SIGKILL);
        }
    }
    #[cfg(not(unix))]
    let _ = child;
}

fn kill(child: &mut Child) {
    kill_group(child);
    let _ = child.kill();
    let _ = child.wait();
}

/// Runs the cases on up to `jobs` threads at once and returns the results in case
/// order. Solutions are mostly waiting for an interpreter to start, so running
/// them side by side makes `acrun test` about as fast as the slowest sample.
pub fn run_cases(
    command: &str,
    dir: &Path,
    cases: &[Case],
    timeout: Duration,
    float_error: Option<f64>,
    jobs: usize,
) -> Vec<Result<CaseResult>> {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let next = AtomicUsize::new(0);
    let slots: Vec<Mutex<Option<Result<CaseResult>>>> =
        cases.iter().map(|_| Mutex::new(None)).collect();
    thread::scope(|scope| {
        for _ in 0..jobs.clamp(1, cases.len().max(1)) {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(case) = cases.get(i) else { break };
                    let result = run_case(command, dir, case, timeout, float_error);
                    *slots[i].lock().unwrap_or_else(|e| e.into_inner()) = Some(result);
                }
            });
        }
    });
    slots
        .into_iter()
        .map(|slot| {
            slot.into_inner()
                .unwrap_or_else(|e| e.into_inner())
                .unwrap_or_else(|| Err(anyhow::anyhow!("the case did not run")))
        })
        .collect()
}

pub fn run_case(
    command: &str,
    dir: &Path,
    case: &Case,
    timeout: Duration,
    float_error: Option<f64>,
) -> Result<CaseResult> {
    let input = fs::read(&case.input)?;
    // A file that is not UTF-8 is compared as best we can rather than aborting the run.
    let expected = String::from_utf8_lossy(&fs::read(&case.output)?).into_owned();

    let start = Instant::now();
    let mut command_line = shell(command);
    isolate(&mut command_line);
    let mut child = command_line
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("failed to start `{command}`"))?;
    let mut stdin = child.stdin.take();
    let writer = thread::spawn(move || {
        if let Some(stdin) = stdin.as_mut() {
            let _ = stdin.write_all(&input);
        }
    });
    let stdout = read_pipe(child.stdout.take());
    let stderr = read_pipe(child.stderr.take());

    let status = match child.wait_timeout(timeout)? {
        Some(status) => {
            // Something started in the background (`sleep 9 & echo 3`) would keep the
            // pipes open and make the readers below wait for it.
            kill_group(&child);
            Some(status)
        }
        None => {
            kill(&mut child);
            None
        }
    };
    let elapsed = start.elapsed();
    let _ = writer.join();
    let stdout = String::from_utf8_lossy(&stdout.join().unwrap_or_default()).into_owned();
    let stderr = String::from_utf8_lossy(&stderr.join().unwrap_or_default()).into_owned();

    let (verdict, exit_code) = match status {
        None => (Verdict::Tle, None),
        Some(s) if !s.success() => (Verdict::Re, s.code()),
        Some(s) if outputs_match(&expected, &stdout, float_error) => (Verdict::Ac, s.code()),
        Some(s) => (Verdict::Wa, s.code()),
    };
    Ok(CaseResult {
        verdict,
        elapsed,
        stdout,
        stderr,
        exit_code,
    })
}

/// Compares token by token (so trailing spaces and the final newline do not matter, like AtCoder's judge).
/// With `float_error`, numeric tokens may differ by that absolute or relative error.
pub fn outputs_match(expected: &str, actual: &str, float_error: Option<f64>) -> bool {
    let lines = |s: &str| -> Vec<Vec<String>> {
        let mut lines: Vec<Vec<String>> = s
            .lines()
            .map(|l| l.split_whitespace().map(str::to_string).collect())
            .collect();
        while lines.last().is_some_and(|l| l.is_empty()) {
            lines.pop();
        }
        lines
    };
    let (expected, actual) = (lines(expected), lines(actual));
    if expected.len() != actual.len() {
        return false;
    }
    expected.iter().zip(&actual).all(|(e, a)| {
        e.len() == a.len()
            && e.iter()
                .zip(a)
                .all(|(e, a)| e == a || float_error.is_some_and(|err| floats_close(e, a, err)))
    })
}

fn floats_close(expected: &str, actual: &str, error: f64) -> bool {
    match (expected.parse::<f64>(), actual.parse::<f64>()) {
        (Ok(e), Ok(a)) => {
            let diff = (e - a).abs();
            diff <= error || diff <= error * e.abs()
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_trailing_whitespace_and_newlines() {
        assert!(outputs_match("1 2\n3\n", "1 2 \n3", None));
        assert!(outputs_match("Yes\n", "Yes\n\n", None));
        assert!(!outputs_match("1 2\n", "1\n2\n", None));
        assert!(!outputs_match("Yes\n", "yes\n", None));
    }

    #[test]
    fn allows_float_error_only_when_asked() {
        assert!(!outputs_match("0.333333\n", "0.3333333333\n", None));
        assert!(outputs_match("0.333333\n", "0.3333333333\n", Some(1e-6)));
        assert!(!outputs_match("0.33\n", "0.34\n", Some(1e-6)));
        assert!(outputs_match("1000000000\n", "1000000001\n", Some(1e-6)));
    }

    #[test]
    fn sorts_cases_naturally() {
        let dir = tempfile::tempdir().unwrap();
        let tests = dir.path().join("tests");
        fs::create_dir(&tests).unwrap();
        for n in [1, 2, 10] {
            fs::write(tests.join(format!("sample-{n}.in")), "").unwrap();
            fs::write(tests.join(format!("sample-{n}.out")), "").unwrap();
        }
        fs::write(tests.join("orphan.in"), "").unwrap();
        let names: Vec<_> = collect_cases(dir.path())
            .unwrap()
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(names, ["sample-1", "sample-2", "sample-10"]);
    }

    #[cfg(unix)]
    #[test]
    fn judges_ac_wa_re_tle() {
        let dir = tempfile::tempdir().unwrap();
        let tests = dir.path().join("tests");
        fs::create_dir(&tests).unwrap();
        fs::write(tests.join("s.in"), "3\n").unwrap();
        fs::write(tests.join("s.out"), "3\n").unwrap();
        let case = &collect_cases(dir.path()).unwrap()[0];
        let t = Duration::from_millis(500);
        assert_eq!(
            run_case("cat", dir.path(), case, t, None).unwrap().verdict,
            Verdict::Ac
        );
        assert_eq!(
            run_case("echo 4", dir.path(), case, t, None)
                .unwrap()
                .verdict,
            Verdict::Wa
        );
        assert_eq!(
            run_case("exit 1", dir.path(), case, t, None)
                .unwrap()
                .verdict,
            Verdict::Re
        );
        assert_eq!(
            run_case("sleep 5", dir.path(), case, t, None)
                .unwrap()
                .verdict,
            Verdict::Tle
        );
    }

    #[cfg(unix)]
    #[test]
    fn tle_stops_processes_started_by_the_shell() {
        let dir = tempfile::tempdir().unwrap();
        let tests = dir.path().join("tests");
        fs::create_dir(&tests).unwrap();
        fs::write(tests.join("s.in"), "3\n").unwrap();
        fs::write(tests.join("s.out"), "3\n").unwrap();
        let case = &collect_cases(dir.path()).unwrap()[0];
        let start = Instant::now();
        let result = run_case(
            "sleep 5; cat",
            dir.path(),
            case,
            Duration::from_millis(300),
            None,
        )
        .unwrap();
        assert_eq!(result.verdict, Verdict::Tle);
        assert!(
            start.elapsed() < Duration::from_secs(3),
            "{:?}",
            start.elapsed()
        );
    }

    #[cfg(windows)]
    #[test]
    fn runs_quoted_commands_through_cmd() {
        let dir = tempfile::tempdir().unwrap();
        let tests = dir.path().join("tests");
        fs::create_dir(&tests).unwrap();
        fs::write(tests.join("s.in"), "3\r\n").unwrap();
        fs::write(tests.join("s.out"), "hello world\n").unwrap();
        let case = &collect_cases(dir.path()).unwrap()[0];
        let t = Duration::from_secs(5);
        let result = run_case("echo \"hello world\"", dir.path(), case, t, None).unwrap();
        assert_eq!(result.stdout.trim(), "\"hello world\"");
        let script = dir.path().join("my script.cmd");
        fs::write(&script, "@echo hello world\r\n").unwrap();
        let command = expand("{file}", &script, dir.path());
        let result = run_case(&command, dir.path(), case, t, None).unwrap();
        assert_eq!(result.verdict, Verdict::Ac, "{result:?}");
    }

    #[cfg(unix)]
    #[test]
    fn runs_cases_side_by_side_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let tests = dir.path().join("tests");
        fs::create_dir(&tests).unwrap();
        for n in 1..=4 {
            fs::write(tests.join(format!("s-{n}.in")), format!("{n}\n")).unwrap();
            let out = if n == 3 {
                "x".to_string()
            } else {
                n.to_string()
            };
            fs::write(tests.join(format!("s-{n}.out")), format!("{out}\n")).unwrap();
        }
        let cases = collect_cases(dir.path()).unwrap();
        let start = Instant::now();
        let results = run_cases(
            "sleep 0.5; cat",
            dir.path(),
            &cases,
            Duration::from_secs(5),
            None,
            4,
        );
        let elapsed = start.elapsed();
        let verdicts: Vec<_> = results.into_iter().map(|r| r.unwrap().verdict).collect();
        assert_eq!(
            verdicts,
            [Verdict::Ac, Verdict::Ac, Verdict::Wa, Verdict::Ac]
        );
        assert!(elapsed < Duration::from_millis(1500), "{elapsed:?}");
        let one = run_cases("cat", dir.path(), &cases, Duration::from_secs(5), None, 1);
        assert_eq!(one.len(), 4);
    }

    #[cfg(unix)]
    #[test]
    fn a_background_process_does_not_hold_the_run() {
        let dir = tempfile::tempdir().unwrap();
        let tests = dir.path().join("tests");
        fs::create_dir(&tests).unwrap();
        fs::write(tests.join("s.in"), "").unwrap();
        fs::write(tests.join("s.out"), "3\n").unwrap();
        let case = &collect_cases(dir.path()).unwrap()[0];
        let start = Instant::now();
        let result = run_case(
            "sleep 5 & echo 3",
            dir.path(),
            case,
            Duration::from_millis(2000),
            None,
        )
        .unwrap();
        assert_eq!(result.verdict, Verdict::Ac);
        assert!(
            start.elapsed() < Duration::from_secs(3),
            "{:?}",
            start.elapsed()
        );
    }

    #[test]
    fn expected_output_that_is_not_utf8_does_not_abort() {
        let dir = tempfile::tempdir().unwrap();
        let tests = dir.path().join("tests");
        fs::create_dir(&tests).unwrap();
        fs::write(tests.join("s.in"), "").unwrap();
        fs::write(tests.join("s.out"), b"\xff\n").unwrap();
        let case = &collect_cases(dir.path()).unwrap()[0];
        let result = run_case("echo x", dir.path(), case, Duration::from_secs(5), None).unwrap();
        assert_eq!(result.verdict, Verdict::Wa);
    }

    #[cfg(unix)]
    #[test]
    fn paths_containing_placeholders_are_not_expanded_again() {
        let dir = Path::new("/t/x{dir}$(touch PWNED)");
        let cmd = expand("python3 {file} {dir}", &dir.join("main.py"), dir);
        assert_eq!(
            cmd,
            "python3 '/t/x{dir}$(touch PWNED)/main.py' '/t/x{dir}$(touch PWNED)'"
        );
        assert_eq!(
            expand("echo {x} {{dir}}", dir, Path::new("/d")),
            "echo {x} {/d}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_hostile_directory_name_runs_nothing() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("x{dir}$(touch PWNED)");
        fs::create_dir_all(dir.join("tests")).unwrap();
        fs::write(dir.join("tests/s.in"), "1\n").unwrap();
        fs::write(dir.join("tests/s.out"), "1\n").unwrap();
        fs::write(dir.join("main.sh"), "cat\n").unwrap();
        let case = &collect_cases(&dir).unwrap()[0];
        let cmd = expand("sh {file}", &dir.join("main.sh"), &dir);
        let result = run_case(&cmd, &dir, case, Duration::from_secs(5), None).unwrap();
        assert_eq!(result.verdict, Verdict::Ac);
        assert!(!dir.join("PWNED").exists() && !root.path().join("PWNED").exists());
    }

    #[test]
    fn quotes_paths_with_spaces() {
        let cmd = expand(
            "python3 {file}",
            Path::new("/a b/main.py"),
            Path::new("/a b"),
        );
        if cfg!(windows) {
            assert_eq!(cmd, "python3 \"/a b/main.py\"");
        } else {
            assert_eq!(cmd, "python3 '/a b/main.py'");
        }
    }
}
