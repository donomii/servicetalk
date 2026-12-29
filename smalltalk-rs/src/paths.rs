//! Original path resolution for existing and not-yet-created local paths.
//! Follows symlinks before processing `..`; never creates filesystem entries.
use std::collections::VecDeque;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

pub fn resolve(path: &Path) -> io::Result<PathBuf> {
    if path.as_os_str().as_encoded_bytes().contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Path contains a NUL byte",
        ));
    }
    let path = if path.is_absolute() {
        path.to_owned()
    } else {
        std::env::current_dir()?.join(path)
    };
    let mut remaining: VecDeque<OsString> = path
        .components()
        .map(|part| part.as_os_str().to_owned())
        .collect();
    let mut resolved = PathBuf::new();
    let mut links = 0;
    while let Some(part) = remaining.pop_front() {
        match Path::new(&part).components().next().unwrap() {
            Component::Prefix(_) | Component::RootDir => resolved.push(part),
            Component::CurDir => {}
            Component::ParentDir => {
                resolved.pop();
            }
            Component::Normal(_) => {
                resolved.push(part);
                if let Ok(target) = fs::read_link(&resolved) {
                    links += 1;
                    if links > 40 {
                        return Err(io::Error::other("Path symlink limit exceeded"));
                    }
                    resolved.pop();
                    let parts: Vec<_> = target
                        .components()
                        .map(|part| part.as_os_str().to_owned())
                        .collect();
                    for part in parts.into_iter().rev() {
                        remaining.push_front(part);
                    }
                }
            }
        }
    }
    Ok(resolved)
}
