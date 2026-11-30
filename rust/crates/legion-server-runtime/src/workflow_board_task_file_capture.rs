use crate::workflow_board_fs::is_symlink_or_reparse_point;
use crate::workflow_board_journal::ensure_confined_deliverable_target;
use crate::workflow_board_types::internal;
use legion_contracts::workflow_board::WorkflowBoardRequestError;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use std::io::Read as _;
use std::path::Path;

const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TaskFileIdentity {
    pub(crate) digest: String,
    pub(crate) bytes: u64,
}

pub(crate) fn file_identity(
    root: &Path,
    relative: &str,
) -> Result<Option<TaskFileIdentity>, WorkflowBoardRequestError> {
    let path = ensure_confined_deliverable_target(root, &root.join(relative), false)?;
    let metadata = match std::fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(internal(error.to_string())),
    };
    if !metadata.is_file()
        || is_symlink_or_reparse_point(&metadata)
        || metadata.len() > MAX_FILE_BYTES
    {
        return Err(internal(format!(
            "Task evidence file `{relative}` must be a confined regular file at most 8 MiB"
        )));
    }
    let file = std::fs::File::open(path).map_err(|error| internal(error.to_string()))?;
    let mut reader = file.take(MAX_FILE_BYTES + 1);
    let mut digest = Sha256::new();
    let mut buffer = [0_u8; 16384];
    let mut bytes = 0;
    loop {
        let count = reader
            .read(&mut buffer)
            .map_err(|error| internal(error.to_string()))?;
        if count == 0 {
            break;
        }
        bytes += u64::try_from(count).map_err(|error| internal(error.to_string()))?;
        if bytes > MAX_FILE_BYTES {
            return Err(internal(
                "Task evidence file exceeded its 8 MiB capture limit",
            ));
        }
        digest.update(&buffer[..count]);
    }
    if bytes != metadata.len() {
        return Err(internal("Task evidence file changed during capture"));
    }
    Ok(Some(TaskFileIdentity {
        digest: format!("sha256:{}", hex::encode(digest.finalize())),
        bytes,
    }))
}
