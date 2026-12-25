use sha1::Sha1;
use sha2::{Digest as _, Sha256};
use std::{
    fs,
    io::{self, Read as _},
    path::{Component, Path},
};

/// Requires every tree entry to be a confined regular file with the tree's mode. Returns the
/// `(path, blob)` entries whose bytes on disk are not the blob itself; the caller must account for
/// each of them.
pub(crate) fn tree_entries_with_other_bytes<'a>(
    root: &Path,
    tree: &'a str,
) -> io::Result<Vec<(&'a str, &'a str)>> {
    let mut differing = Vec::new();
    let mut remaining = 768_u64 * 1024 * 1024;
    let mut count = 0;
    for entry in tree.split('\0').filter(|entry| !entry.is_empty()) {
        count += 1;
        if count > 64000 {
            return Err(unavailable());
        }
        let (meta, relative) = entry.split_once('\t').ok_or_else(unavailable)?;
        let mut fields = meta.split(' ');
        let mode = fields.next().ok_or_else(unavailable)?;
        let kind = fields.next().ok_or_else(unavailable)?;
        let oid = fields.next().ok_or_else(unavailable)?;
        if fields.next().is_some()
            || kind != "blob"
            || !matches!(mode, "100644" | "100755")
            || !matches!(oid.len(), 40 | 64)
        {
            return Err(unavailable());
        }
        let path = Path::new(relative);
        if path.as_os_str().is_empty()
            || !path
                .components()
                .all(|part| matches!(part, Component::Normal(_)))
        {
            return Err(unavailable());
        }
        let mut confined = root.to_path_buf();
        for part in path.components() {
            confined.push(part);
            let metadata = fs::symlink_metadata(&confined)?;
            if crate::workflow_board_fs::is_symlink_or_reparse_point(&metadata) {
                return Err(unavailable());
            }
        }
        if !fs::symlink_metadata(&confined)?.is_file() {
            return Err(unavailable());
        }
        let mut file = fs::File::open(&confined)?;
        let before = file.metadata()?;
        if !before.is_file() || before.len() > remaining {
            return Err(unavailable());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            if (before.permissions().mode() & 0o111 != 0) != (mode == "100755") {
                return Err(unavailable());
            }
        }
        let mut sha1 = Sha1::new();
        let mut sha256 = Sha256::new();
        let header = format!("blob {}\0", before.len());
        sha1.update(header.as_bytes());
        sha256.update(header.as_bytes());
        let mut bytes = 0_u64;
        let mut buffer = [0; 16384];
        loop {
            let read = file.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            bytes += read as u64;
            if bytes > before.len() {
                return Err(unavailable());
            }
            sha1.update(&buffer[..read]);
            sha256.update(&buffer[..read]);
        }
        if bytes != before.len() || file.metadata()?.modified()? != before.modified()? {
            return Err(unavailable());
        }
        remaining -= bytes;
        let actual = if oid.len() == 40 {
            format!("{:x}", sha1.finalize())
        } else {
            format!("{:x}", sha256.finalize())
        };
        if actual != oid {
            differing.push((relative, oid));
        }
    }
    Ok(differing)
}
fn unavailable() -> io::Error {
    io::Error::other(
        "Candidate tree and physical source capture differ or exceed their supported bounds",
    )
}
