use std::fs::{self, File};
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};

use legion_contracts::workflow_board::{WorkflowBoardRequestError, WorkflowBoardRequestErrorCode};
use legion_scm::live_git_cli::collect_safe_base_env;
use sha2::{Digest as _, Sha256};

const MAX_PROGRAM_BYTES: u64 = 256 * 1024 * 1024;

pub(crate) struct CheckLaunchIdentity {
    pub(crate) program: PathBuf,
    pub(crate) environment: Vec<(String, String)>,
    pub(crate) digest: String,
}

impl CheckLaunchIdentity {
    pub(crate) fn capture(root: &Path, program: &str) -> Result<Self, WorkflowBoardRequestError> {
        let mut environment = collect_safe_base_env();
        environment.push(("GIT_TERMINAL_PROMPT".to_owned(), "0".to_owned()));
        let path = resolve(root, program, &environment).ok_or_else(|| {
            WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::LaunchFailed,
                format!(
                    "Failed to execute planned check `{program}`: executable could not be resolved"
                ),
            )
        })?;
        let incomplete = |error| {
            WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::InputCaptureIncomplete,
                format!("Could not capture the planned check executable `{program}`: {error}"),
            )
        };
        let canonical = fs::canonicalize(&path).map_err(incomplete)?;
        let digest = fingerprint(&canonical, &environment).map_err(incomplete)?;
        Ok(Self {
            program: path,
            environment,
            digest,
        })
    }

    /// The folder to start the check in, or a refusal made before any process exists.
    ///
    /// Windows runs a batch launcher such as `npm.cmd` through `cmd.exe`. That program reads some
    /// characters as syntax even inside quotes, and it silently moves to the Windows folder when
    /// started in a `\\?\` or network path.
    pub(crate) fn launch_directory(
        &self,
        root: &Path,
        arguments: &[String],
    ) -> Result<PathBuf, WorkflowBoardRequestError> {
        let batch = cfg!(windows)
            && (has_extension(&self.program, "cmd") || has_extension(&self.program, "bat"));
        if !batch {
            return Ok(root.to_path_buf());
        }
        let refuse = |reason: String| {
            WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::LaunchFailed,
                format!(
                    "The planned check was not started: `{}` is a Windows batch launcher, and {reason}.",
                    self.program.display()
                ),
            )
        };
        if let Some(argument) = arguments
            .iter()
            .find(|argument| argument.contains(['"', '%', '!', '^', '&', '|', '<', '>']))
        {
            return Err(refuse(format!(
                "the argument `{argument}` has a character that Windows could read as a command"
            )));
        }
        // Quotes protect the launcher's own path from everything but `%`.
        if self.program.to_string_lossy().contains('%') {
            return Err(refuse(
                "its path has a `%`, which Windows could replace".to_owned(),
            ));
        }
        let shown = root.to_string_lossy();
        let plain = shown.strip_prefix(r"\\?\").unwrap_or(&shown);
        if plain.as_bytes().get(1) != Some(&b':') {
            return Err(refuse(
                "it cannot run in a folder without a drive letter".to_owned(),
            ));
        }
        Ok(PathBuf::from(plain))
    }
}

fn resolve(root: &Path, program: &str, environment: &[(String, String)]) -> Option<PathBuf> {
    let path = Path::new(program);
    if path.has_root() || path.components().count() > 1 {
        return executable_candidate(root.join(path));
    }
    let search_path = environment.iter().find(|(key, _)| key == "PATH");
    search_path
        .into_iter()
        .flat_map(|(_, path)| std::env::split_paths(path))
        .find_map(|entry| executable_candidate(root.join(entry).join(program)))
        .or_else(|| platform_program(program, environment))
}

/// Windows starts a file by its extension. The extensionless `npm` beside `npm.cmd` is a Unix
/// script, so it is never a candidate.
#[cfg(windows)]
fn executable_candidate(path: PathBuf) -> Option<PathBuf> {
    const LAUNCHABLE: [&str; 4] = ["exe", "com", "bat", "cmd"];
    if LAUNCHABLE.iter().any(|kind| has_extension(&path, kind)) && path.is_file() {
        return Some(path);
    }
    LAUNCHABLE.iter().find_map(|kind| {
        let mut candidate = path.as_os_str().to_owned();
        candidate.push(".");
        candidate.push(kind);
        Some(PathBuf::from(candidate)).filter(|candidate| candidate.is_file())
    })
}

#[cfg(not(windows))]
fn executable_candidate(path: PathBuf) -> Option<PathBuf> {
    let metadata = fs::metadata(&path).ok()?;
    if !metadata.is_file() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        if metadata.permissions().mode() & 0o111 == 0 {
            return None;
        }
    }
    Some(path)
}

fn has_extension(path: &Path, expected: &str) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case(expected))
}

#[cfg(windows)]
fn platform_program(program: &str, environment: &[(String, String)]) -> Option<PathBuf> {
    let (_, system_root) = environment.iter().find(|(key, _)| key == "SYSTEMROOT")?;
    let root = Path::new(system_root);
    executable_candidate(root.join("System32").join(program))
        .or_else(|| executable_candidate(root.join(program)))
}

#[cfg(not(windows))]
fn platform_program(_program: &str, _environment: &[(String, String)]) -> Option<PathBuf> {
    None
}

fn fingerprint(program: &Path, environment: &[(String, String)]) -> io::Result<String> {
    let mut program_file = File::open(program)?;
    let metadata = program_file.metadata()?;
    if !metadata.is_file() || metadata.len() > MAX_PROGRAM_BYTES {
        return Err(io::Error::other(
            "executable is not a regular file within the 256 MiB capture limit",
        ));
    }
    let mut hasher = Sha256::new();
    hasher.update(b"legioncode.planned-check-launch.v1\0");
    hasher.update(program.as_os_str().as_encoded_bytes());
    hasher.update(b"\0");
    for (key, value) in environment {
        hasher.update(key.as_bytes());
        hasher.update(b"\0");
        hasher.update(value.as_bytes());
        hasher.update(b"\0");
    }
    hasher.update(b"\0");
    hasher.update(metadata.len().to_le_bytes());
    let mut received = 0_u64;
    let mut buffer = [0_u8; 16 * 1024];
    loop {
        let count = program_file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        received += count as u64;
        if received > metadata.len() {
            return Err(io::Error::other("executable changed during capture"));
        }
        hasher.update(&buffer[..count]);
    }
    if received != metadata.len() || program_file.metadata()?.modified()? != metadata.modified()? {
        return Err(io::Error::other("executable changed during capture"));
    }
    Ok(format!("sha256:{:x}", hasher.finalize()))
}
