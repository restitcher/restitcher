//! Our own downloads, unpacked in memory: `.zip` for Windows, `.tar.gz` for the others.

use plugin_common::zip;
use std::path::{Component, Path, PathBuf};

/// Far more than a download holds.
const MOST: usize = 1 << 30;

#[derive(Debug)]
pub struct File {
    /// Without the folder that everything is in.
    pub path: PathBuf,
    pub is_program: bool,
    pub data: Vec<u8>,
}

pub fn unpack(data: &[u8]) -> Result<Vec<File>, String> {
    let files = if data.starts_with(b"PK") { from_zip(data)? } else { from_tar(&gunzip(data)?)? };
    let mut out = vec![];
    for (name, is_program, data) in files {
        let all = Path::new(&name);
        if !all.components().all(|c| matches!(c, Component::Normal(_))) || name.contains(['\\', ':']) {
            return Err(format!("{name} has no place in a download"));
        }
        let path: PathBuf = all.components().skip(1).collect();
        if path.as_os_str().is_empty() {
            return Err(format!("{name} isn't in a folder"));
        }
        out.push(File { path, is_program, data });
    }
    Ok(out)
}

type Entry = (String, bool, Vec<u8>);

fn from_zip(data: &[u8]) -> Result<Vec<Entry>, String> {
    let names = zip::names(data)?.into_iter().filter(|n| !n.ends_with('/'));
    names.map(|n| zip::entry(data, &n).map(|d| (n, false, d))).collect()
}

fn broken() -> String {
    "this download is not complete".into()
}

/// The end of the file has the sum and the size again; what we get was compared with the list's SHA-256 already.
fn gunzip(data: &[u8]) -> Result<Vec<u8>, String> {
    if !data.starts_with(&[0x1f, 0x8b, 8]) {
        return Err("this isn't a download of ours".into());
    }
    let flags = *data.get(3).ok_or_else(broken)?;
    let mut at = 10;
    if flags & 4 != 0 {
        at += 2 + usize::from(*data.get(at).ok_or_else(broken)?) + 256 * usize::from(*data.get(at + 1).ok_or_else(broken)?);
    }
    for text in [8, 16] {
        if flags & text != 0 {
            at += 1 + data.get(at..).and_then(|d| d.iter().position(|b| *b == 0)).ok_or_else(broken)?;
        }
    }
    if flags & 2 != 0 {
        at += 2;
    }
    miniz_oxide::inflate::decompress_to_vec_with_limit(data.get(at..).ok_or_else(broken)?, MOST).map_err(|e| e.to_string())
}

fn from_tar(tar: &[u8]) -> Result<Vec<Entry>, String> {
    let (mut out, mut at, mut long) = (vec![], 0, None);
    loop {
        let head = tar.get(at..at + 512).ok_or_else(broken)?;
        if head[0] == 0 {
            return Ok(out);
        }
        let text = |from: usize, n: usize| String::from_utf8_lossy(head[from..from + n].split(|b| *b == 0).next().unwrap_or_default()).into_owned();
        let number = |from: usize, n: usize| usize::from_str_radix(text(from, n).trim(), 8).map_err(|_| broken());
        let size = number(124, 12)?;
        let data = tar.get(at + 512..).and_then(|t| t.get(..size)).ok_or_else(broken)?;
        at += 512 + size.next_multiple_of(512);
        match head[156] {
            b'x' => long = path_in(data)?,
            b'g' | b'5' => long = None,
            b'0' | 0 => {
                let front = text(345, 155);
                let name = if front.is_empty() { text(0, 100) } else { format!("{front}/{}", text(0, 100)) };
                out.push((long.take().unwrap_or(name), number(100, 8)? & 0o111 != 0, data.to_vec()));
            }
            _ => return Err(format!("{} is neither a file nor a folder", text(0, 100))),
        }
    }
}

