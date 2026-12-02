//! User configuration (`~/.config/acrun/config.toml`) and per-task metadata (`.acrun.toml`).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

pub const TASK_META_FILE: &str = ".acrun.toml";

/// How to build and run solutions written in one language.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Language {
    /// File name created in each task directory, e.g. `main.py`.
    pub file: String,
    /// Optional build command, run once before the samples.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<String>,
    /// Command that runs the solution. Receives a sample on stdin.
    pub run: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Config {
    /// Language used by `acrun new` when `--lang` is not given.
    pub default_language: String,
    /// Fallback time limit when the task page did not provide one.
    #[serde(default = "default_timeout_ms")]
    pub timeout_ms: u64,
    /// Your AtCoder user id, used by `acrun problems` to mark what you solved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub atcoder_user: Option<String>,
    pub languages: BTreeMap<String, Language>,
}

fn default_timeout_ms() -> u64 {
    2000
}

impl Default for Config {
    fn default() -> Self {
        let mut languages = BTreeMap::new();
        languages.insert(
            "python".to_string(),
            Language {
                file: "main.py".into(),
                build: None,
                run: "python3 {file}".into(),
            },
        );
        languages.insert(
            "pypy".to_string(),
            Language {
                file: "main.py".into(),
                build: None,
                run: "pypy3 {file}".into(),
            },
        );
        languages.insert(
            "cpp".to_string(),
            Language {
                file: "main.cpp".into(),
                build: Some("g++ -std=c++20 -O2 -o {dir}/a.out {file}".into()),
                run: "{dir}/a.out".into(),
            },
        );
        languages.insert(
            "rust".to_string(),
            Language {
                file: "main.rs".into(),
                build: Some("rustc --edition 2021 -O -o {dir}/a.out {file}".into()),
                run: "{dir}/a.out".into(),
            },
        );
        Config {
            default_language: "python".into(),
            timeout_ms: default_timeout_ms(),
            atcoder_user: None,
            languages,
        }
    }
}

impl Config {
    /// Loads the config file, falling back to the built-in defaults when it does not exist.
    pub fn load() -> Result<Self> {
        let path = config_file();
        if !path.exists() {
            return Ok(Config::default());
        }
        let text = fs::read_to_string(&path)
            .with_context(|| format!("failed to read {}", path.display()))?;
        toml::from_str(&text).with_context(|| format!("failed to parse {}", path.display()))
    }

    pub fn language(&self, name: &str) -> Result<&Language> {
        match self.languages.get(name) {
            Some(lang) => Ok(lang),
            None => bail!(
                "unknown language `{name}` (available: {})",
                self.languages
                    .keys()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }

    /// Finds the language for a solution file. Among the languages whose `file` (then
    /// extension) matches, the first of these wins: `preferred` (recorded by `acrun new`
    /// in `.acrun.toml`), `default_language`, the usual language of the extension
    /// (`main.py` → `python`, not `pypy`), then the first in name order.
    pub fn language_for_file(
        &self,
        path: &Path,
        preferred: Option<&str>,
    ) -> Option<(&str, &Language)> {
        let name = path.file_name()?.to_str()?;
        let ext = path.extension().and_then(|e| e.to_str());
        let usual = ext.and_then(|e| match e {
            "py" => Some("python"),
            "cpp" | "cc" | "cxx" => Some("cpp"),
            "rs" => Some("rust"),
            _ => None,
        });
        let order: Vec<&str> = [preferred, Some(self.default_language.as_str()), usual]
            .into_iter()
            .flatten()
            .collect();
        let pick = |matches: &dyn Fn(&Language) -> bool| -> Option<(&str, &Language)> {
            order
                .iter()
                .find_map(|k| self.languages.get_key_value(*k).filter(|(_, l)| matches(l)))
                .or_else(|| self.languages.iter().find(|(_, l)| matches(l)))
                .map(|(k, l)| (k.as_str(), l))
        };
        pick(&|l: &Language| l.file == name).or_else(|| {
            let ext = ext?;
            pick(&|l: &Language| {
                Path::new(&l.file).extension().and_then(|e| e.to_str()) == Some(ext)
            })
        })
    }
}

/// `$XDG_CONFIG_HOME/acrun`, or `~/.config/acrun` (also on macOS, like most CLI tools).
pub fn config_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("ACRUN_CONFIG_DIR") {
        return PathBuf::from(dir);
    }
    if let Some(dir) = std::env::var_os("XDG_CONFIG_HOME").filter(|d| !d.is_empty()) {
        return PathBuf::from(dir).join("acrun");
    }
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".config")
        .join("acrun")
}

pub fn config_file() -> PathBuf {
    config_dir().join("config.toml")
}

