//! Identity of an already opened file, without reopening a caller-controlled path.
use std::{fs::File, io};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileIdentity {
    pub device: u64,
    pub file_id: [u8; 16],
    pub links: u64,
}

#[cfg(unix)]
pub fn file_identity(file: &File) -> io::Result<FileIdentity> {
    use std::os::unix::fs::MetadataExt as _;
    let metadata = file.metadata()?;
    let mut file_id = [0; 16];
    file_id[..8].copy_from_slice(&metadata.ino().to_le_bytes());
    Ok(FileIdentity {
        device: metadata.dev(),
        file_id,
        links: metadata.nlink(),
    })
}

#[cfg(windows)]
pub fn file_identity(file: &File) -> io::Result<FileIdentity> {
    windows_identity(file, false)
}
#[cfg(windows)]
pub fn directory_identity(file: &File) -> io::Result<FileIdentity> {
    windows_identity(file, true)
}
#[cfg(unix)]
pub fn directory_identity(file: &File) -> io::Result<FileIdentity> {
    if !file.metadata()?.is_dir() {
        return Err(io::Error::other("Stable directory identity unavailable"));
    }
    file_identity(file)
}
#[cfg(windows)]
fn windows_identity(file: &File, directory: bool) -> io::Result<FileIdentity> {
    use std::{ffi::c_void, os::windows::io::AsRawHandle as _};
    #[repr(C)]
    #[derive(Default)]
    struct IdInfo {
        volume: u64,
        id: [u8; 16],
    }
    #[repr(C)]
    #[derive(Default)]
    struct StandardInfo {
        allocation: i64,
        length: i64,
        links: u32,
        delete_pending: u8,
        directory: u8,
    }
    // SAFETY: The system ABI and parameter widths match the Win32 handle query declaration.
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileInformationByHandleEx(
            handle: *mut c_void,
            class: i32,
            info: *mut c_void,
            bytes: u32,
        ) -> i32;
    }
    let mut id = IdInfo::default();
    let mut standard = StandardInfo::default();
    // SAFETY: Both buffers have the documented Win32 layouts and the borrowed handle remains open.
    let valid = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            18,
            (&raw mut id).cast(),
            u32::try_from(size_of::<IdInfo>()).expect("fixed native layout"),
        ) != 0
            && GetFileInformationByHandleEx(
                file.as_raw_handle(),
                1,
                (&raw mut standard).cast(),
                u32::try_from(size_of::<StandardInfo>()).expect("fixed native layout"),
            ) != 0
    };
    if !valid {
        return Err(io::Error::last_os_error());
    }
    if (standard.directory != 0) != directory
        || standard.delete_pending != 0
        || standard.links == 0
        || id.id == [0; 16]
    {
        return Err(io::Error::other(
            "Stable requested file identity unavailable",
        ));
    }
    Ok(FileIdentity {
        device: id.volume,
        file_id: id.id,
        links: u64::from(standard.links),
    })
}

#[cfg(not(any(windows, unix)))]
pub fn file_identity(_: &File) -> io::Result<FileIdentity> {
    Err(io::Error::other("Native file identity is unsupported"))
}

#[cfg(not(any(windows, unix)))]
pub fn directory_identity(_: &File) -> io::Result<FileIdentity> {
    Err(io::Error::other("Native directory identity is unsupported"))
}
