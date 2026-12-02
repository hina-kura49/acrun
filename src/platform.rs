//! Clipboard, browser and file helpers.

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

/// Copies text using the first clipboard command that works on this system.
pub fn copy_to_clipboard(text: &str) -> Result<()> {
    let candidates: &[(&str, &[&str])] = if cfg!(target_os = "macos") {
        &[("pbcopy", &[])]
    } else if cfg!(windows) {
        &[("clip", &[])]
    } else {
        &[
            ("wl-copy", &[]),
            ("xclip", &["-selection", "clipboard"]),
            ("xsel", &["--clipboard", "--input"]),
            ("clip.exe", &[]),
        ]
    };
    for (program, args) in candidates {
        let Ok(mut child) = Command::new(program)
            .args(*args)
            .stdin(Stdio::piped())
            .spawn()
        else {
            continue;
        };
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(text.as_bytes())?;
        }
        if child.wait()?.success() {
            return Ok(());
        }
    }
    bail!(
        "no clipboard command found (tried {})",
        candidates
            .iter()
            .map(|(p, _)| *p)
            .collect::<Vec<_>>()
            .join(", ")
    )
}

pub fn open_in_browser(url: &str) -> Result<()> {
    let mut command = if cfg!(target_os = "macos") {
        let mut c = Command::new("open");
        c.arg(url);
        c
    } else if cfg!(windows) {
        // Not `cmd /C start`: cmd would treat `&`, `|` and `^` in the URL as operators.
        let mut c = Command::new("rundll32");
        c.args(["url.dll,FileProtocolHandler", url]);
        c
    } else {
        let mut c = Command::new("xdg-open");
        c.arg(url);
        c
    };
    // Keep the browser's own messages from drawing over `acrun problems`.
    let status = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    match status {
        Ok(s) if s.success() => Ok(()),
        _ => bail!("could not open a browser; open this URL yourself: {url}"),
    }
}

/// Writes a file in a task directory, refusing to write through a symbolic link
/// (a cloned repository could link `tests/sample-1.in` to `~/.bashrc`).
pub fn write_file(path: &Path, data: impl AsRef<[u8]>) -> Result<()> {
    refuse_symlink(path)?;
    fs::write(path, data).with_context(|| format!("failed to write {}", path.display()))
}

pub fn refuse_symlink(path: &Path) -> Result<()> {
    if fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        bail!(
            "{} is a symbolic link; acrun does not write through links",
            path.display()
        );
    }
    Ok(())
}

/// Writes a secret readable only by the user: whatever is at `path` (a file or a
/// link) is removed first and the file is created with mode 600, so it is never
/// readable by others, not even for a moment.
pub fn write_secret(path: &Path, data: &str) -> Result<()> {
    if fs::symlink_metadata(path).is_ok() {
        fs::remove_file(path)?;
    }
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .with_context(|| format!("failed to create {}", path.display()))?;
    file.write_all(data.as_bytes())?;
    Ok(())
}

/// Removes control characters (ESC and friends) from text that came from the network
/// before it is printed, so a title cannot move the cursor, retitle the terminal or
/// write to the clipboard. Newlines and tabs are kept.
pub fn printable(text: &str) -> String {
    text.chars()
        .filter(|&c| !c.is_control() || c == '\n' || c == '\t')
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn printable_drops_escape_sequences() {
        assert_eq!(
            printable("A\u{1b}]52;c;eA==\u{7}B\u{9b}2J"),
            "A]52;c;eA==B2J"
        );
        assert_eq!(printable("line 1\n\tline 2"), "line 1\n\tline 2");
    }

    #[cfg(unix)]
    #[test]
    fn writes_refuse_links_and_secrets_replace_them() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("target");
        fs::write(&target, "keep").unwrap();
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&target, &link).unwrap();

        assert!(write_file(&link, "x").is_err());
        assert_eq!(fs::read_to_string(&target).unwrap(), "keep");

        write_secret(&link, "cookie").unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "keep");
        assert!(
            !fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        let mode = fs::metadata(&link).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        assert_eq!(fs::read_to_string(&link).unwrap(), "cookie");
    }
}