/// Template for a new solution file: `<config dir>/templates/<file name>`.
pub fn template_for(lang: &Language) -> Option<String> {
    fs::read_to_string(config_dir().join("templates").join(&lang.file)).ok()
}

/// Metadata stored in each task directory so that `test` and `submit` know where they are.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TaskMeta {
    pub contest: String,
    pub task: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_limit_ms: Option<u64>,
    /// The language chosen with `acrun new -l` (a key of `languages`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
}

impl TaskMeta {
    pub fn write(&self, dir: &Path) -> Result<()> {
        crate::platform::write_file(&dir.join(TASK_META_FILE), toml::to_string(self)?)?;
        Ok(())
    }

    /// Reads `.acrun.toml` from `dir`.
    pub fn read(dir: &Path) -> Result<Self> {
        let path = dir.join(TASK_META_FILE);
        let text = fs::read_to_string(&path).with_context(|| {
            format!(
                "{} not found; run this inside a task directory made by `acrun new`",
                path.display()
            )
        })?;
        let meta: TaskMeta =
            toml::from_str(&text).with_context(|| format!("failed to parse {}", path.display()))?;
        if !crate::atcoder::is_safe_id(&meta.contest) || !crate::atcoder::is_safe_id(&meta.task) {
            bail!(
                "{}: `contest` and `task` must be plain ids like abc387 and abc387_a",
                path.display()
            );
        }
        Ok(meta)
    }

    pub fn submit_url(&self) -> String {
        format!(
            "https://atcoder.jp/contests/{}/submit?taskScreenName={}",
            self.contest, self.task
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_round_trips_through_toml() {
        let config = Config::default();
        let text = toml::to_string(&config).unwrap();
        assert_eq!(toml::from_str::<Config>(&text).unwrap(), config);
    }

    #[test]
    fn reads_the_atcoder_user() {
        let config = Config {
            atcoder_user: Some("kura".into()),
            ..Config::default()
        };
        let text = toml::to_string(&config).unwrap();
        assert!(text.contains("atcoder_user = \"kura\""));
        assert_eq!(toml::from_str::<Config>(&text).unwrap(), config);
    }

    #[test]
    fn language_for_file_prefers_default_language() {
        let mut config = Config::default();
        assert_eq!(
            config
                .language_for_file(Path::new("a/main.py"), None)
                .unwrap()
                .0,
            "python"
        );
        config.default_language = "pypy".into();
        assert_eq!(
            config
                .language_for_file(Path::new("a/main.py"), None)
                .unwrap()
                .0,
            "pypy"
        );
        assert_eq!(
            config
                .language_for_file(Path::new("a/sol.cpp"), None)
                .unwrap()
                .0,
            "cpp"
        );
        assert!(
            config
                .language_for_file(Path::new("a/main.hs"), None)
                .is_none()
        );
    }

    #[test]
    fn main_py_runs_with_python_unless_told_otherwise() {
        let config = Config {
            default_language: "cpp".into(),
            ..Config::default()
        };
        // `pypy` sorts before `python`, but the usual language of .py wins.
        assert_eq!(
            config
                .language_for_file(Path::new("a/main.py"), None)
                .unwrap()
                .0,
            "python"
        );
        // A language recorded by `acrun new -l pypy` wins over both.
        assert_eq!(
            config
                .language_for_file(Path::new("a/main.py"), Some("pypy"))
                .unwrap()
                .0,
            "pypy"
        );
        // A recorded language whose file does not match is ignored.
        assert_eq!(
            config
                .language_for_file(Path::new("a/main.py"), Some("rust"))
                .unwrap()
                .0,
            "python"
        );
    }

    #[test]
    fn task_meta_rejects_unsafe_ids() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join(TASK_META_FILE),
            "contest = \"../x\"\ntask = \"a\"\nurl = \"\"\n",
        )
        .unwrap();
        assert!(TaskMeta::read(dir.path()).is_err());
        fs::write(
            dir.path().join(TASK_META_FILE),
            "contest = \"abc1\"\ntask = \"abc1_a\"\nurl = \"\"\nlanguage = \"pypy\"\n",
        )
        .unwrap();
        assert_eq!(
            TaskMeta::read(dir.path()).unwrap().language.as_deref(),
            Some("pypy")
        );
    }

    #[test]
    fn submit_url_points_to_the_task() {
        let meta = TaskMeta {
            contest: "abc387".into(),
            task: "abc387_a".into(),
            url: String::new(),
            time_limit_ms: None,
            language: None,
        };
        assert_eq!(
            meta.submit_url(),
            "https://atcoder.jp/contests/abc387/submit?taskScreenName=abc387_a"
        );
    }
}
