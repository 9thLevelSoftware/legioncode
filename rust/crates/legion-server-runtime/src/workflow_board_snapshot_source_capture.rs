use super::*;

/// Captures tracked/nonignored Git source, or bounded non-Git source, excluding board metadata.
/// Ignored dependencies, toolchains, and external inputs remain outside this mutable-source boundary.
pub(crate) fn capture_check_source_inputs(
    root: &Path,
) -> Result<String, WorkflowBoardRequestError> {
    let paths = check_source_paths(root)?;
    let mut hasher = Sha256::new();
    let mut remaining = MAX_CHECK_INPUT_BYTES;
    for relative in paths {
        let path = root.join(&relative);
        if fs::symlink_metadata(&path)
            .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
        {
            hasher.update(relative.as_os_str().as_encoded_bytes());
            hasher.update(b"\0DELETED\0");
            continue;
        }
        if check_input_kind(root, &relative)? == CheckInputKind::EmptyDirectory {
            hasher.update(relative.as_os_str().as_encoded_bytes());
            hasher.update(b"\0EMPTY_DIRECTORY\0");
            continue;
        }
        let mut file =
            fs::File::open(&path).map_err(|error| incomplete_capture(&relative, error))?;
        let metadata = file
            .metadata()
            .map_err(|error| incomplete_capture(&relative, error))?;
        if metadata.len() > remaining {
            return Err(incomplete_capture(
                &relative,
                "source byte budget exceeded (768 MiB)",
            ));
        }
        hasher.update(relative.as_os_str().as_encoded_bytes());
        hasher.update(b"\0");
        hasher.update(metadata.len().to_le_bytes());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            hasher.update((metadata.permissions().mode() & 0o111).to_le_bytes());
        }
        let mut buffer = [0_u8; 16 * 1024];
        let mut received = 0_u64;
        loop {
            let count = file
                .read(&mut buffer)
                .map_err(|error| incomplete_capture(&relative, error))?;
            if count == 0 {
                break;
            }
            received += count as u64;
            if received > remaining || received > metadata.len() {
                return Err(incomplete_capture(
                    &relative,
                    "source changed during capture or exceeded its byte budget",
                ));
            }
            hasher.update(&buffer[..count]);
        }
        if received != metadata.len() {
            return Err(incomplete_capture(
                &relative,
                "source changed during capture",
            ));
        }
        remaining -= received;
    }
    Ok(format_sha256_prefixed(&hasher.finalize()))
}

pub(crate) fn check_source_paths(
    root: &Path,
) -> Result<BTreeSet<PathBuf>, WorkflowBoardRequestError> {
    let mut paths = BTreeSet::new();
    if is_git_workspace(root) {
        let inventory = run_git(
            root,
            &[
                "ls-files",
                "--cached",
                "--others",
                "--exclude-standard",
                "-z",
                "--",
                ".",
            ],
            &[],
        )
        .map_err(|error| incomplete_capture(root, error))?;
        for entry in inventory
            .split(|&byte| byte == 0)
            .filter(|entry| !entry.is_empty())
        {
            let relative = std::str::from_utf8(entry)
                .map_err(|_| incomplete_capture(root, "source path is not UTF-8"))?;
            if !is_board_metadata_relpath(relative) {
                paths.insert(PathBuf::from(relative));
                require_capture_entry_budget(paths.len(), root)?;
            }
        }
    } else {
        if fs::symlink_metadata(root.join(".git")).is_ok() {
            return Err(incomplete_capture(
                root,
                "Git source inventory is unavailable",
            ));
        }
        collect_check_input_paths(root, &mut paths)?;
    }
    Ok(paths)
}

pub(super) fn require_capture_entry_budget(
    count: usize,
    path: &Path,
) -> Result<(), WorkflowBoardRequestError> {
    if count > MAX_CHECK_INPUT_ENTRIES {
        Err(incomplete_capture(
            path,
            "source entry budget exceeded (64000 entries)",
        ))
    } else {
        Ok(())
    }
}

pub(super) fn check_input_kind(
    root: &Path,
    relative: &Path,
) -> Result<CheckInputKind, WorkflowBoardRequestError> {
    let mut current = root.to_path_buf();
    for component in relative.components() {
        current.push(component);
        let metadata =
            fs::symlink_metadata(&current).map_err(|error| incomplete_capture(relative, error))?;
        if is_symlink_or_reparse_point(&metadata) {
            return Err(incomplete_capture(
                relative,
                "linked source inputs are unsupported",
            ));
        }
    }
    if current.is_file() {
        return Ok(CheckInputKind::File);
    }
    if current.is_dir() {
        let first = fs::read_dir(&current)
            .map_err(|error| incomplete_capture(relative, error))?
            .next()
            .transpose()
            .map_err(|error| incomplete_capture(relative, error))?;
        if first.is_none() {
            return Ok(CheckInputKind::EmptyDirectory);
        }
    }
    Err(incomplete_capture(
        relative,
        "nonempty submodules/directory inputs and nonregular source inputs are unsupported",
    ))
}

pub(super) fn collect_check_input_paths(
    root: &Path,
    paths: &mut BTreeSet<PathBuf>,
) -> Result<(), WorkflowBoardRequestError> {
    let mut pending = vec![root.to_path_buf()];
    let mut visited = 0;
    while let Some(directory) = pending.pop() {
        let directory_relative = directory.strip_prefix(root).unwrap_or(&directory);
        let entries = fs::read_dir(&directory)
            .map_err(|error| incomplete_capture(directory_relative, error))?;
        for entry in entries {
            let entry = entry.map_err(|error| incomplete_capture(directory_relative, error))?;
            let path = entry.path();
            let relative = path
                .strip_prefix(root)
                .map_err(|error| incomplete_capture(&path, error))?;
            let rel_str = relative
                .to_str()
                .ok_or_else(|| incomplete_capture(relative, "source path is not UTF-8"))?;
            if is_board_metadata_relpath(rel_str) {
                continue;
            }
            visited += 1;
            require_capture_entry_budget(visited, relative)?;
            let metadata =
                fs::symlink_metadata(&path).map_err(|error| incomplete_capture(relative, error))?;
            if metadata.is_dir() && !is_symlink_or_reparse_point(&metadata) {
                pending.push(path);
            } else {
                paths.insert(relative.to_path_buf());
            }
        }
    }
    Ok(())
}

pub(super) fn incomplete_capture(
    path: &Path,
    detail: impl std::fmt::Display,
) -> WorkflowBoardRequestError {
    WorkflowBoardRequestError::new(
        WorkflowBoardRequestErrorCode::InputCaptureIncomplete,
        format!(
            "Source input capture is incomplete at `{}`: {detail}. Resolve the input limitation before rerunning the check.",
            path.to_string_lossy().replace('\\', "/")
        ),
    )
}
