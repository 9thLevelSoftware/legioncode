use super::{ExpectedComponentHost, NativeGuard, SETTINGS_SHA256, TrustedComponentAssets, codec};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub(super) fn validate_identity(identity: &ExpectedComponentHost) -> Result<(), String> {
    if ![
        "x86_64-pc-windows-msvc",
        "x86_64-unknown-linux-gnu",
        "aarch64-unknown-linux-gnu",
        "x86_64-unknown-linux-musl",
        "aarch64-unknown-linux-musl",
        "x86_64-apple-darwin",
        "aarch64-apple-darwin",
    ]
    .contains(&identity.target.as_str())
    {
        return Err("Unsupported component host target".into());
    }
    let arch = if cfg!(target_arch = "x86_64") {
        "x86_64"
    } else if cfg!(target_arch = "aarch64") {
        "aarch64"
    } else {
        return Err("Unsupported native host architecture".into());
    };
    let suffix = if cfg!(windows) {
        "pc-windows-msvc"
    } else if cfg!(target_os = "linux") {
        "unknown-linux-"
    } else if cfg!(target_os = "macos") {
        "apple-darwin"
    } else {
        return Err("Unsupported native host platform".into());
    };
    let target = identity
        .target
        .strip_prefix(&format!("{arch}-"))
        .ok_or("Expected host target architecture mismatch")?;
    let target_valid = if cfg!(target_os = "linux") {
        matches!(target, "unknown-linux-gnu" | "unknown-linux-musl")
    } else {
        target == suffix
    };
    if !target_valid
        || !codec::sha(&identity.host_sha256)
        || !(1..=64 * 1024 * 1024).contains(&identity.host_bytes)
        || identity.abi != "legion-validator/v1"
        || identity.settings_digest != SETTINGS_SHA256
        || !identity.guard_verified
        || identity.version.is_empty()
        || identity.version.len() > 128
        || identity.guard
            != if cfg!(windows) {
                NativeGuard::WindowsJobCommitted
            } else {
                NativeGuard::UnixAddressSpace
            }
    {
        return Err("Expected trusted host identity/settings/platform is unsupported".into());
    }
    Ok(())
}

fn metadata(path: &Path) -> Result<fs::Metadata, String> {
    for ancestor in path.ancestors() {
        let meta = fs::symlink_metadata(ancestor)
            .map_err(|_| "Configured component asset is unavailable")?;
        if crate::workflow_board_fs::is_symlink_or_reparse_point(&meta) {
            return Err("Linked component asset paths are unavailable".into());
        }
    }
    let meta =
        fs::symlink_metadata(path).map_err(|_| "Configured component asset is unavailable")?;
    if !meta.is_file() {
        return Err("Configured component asset is not a regular file".into());
    }
    Ok(meta)
}
pub(super) fn read_asset(
    path: &Path,
    cap: u64,
    expected: &str,
    size: Option<u64>,
) -> Result<Vec<u8>, String> {
    if !path.is_absolute() || !codec::sha(expected) {
        return Err("An explicit absolute pinned asset path is required".into());
    }
    let before = metadata(path)?;
    if before.len() > cap || size.is_some_and(|size| size != before.len()) {
        return Err("Pinned component asset size mismatch".into());
    }
    let mut file = fs::File::open(path).map_err(|_| "Cannot open pinned component asset")?;
    let mut bytes = vec![];
    std::io::Read::by_ref(&mut file)
        .take(cap + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read pinned component asset")?;
    let opened = file
        .metadata()
        .map_err(|_| "Cannot inspect opened component asset")?;
    let after = metadata(path)?;
    let modified = before
        .modified()
        .map_err(|_| "Component asset modification identity unavailable")?;
    if bytes.len() as u64 != before.len()
        || opened.len() != before.len()
        || after.len() != before.len()
        || opened
            .modified()
            .map_err(|_| "Opened component asset identity unavailable")?
            != modified
        || after
            .modified()
            .map_err(|_| "Current component asset identity unavailable")?
            != modified
        || codec::hash(&bytes) != expected
    {
        return Err("Pinned component asset hash or read endpoint changed".into());
    }
    Ok(bytes)
}
pub(super) struct PrivateHost {
    pub path: PathBuf,
    pub directory: tempfile::TempDir,
}
pub(super) fn private_host(assets: &TrustedComponentAssets) -> Result<PrivateHost, String> {
    let bytes = read_asset(
        &assets.host_path,
        64 * 1024 * 1024,
        &assets.identity.host_sha256,
        Some(assets.identity.host_bytes),
    )?;
    let directory = tempfile::Builder::new()
        .prefix("legion-native-component-")
        .tempdir()
        .map_err(|_| "Cannot create private component host directory")?;
    let path = directory
        .path()
        .canonicalize()
        .map_err(|_| "Private component image directory unavailable")?
        .join(if cfg!(windows) {
            "legion-wasi-host.exe"
        } else {
            "legion-wasi-host"
        });
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&path)
        .map_err(|_| "Cannot create private component image")?;
    file.write_all(&bytes)
        .and_then(|()| file.sync_all())
        .map_err(|_| "Cannot copy private component image")?;
    drop(file);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o500))
            .map_err(|_| "Cannot restrict private component image")?;
    }
    Ok(PrivateHost { path, directory })
}
