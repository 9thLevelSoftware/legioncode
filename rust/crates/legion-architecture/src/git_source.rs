use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use crate::{AnalysisOptions, ArchitectureError};

pub(crate) struct GitSource {
    root: PathBuf,
    pub baseline: String,
    pub files: Vec<GitFile>,
    pub limited: bool,
}

pub(crate) struct GitFile {
    pub path: String,
    pub oid: String,
    pub size: u64,
}

fn command(root: &Path) -> Command {
    let mut command = Command::new("git");
    command
        .arg("--no-optional-locks")
        .args(["-c", "core.fsmonitor=false"])
        .arg("-C")
        .arg(root);
    command.env("GIT_TERMINAL_PROMPT", "0");
    command
}

fn output(root: &Path, args: &[&str], limit: u64) -> Result<Vec<u8>, ArchitectureError> {
    let mut child = command(root)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut bytes = Vec::new();
    let result = child
        .stdout
        .take()
        .ok_or_else(|| ArchitectureError::Baseline("Git output is unavailable".to_owned()))?
        .take(limit + 1)
        .read_to_end(&mut bytes);
    if result.is_err() || bytes.len() as u64 > limit {
        let _ = child.kill();
        let _ = child.wait();
        return Err(ArchitectureError::Baseline(
            "Git output exceeded the analysis limit".to_owned(),
        ));
    }
    if !child.wait()?.success() {
        return Err(ArchitectureError::Baseline(
            "Git could not resolve the requested source".to_owned(),
        ));
    }
    Ok(bytes)
}

fn text(root: &Path, args: &[&str]) -> Result<String, ArchitectureError> {
    String::from_utf8(output(root, args, 4096)?)
        .map(|value| value.trim().to_owned())
        .map_err(|_| {
            ArchitectureError::Baseline("Git returned an invalid source identifier".to_owned())
        })
}

impl GitSource {
    pub fn open(
        root: &Path,
        baseline: &str,
        options: &AnalysisOptions,
    ) -> Result<Self, ArchitectureError> {
        if baseline.is_empty() || baseline.len() > 256 || baseline.chars().any(char::is_control) {
            return Err(ArchitectureError::Baseline(
                "A valid Git baseline is required".to_owned(),
            ));
        }
        let baseline = text(
            root,
            &[
                "rev-parse",
                "--verify",
                "--end-of-options",
                &format!("{baseline}^{{commit}}"),
            ],
        )?;
        let repository =
            PathBuf::from(text(root, &["rev-parse", "--show-toplevel"])?).canonicalize()?;
        let prefix = root
            .strip_prefix(&repository)
            .map_err(|_| {
                ArchitectureError::Baseline("Project is outside its Git repository".to_owned())
            })?
            .to_string_lossy()
            .replace('\\', "/");
        let selector = if prefix.is_empty() { "." } else { &prefix };
        let tree = output(
            &repository,
            &["ls-tree", "-rlz", "--full-tree", &baseline, "--", selector],
            32 * 1024 * 1024,
        )?;
        let mut files = Vec::new();
        let mut limited = false;
        for row in tree.split(|byte| *byte == 0).filter(|row| !row.is_empty()) {
            if files.len() >= options.max_files {
                limited = true;
                break;
            }
            let Some(file) = parse_file(row, &prefix) else {
                continue;
            };
            if included(&file.path) {
                files.push(file);
            }
        }
        Ok(Self {
            root: repository,
            baseline,
            files,
            limited,
        })
    }

    pub fn reader(&self) -> Result<GitBlobs, ArchitectureError> {
        GitBlobs::open(&self.root)
    }
}

fn relative(path: &str, prefix: &str) -> Option<String> {
    if prefix.is_empty() {
        Some(path.to_owned())
    } else {
        path.strip_prefix(&format!("{prefix}/")).map(str::to_owned)
    }
}

fn parse_file(row: &[u8], prefix: &str) -> Option<GitFile> {
    let split = row.iter().position(|byte| *byte == b'\t')?;
    let metadata: Vec<_> = std::str::from_utf8(&row[..split])
        .ok()?
        .split_whitespace()
        .collect();
    if metadata.len() != 4 || !matches!(metadata[0], "100644" | "100755") || metadata[1] != "blob" {
        return None;
    }
    Some(GitFile {
        path: relative(std::str::from_utf8(&row[split + 1..]).ok()?, prefix)?,
        oid: metadata[2].to_owned(),
        size: metadata[3].parse().ok()?,
    })
}

fn included(path: &str) -> bool {
    !path.split('/').any(|segment| {
        matches!(
            segment,
            ".git"
                | ".hg"
                | ".svn"
                | "node_modules"
                | "target"
                | "dist"
                | "build"
                | ".next"
                | ".venv"
                | "venv"
                | "__pycache__"
                | ".legioncode"
                | ".t3"
                | ".gradle"
                | "Pods"
                | ".build"
                | ".repos"
        )
    })
}

pub(crate) struct GitBlobs {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl GitBlobs {
    fn open(root: &Path) -> Result<Self, ArchitectureError> {
        let mut child = command(root)
            .args(["cat-file", "--batch"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let input = child
            .stdin
            .take()
            .ok_or_else(|| ArchitectureError::Baseline("Git input is unavailable".to_owned()))?;
        let output =
            BufReader::new(child.stdout.take().ok_or_else(|| {
                ArchitectureError::Baseline("Git output is unavailable".to_owned())
            })?);
        Ok(Self {
            child,
            input,
            output,
        })
    }

    pub fn read(&mut self, file: &GitFile, limit: u64) -> Result<Vec<u8>, ArchitectureError> {
        writeln!(self.input, "{}", file.oid)?;
        self.input.flush()?;
        let mut header = String::new();
        self.output.read_line(&mut header)?;
        let fields: Vec<_> = header.split_whitespace().collect();
        if fields.len() != 3
            || fields[0] != file.oid
            || fields[1] != "blob"
            || fields[2].parse::<u64>().ok() != Some(file.size)
            || file.size > limit
        {
            return Err(ArchitectureError::Baseline(
                "Git returned an unexpected source object".to_owned(),
            ));
        }
        let size = usize::try_from(file.size).map_err(|_| {
            ArchitectureError::Baseline("Git source object is too large".to_owned())
        })?;
        let mut bytes = vec![0; size];
        self.output.read_exact(&mut bytes)?;
        let mut delimiter = [0];
        self.output.read_exact(&mut delimiter)?;
        if delimiter != *b"\n" {
            return Err(ArchitectureError::Baseline(
                "Git returned an invalid source boundary".to_owned(),
            ));
        }
        Ok(bytes)
    }
}

impl Drop for GitBlobs {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
