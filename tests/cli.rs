//! End-to-end checks of `acrun test` on a task directory, without touching AtCoder.
#![cfg(unix)]

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn task_dir(solution: &str) -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    let config = root.path().join("config");
    fs::create_dir(&config).unwrap();
    fs::write(
        config.join("config.toml"),
        "default_language = \"sh\"\n[languages.sh]\nfile = \"main.sh\"\nrun = \"sh {file}\"\n",
    )
    .unwrap();
    let task = root.path().join("task");
    fs::create_dir_all(task.join("tests")).unwrap();
    fs::write(task.join("tests/sample-1.in"), "2 3\n").unwrap();
    fs::write(task.join("tests/sample-1.out"), "5\n").unwrap();
    fs::write(task.join("tests/sample-2.in"), "10 20\n").unwrap();
    fs::write(task.join("tests/sample-2.out"), "30\n").unwrap();
    fs::write(
        task.join(".acrun.toml"),
        "contest = \"abc000\"\ntask = \"abc000_a\"\nurl = \"https://atcoder.jp/contests/abc000/tasks/abc000_a\"\ntime_limit_ms = 1000\n",
    )
    .unwrap();
    fs::write(task.join("main.sh"), solution).unwrap();
    root
}

fn acrun_test(root: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_acrun"))
        .arg("test")
        .current_dir(root.join("task"))
        .env("ACRUN_CONFIG_DIR", root.join("config"))
        .env("NO_COLOR", "1")
        .output()
        .unwrap()
}

#[test]
fn all_samples_pass() {
    let root = task_dir("read a b; echo $((a + b))\n");
    let out = acrun_test(root.path());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    assert!(stderr.contains("sample-1     AC"), "{stderr}");
    assert!(stderr.contains("2/2 passed"), "{stderr}");
}

#[test]
fn wrong_answer_shows_the_diff_and_fails() {
    let root = task_dir("read a b; echo $((a * b))\n");
    let out = acrun_test(root.path());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success());
    assert!(stderr.contains("sample-1     WA"), "{stderr}");
    assert!(
        stderr.contains("expected:\n    5\n  actual:\n    6"),
        "{stderr}"
    );
    assert!(stderr.contains("0/2 passed"), "{stderr}");
}

#[test]
fn missing_samples_is_an_error() {
    let root = task_dir("echo 5\n");
    fs::remove_dir_all(root.path().join("task/tests")).unwrap();
    let out = acrun_test(root.path());
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("acrun fetch"));
}
