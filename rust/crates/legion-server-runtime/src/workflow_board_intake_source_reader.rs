use crate::workflow_board_fs::is_symlink_or_reparse_point;
use legion_contracts::workflow_board::WorkflowBoardIntakeSourceUnavailableReason as Reason;
use legion_process_ffi::file_identity::{FileIdentity, directory_identity, file_identity};
use std::{
    fs::{self, File, Metadata, OpenOptions},
    io::{self, Read as _},
    path::{Path, PathBuf},
};
const MAX_BYTES: u64 = 1024 * 1024;
#[derive(PartialEq, Eq)]
pub(super) struct Root {
    registered: PathBuf,
    canonical: PathBuf,
    device: u64,
    file_id: [u8; 16],
}
pub(super) fn io_reason(error: &io::Error) -> Reason {
    if error.kind() == io::ErrorKind::PermissionDenied {
        Reason::PermissionDenied
    } else {
        Reason::IoUnavailable
    }
}
fn path_reason(error: &io::Error) -> Reason {
    if error.kind() == io::ErrorKind::NotFound {
        Reason::UnstablePath
    } else {
        io_reason(error)
    }
}
// No-follow opens keep link/FIFO replacement from turning bounded probes into followed or blocking reads.
fn open(path: &Path, directory: bool) -> Result<File, Reason> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        options.custom_flags(0x0020_0000 | if directory { 0x0200_0000 } else { 0 });
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags(0x20000 | 0x800);
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags(0x100 | 0x4);
    }
    #[cfg(not(windows))]
    let _ = directory;
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        return Err(Reason::IoUnavailable);
    }
    options.open(path).map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            Reason::UnstablePath
        } else {
            io_reason(&error)
        }
    })
}
impl Root {
    pub(super) fn capture(path: &Path) -> Result<Self, Reason> {
        let canonical = path.canonicalize().map_err(|error| io_reason(&error))?;
        let metadata = fs::symlink_metadata(&canonical).map_err(|error| io_reason(&error))?;
        if !metadata.is_dir() || is_symlink_or_reparse_point(&metadata) {
            return Err(Reason::IoUnavailable);
        }
        let handle = open(&canonical, true)?;
        let identity = directory_identity(&handle).map_err(|error| io_reason(&error))?;
        if !handle
            .metadata()
            .map_err(|error| io_reason(&error))?
            .is_dir()
        {
            return Err(Reason::UnstablePath);
        }
        Ok(Self {
            registered: path.into(),
            canonical,
            device: identity.device,
            file_id: identity.file_id,
        })
    }
    pub(super) fn unchanged(&self) -> bool {
        Self::capture(&self.registered).is_ok_and(|current| current == *self)
    }
}
fn regular(metadata: &Metadata) -> Result<(), Reason> {
    if is_symlink_or_reparse_point(metadata) {
        Err(Reason::LinkedPath)
    } else if !metadata.is_file() {
        Err(Reason::NotRegularFile)
    } else if metadata.len() > MAX_BYTES {
        Err(Reason::TooLarge)
    } else {
        Ok(())
    }
}
fn same(metadata: &Metadata, before: &Metadata) -> Result<bool, Reason> {
    Ok(metadata.len() == before.len()
        && metadata.modified().map_err(|error| io_reason(&error))?
            == before.modified().map_err(|error| io_reason(&error))?)
}
fn stable(
    root: &Root,
    path: &Path,
    handle: &File,
    identity: &FileIdentity,
    before: &Metadata,
    bytes: u64,
) -> Result<(), Reason> {
    let after = fs::symlink_metadata(path).map_err(|error| path_reason(&error))?;
    regular(&after)?;
    let current = open(path, false)?;
    let current_metadata = current.metadata().map_err(|error| io_reason(&error))?;
    regular(&current_metadata)?;
    let settled = handle.metadata().map_err(|error| io_reason(&error))?;
    if !root.unchanged()
        || bytes != before.len()
        || !same(&after, before)?
        || !same(&current_metadata, before)?
        || !same(&settled, before)?
        || file_identity(&current).map_err(|error| io_reason(&error))? != *identity
        || file_identity(handle).map_err(|error| io_reason(&error))? != *identity
        || path.canonicalize().map_err(|error| path_reason(&error))? != *path
    {
        return Err(Reason::UnstablePath);
    }
    Ok(())
}
pub(super) fn current(root: &Root, path: &str) -> Result<Option<String>, Reason> {
    read(root, path, || {})
}
fn read(root: &Root, path: &str, after_read: impl FnOnce()) -> Result<Option<String>, Reason> {
    let path = root.canonical.join(path);
    let before = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return if root.unchanged() {
                Ok(None)
            } else {
                Err(Reason::UnstablePath)
            };
        }
        Err(error) => return Err(io_reason(&error)),
    };
    regular(&before)?;
    if !root.unchanged() || path.canonicalize().map_err(|error| path_reason(&error))? != path {
        return Err(Reason::UnstablePath);
    }
    let mut handle = open(&path, false)?;
    let opened = handle.metadata().map_err(|error| io_reason(&error))?;
    regular(&opened)?;
    let identity = file_identity(&handle).map_err(|error| io_reason(&error))?;
    if !same(&opened, &before)? {
        return Err(Reason::UnstablePath);
    }
    let mut bytes = Vec::new();
    handle
        .by_ref()
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| io_reason(&error))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(Reason::TooLarge);
    }
    after_read();
    stable(root, &path, &handle, &identity, &before, bytes.len() as u64)?;
    Ok(Some(legion_workflows::sha256_prefixed(&bytes)))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn intake_capture_detects_exact_path_replacement_and_missing_root()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let directory = temp.path().join("root");
        fs::create_dir(&directory)?;
        let path = directory.join("README.md");
        fs::write(&path, b"same bytes")?;
        let root = Root::capture(&directory).map_err(|r| format!("root: {r:?}"))?;
        assert_eq!(current(&root, "AGENTS.md"), Ok(None));
        let regular = open(&path, false).map_err(|r| format!("file: {r:?}"))?;
        assert!(directory_identity(&regular).is_err());
        #[cfg(windows)]
        {
            let directory_handle =
                open(&directory, true).map_err(|r| format!("directory: {r:?}"))?;
            assert!(file_identity(&directory_handle).is_err());
        }
        drop(regular);
        assert_eq!(
            read(&root, "README.md", || {
                fs::remove_file(&path).expect("replace");
                fs::write(&path, b"same bytes").expect("replacement");
            }),
            Err(Reason::UnstablePath)
        );
        fs::rename(&directory, temp.path().join("old-root"))?;
        fs::create_dir(&directory)?;
        assert_eq!(current(&root, "AGENTS.md"), Err(Reason::UnstablePath));
        assert_eq!(
            io_reason(&io::Error::from(io::ErrorKind::PermissionDenied)),
            Reason::PermissionDenied
        );
        #[cfg(unix)]
        {
            let root = Root::capture(&directory).map_err(|r| format!("root: {r:?}"))?;
            std::os::unix::fs::symlink("missing", directory.join("AGENTS.md"))?;
            assert_eq!(current(&root, "AGENTS.md"), Err(Reason::LinkedPath));
        }
        Ok(())
    }
}