/// More about the next file, as lines of `LENGTH KEY=VALUE`: here only a name that was too long matters.
fn path_in(mut lines: &[u8]) -> Result<Option<String>, String> {
    let mut found = None;
    while !lines.is_empty() {
        let space = lines.iter().position(|b| *b == b' ').ok_or_else(broken)?;
        let n: usize = std::str::from_utf8(&lines[..space]).ok().and_then(|n| n.parse().ok()).filter(|n| *n > space + 1).ok_or_else(broken)?;
        let line = lines.get(space + 1..n - 1).ok_or_else(broken)?;
        if let Some(path) = line.strip_prefix(b"path=") {
            found = Some(String::from_utf8_lossy(path).into_owned());
        }
        lines = lines.get(n..).ok_or_else(broken)?;
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_gets_out_of_the_folder() {
        for bad in ["a/../../b", "/a/b", "a/..", "a", r"a\..\b", "C:/a/b"] {
            assert!(unpack(&zip::pack(bad, b"x")).is_err(), "{bad}");
        }
        let good = unpack(&zip::pack("top/in/file", b"x")).unwrap();
        assert_eq!(good[0].path, Path::new("in/file"));
    }

    /// As Python packs it, with a line about the exact time in front of every file.
    #[test]
    fn a_tar_like_the_ones_we_make() {
        let entry = |name: &str, kind: u8, mode: &str, data: &[u8]| {
            let mut head = vec![0; 512];
            let mut at = |from: usize, text: &str| head[from..from + text.len()].copy_from_slice(text.as_bytes());
            at(0, name);
            at(100, mode);
            at(124, &format!("{:011o}", data.len()));
            at(257, "ustar");
            head[156] = kind;
            let mut all = [head, data.to_vec()].concat();
            all.resize(all.len().next_multiple_of(512), 0);
            all
        };
        let long = "top/".to_string() + &"deep/".repeat(30) + "file";
        let line = format!("{} path={long}\n", long.len() + 10);
        let tar = [
            entry("top", b'5', "0000755", b""),
            entry("././@PaxHeader", b'x', "0000000", b"28 mtime=1766700000.1234567\n"),
            entry("top/program", b'0', "0000755", &[7; 700]),
            entry("././@PaxHeader", b'x', "0000000", line.as_bytes()),
            entry("cut off", b'0', "0000644", b"text"),
            vec![0; 1024],
        ];
        let packed = miniz_oxide::deflate::compress_to_vec(&tar.concat(), 6);
        let gz = [b"\x1f\x8b\x08\x08\0\0\0\0\0\0name.tar\0", packed.as_slice(), &[0; 8]].concat();
        let files = unpack(&gz).unwrap();
        let seen: Vec<_> = files.iter().map(|f| (f.path.to_str().unwrap().replace('\\', "/"), f.is_program, f.data.len())).collect();
        assert_eq!(seen, [("program".to_string(), true, 700), (long[4..].to_string(), false, 4)]);
        assert!(unpack(&gz[..gz.len() / 2]).is_err());
        let link = entry("top/link", b'2', "0000777", b"");
        assert!(from_tar(&link).is_err(), "there are none in our downloads");
    }

    #[test]
    fn rubbish_is_an_error_and_no_crash() {
        for data in [&b""[..], b"PK", b"\x1f\x8b\x08", b"\x1f\x8b\x08\xff\0\0\0\0\0\0", b"\x1f\x8b\x08\0\0\0\0\0\0\0abc", b"<html>"] {
            assert!(unpack(data).is_err());
        }
        let long = "deep/".repeat(40) + "file";
        let line = format!("{} path={long}\n", long.len() + 10);
        assert_eq!(line.len(), long.len() + 10);
        assert_eq!(path_in(line.as_bytes()).unwrap(), Some(long));
        assert!(path_in(b"99 path=a\n").is_err() && path_in(b"0 path=a\n").is_err());
    }
}
