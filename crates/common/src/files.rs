//! The files a plugin reads and writes. A web page has no disk; there, `keep_in_memory` keeps them here instead, and a plugin doesn't notice.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::{Error, ErrorKind, Result};
use std::path::{Path, PathBuf};

type Memory = BTreeMap<PathBuf, Vec<u8>>;
thread_local! {
    static MEMORY: RefCell<Option<Memory>> = const { RefCell::new(None) };
}

/// From now on, in this thread. What was kept before is forgotten.
pub fn keep_in_memory() {
    MEMORY.set(Some(Memory::new()));
}

/// Everything that is kept, with its name.
pub fn take() -> Vec<(PathBuf, Vec<u8>)> {
    memory(std::mem::take).into_iter().flatten().collect()
}

fn memory<T>(look: impl FnOnce(&mut Memory) -> T) -> Option<T> {
    MEMORY.with_borrow_mut(|m| m.as_mut().map(look))
}

pub fn read(file: &Path) -> Result<Vec<u8>> {
    let kept = memory(|m| m.get(file).cloned().ok_or_else(|| Error::new(ErrorKind::NotFound, "this file is not there")));
    kept.unwrap_or_else(|| std::fs::read(file))
}

pub fn write(file: &Path, data: impl AsRef<[u8]>) -> Result<()> {
    match memory(|m| m.insert(file.into(), data.as_ref().to_vec())) {
        Some(_) => Ok(()),
        None => std::fs::write(file, data),
    }
}

pub fn exists(path: &Path) -> bool {
    memory(|m| m.keys().any(|f| f.starts_with(path))).unwrap_or_else(|| path.exists())
}

/// How many bytes it has, if it is a file.
pub fn size(file: &Path) -> Option<u64> {
    let kept = memory(|m| m.get(file).map(|d| d.len() as u64));
    kept.unwrap_or_else(|| std::fs::metadata(file).ok().filter(|m| m.is_file()).map(|m| m.len()))
}

/// What is in a folder, in no particular order.
pub fn list(folder: &Path) -> Vec<PathBuf> {
    let kept = memory(|m| m.keys().filter(|f| f.parent() == Some(folder)).cloned().collect());
    kept.unwrap_or_else(|| std::fs::read_dir(folder).into_iter().flatten().flatten().map(|f| f.path()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_in_memory_are_like_files_on_the_disk() {
        let same = |home: &Path| {
            let file = home.join("one.svg");
            assert!(!exists(&file) && size(&file).is_none() && read(&file).is_err());
            write(&file, "ab").unwrap();
            write(&home.join("two.svg"), "c").unwrap();
            write(&file, "abc").unwrap();
            assert_eq!((read(&file).unwrap(), size(&file)), (b"abc".to_vec(), Some(3)));
            assert!(exists(home) && size(home).is_none());
            let mut all = list(home);
            all.sort();
            assert_eq!(all, [file, home.join("two.svg")]);
            assert!(list(&home.join("ltr")).is_empty());
        };
        let d = tempfile::tempdir().unwrap();
        same(d.path());
        keep_in_memory();
        assert!(!exists(d.path()), "what is on the disk isn't seen from here");
        same(d.path());
        same(Path::new("font"));
        assert_eq!(take().len(), 4);
        assert!(!exists(Path::new("font")));
    }
}
