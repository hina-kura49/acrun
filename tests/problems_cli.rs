//! End-to-end checks of `acrun problems --list` / `--random` on a hand-made cache.
//! The API address points to a closed local port, so nothing leaves the machine.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/problems");

/// A cache with the fixture files, written now so they count as fresh.
fn cache(with_submissions: bool) -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    let cache = root.path().join("cache");
    fs::create_dir_all(cache.join("submissions")).unwrap();
    for name in [
        "merged-problems.json",
        "contests.json",
        "problem-models.json",
        "contest-problem.json",
    ] {
        fs::copy(Path::new(FIXTURES).join(name), cache.join(name)).unwrap();
    }
    if with_submissions {
        let subs = fs::read_to_string(Path::new(FIXTURES).join("submissions.json")).unwrap();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        fs::write(
            cache.join("submissions/sample_user.json"),
            format!("{{\"fetched_at\": {now}, \"submissions\": {subs}}}"),
        )
        .unwrap();
    }
    fs::create_dir(root.path().join("config")).unwrap();
    root
}

fn acrun(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_acrun"))
        .arg("problems")
        .args(args)
        .env("ACRUN_CONFIG_DIR", root.join("config"))
        .env("ACRUN_CACHE_DIR", root.join("cache"))
        .env("ACRUN_PROBLEMS_API", "http://127.0.0.1:9")
        .env("NO_COLOR", "1")
        .output()
        .unwrap()
}

fn stdout(out: &Output) -> String {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn lists_unsolved_abc_problems_in_a_difficulty_range() {
    let root = cache(true);
    let out = acrun(
        root.path(),
        &[
            "--list",
            "--user",
            "sample_user",
            "--type",
            "abc",
            "--diff",
            "200-1600",
            "--unsolved",
            "--sort",
            "easiest",
        ],
    );
    let text = stdout(&out);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2, "{text}");
    assert!(lines[0].starts_with("abc300") && lines[0].contains("Grid Walk"));
    assert!(lines[1].contains("1450") && lines[1].contains('✗'));
}

#[test]
fn prints_json() {
    let root = cache(true);
    let out = acrun(
        root.path(),
        &["--list", "--json", "--user", "sample_user", "-s", "cross"],
    );
    let json: serde_json::Value = serde_json::from_str(&stdout(&out)).unwrap();
    let first = &json[0];
    assert_eq!(first["id"], "abc300_c");
    assert_eq!(first["contest"], "abc300");
    assert_eq!(first["difficulty"], 812);
    assert_eq!(first["status"], "ac");
    assert_eq!(first["date"], "2023-04-29");
    assert_eq!(
        first["url"],
        "https://atcoder.jp/contests/abc300/tasks/abc300_c"
    );
}

#[test]
fn random_pick_respects_the_filters() {
    let root = cache(false);
    for _ in 0..5 {
        let out = acrun(root.path(), &["--random", "--type", "arc"]);
        let text = stdout(&out);
        assert!(text.starts_with("arc150"), "{text}");
        assert!(text.contains("https://atcoder.jp/contests/arc150/tasks/arc150_"));
    }
}

#[test]
fn unsolved_needs_a_user() {
    let root = cache(false);
    let out = acrun(root.path(), &["--list", "--unsolved"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("atcoder_user"));
}

#[test]
fn offline_without_a_cache_is_a_clear_error() {
    let root = tempfile::tempdir().unwrap();
    let out = acrun(root.path(), &["--list"]);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("no cached copy yet"), "{stderr}");
}

#[test]
fn offline_with_an_old_cache_uses_it_and_says_so() {
    let root = cache(false);
    let out = acrun(root.path(), &["--list", "--refresh", "-n", "1"]);
    assert!(stdout(&out).starts_with("abc300"));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("offline"), "{stderr}");
}

#[test]
fn the_picker_needs_a_terminal() {
    let root = cache(false);
    let out = acrun(root.path(), &[]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("--list"));
}

/// A local server that answers every request with `200 OK` and an HTML page,
/// like a maintenance page or a captive portal.
fn html_server() -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf);
            let body = "<html>Under maintenance</html>";
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    format!("http://{addr}")
}

#[test]
fn a_page_that_is_not_json_does_not_replace_the_cache() {
    let root = cache(false);
    let before = fs::read(root.path().join("cache/merged-problems.json")).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_acrun"))
        .args(["problems", "--list", "--refresh", "-n", "1"])
        .env("ACRUN_CONFIG_DIR", root.path().join("config"))
        .env("ACRUN_CACHE_DIR", root.path().join("cache"))
        .env("ACRUN_PROBLEMS_API", html_server())
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
    assert!(stdout(&out).starts_with("abc300"));
    let after = fs::read(root.path().join("cache/merged-problems.json")).unwrap();
    assert_eq!(before, after);
}
