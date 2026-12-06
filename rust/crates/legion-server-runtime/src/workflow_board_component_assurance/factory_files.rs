use super::DeclaredComponentFile;
use std::{
    fs,
    io::Read as _,
    path::{Component, Path, PathBuf},
};
pub(super) fn root(path: &Path) -> Result<PathBuf, String> {
    if !path.is_absolute() {
        return Err("Explicit physical workspace required".into());
    }
    no_links(path)?;
    path.canonicalize()
        .map_err(|_| "Workspace unavailable".into())
}
fn relative(path: &str) -> Result<(), String> {
    if path.is_empty()
        || !path.is_ascii()
        || path.len() > 4096
        || path.contains(['\\', ':', '~'])
        || path.bytes().any(|byte| byte.is_ascii_control())
        || Path::new(path)
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
        || path
            .split('/')
            .any(|part| part.is_empty() || part.ends_with(['.', ' ']))
    {
        return Err("Confined exact relative file path required".into());
    }
    Ok(())
}
pub(super) fn product_path(path: &str) -> Result<(), String> {
    relative(path)?;
    if !(path == "package.json"
        || ["src/", "data/", "config/", "test/", "fixtures/"]
            .iter()
            .any(|prefix| path.starts_with(prefix)))
        || path.split('/').any(|part| {
            let part = part.to_ascii_lowercase();
            part.starts_with('.')
                || part.contains("credential")
                || part.contains("secret")
                || Path::new(&part).extension().is_some_and(|extension| {
                    extension.eq_ignore_ascii_case("pem") || extension.eq_ignore_ascii_case("key")
                })
        })
    {
        return Err("Declared product path is outside the bounded noncredential scope".into());
    }
    Ok(())
}
fn no_links(path: &Path) -> Result<fs::Metadata, String> {
    for ancestor in path.ancestors() {
        let meta =
            fs::symlink_metadata(ancestor).map_err(|_| "Declared file endpoint unavailable")?;
        if crate::workflow_board_fs::is_symlink_or_reparse_point(&meta) {
            return Err("Linked file endpoints are unsupported".into());
        }
    }
    fs::symlink_metadata(path).map_err(|_| "File unavailable".into())
}
fn mode(meta: &fs::Metadata) -> String {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        format!("native:{:o}", meta.permissions().mode() & 0o7777)
    }
    #[cfg(not(unix))]
    {
        if meta.permissions().readonly() {
            "native:444"
        } else {
            "native:666"
        }
        .into()
    }
}
pub(super) fn read(root: &Path, path: &str, cap: u64) -> Result<DeclaredComponentFile, String> {
    relative(path)?;
    let full = root.join(path);
    let before = no_links(&full)?;
    if !before.is_file()
        || before.len() > cap
        || !full
            .canonicalize()
            .map_err(|_| "File identity unavailable")?
            .starts_with(root)
    {
        return Err("Bounded confined regular file required".into());
    }
    let mut handle = fs::File::open(&full).map_err(|_| "Cannot open declared file")?;
    let identity = legion_process_ffi::file_identity::file_identity(&handle)
        .map_err(|_| "Opened file identity unavailable")?;
    if identity.links != 1 {
        return Err("Hard-linked input files are unsupported".into());
    }
    let opened = handle.metadata().map_err(|_| "Opened file unavailable")?;
    let mut bytes = vec![];
    std::io::Read::by_ref(&mut handle)
        .take(cap + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot capture declared file")?;
    let after = no_links(&full)?;
    let current_handle = fs::File::open(&full).map_err(|_| "Current declared file unavailable")?;
    let current_identity = legion_process_ffi::file_identity::file_identity(&current_handle)
        .map_err(|_| "Current file identity unavailable")?;
    let settled_identity = legion_process_ffi::file_identity::file_identity(&handle)
        .map_err(|_| "Settled opened file identity unavailable")?;
    no_links(&full)?;
    let modified = before
        .modified()
        .map_err(|_| "File modification identity unavailable")?;
    if identity != current_identity
        || identity != settled_identity
        || !opened.is_file()
        || !after.is_file()
        || bytes.len() as u64 != before.len()
        || opened.len() != before.len()
        || after.len() != before.len()
        || opened
            .modified()
            .map_err(|_| "Opened identity unavailable")?
            != modified
        || after
            .modified()
            .map_err(|_| "Current identity unavailable")?
            != modified
        || mode(&before) != mode(&opened)
        || mode(&before) != mode(&after)
    {
        return Err("Declared file changed during capture".into());
    }
    Ok(DeclaredComponentFile {
        path: path.into(),
        mode: mode(&before),
        bytes,
    })
}
