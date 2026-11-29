use super::{FrozenOutputScope, ObservedOutputFile, digest};
use crate::workflow_board_component_assurance::factory;
use std::{collections::BTreeMap, path::Path};

const MAX_FILES: usize = 256;
const MAX_FILE_BYTES: u64 = 256 * 1024;
const MAX_TOTAL_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug)]
pub struct OutputSnapshot {
    pub(super) scope_digest: String,
    pub(super) checkout_digest: String,
    pub(super) files: BTreeMap<String, Option<ObservedOutputFile>>,
    pub(super) digest: String,
}
fn observe(
    root: &Path,
    scope: &FrozenOutputScope,
) -> Result<BTreeMap<String, Option<ObservedOutputFile>>, String> {
    let mut paths =
        crate::workflow_board_snapshot::check_source_paths(root).map_err(|error| error.message)?;
    paths.insert(scope.output_path.clone().into());
    if paths.len() > MAX_FILES {
        return Err("Output inventory exceeds the 256-entry bound".into());
    }
    let mut files = BTreeMap::new();
    let mut total = 0;
    for path in paths {
        let relative = path
            .to_str()
            .ok_or("Output inventory path is not UTF-8")?
            .replace('\\', "/");
        let metadata = std::fs::symlink_metadata(root.join(&path));
        if metadata
            .as_ref()
            .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
        {
            require_confined_missing(root, &path)?;
            files.insert(relative, None);
            continue;
        }
        metadata.map_err(|_| "Output inventory endpoint is unavailable")?;
        let file = factory::capture_regular_file(root, &relative, MAX_FILE_BYTES)?;
        total += file.bytes.len() as u64;
        if total > MAX_TOTAL_BYTES {
            return Err("Output inventory exceeds the 16 MiB byte bound".into());
        }
        files.insert(
            relative,
            Some(ObservedOutputFile {
                sha256: legion_workflows::sha256_prefixed(&file.bytes),
                mode: file.mode,
                bytes: file.bytes.len() as u64,
            }),
        );
    }
    Ok(files)
}
pub fn capture(root: &Path, scope: &FrozenOutputScope) -> Result<OutputSnapshot, String> {
    let root = factory::physical_root(root)?;
    let first = observe(&root, scope)?;
    if first != observe(&root, scope)? {
        return Err("Output inventory changed during capture".into());
    }
    Ok(OutputSnapshot {
        scope_digest: digest(scope)?,
        checkout_digest: legion_workflows::sha256_prefixed(
            crate::workflow_board_execute_admission::checkout_identity(
                root.to_str()
                    .ok_or("Physical checkout identity is not UTF-8")?,
            )
            .ok_or("Physical checkout unavailable")?
            .as_bytes(),
        ),
        digest: digest(&first)?,
        files: first,
    })
}

fn require_confined_missing(root: &Path, relative: &Path) -> Result<(), String> {
    let full = root.join(relative);
    for ancestor in full.ancestors().skip(1) {
        match std::fs::symlink_metadata(ancestor) {
            Ok(meta)
                if crate::workflow_board_fs::is_symlink_or_reparse_point(&meta)
                    || !meta.is_dir() =>
            {
                return Err("Missing output has a linked or non-directory ancestor".into());
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err("Missing output ancestor is unavailable".into()),
        }
        if ancestor == root {
            return Ok(());
        }
    }
    Err("Missing output confinement could not be verified".into())
}

impl OutputSnapshot {
    pub fn require_identical(&self, other: &Self) -> Result<(), String> {
        if self.digest != other.digest
            || self.scope_digest != other.scope_digest
            || self.checkout_digest != other.checkout_digest
        {
            return Err("Exact pre-spawn output inventory changed".into());
        }
        Ok(())
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
    pub fn checkout_digest(&self) -> &str {
        &self.checkout_digest
    }
}
