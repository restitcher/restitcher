//! As much of the zip format as designs and fonts need.

use miniz_oxide::{deflate::compress_to_vec, inflate::decompress_to_vec_with_limit};

/// Far more than any design, so a broken or malicious file can't fill the memory.
const MOST: usize = 1 << 30;

fn number(b: &[u8], at: usize, size: usize) -> Option<usize> {
    Some(b.get(at..at.checked_add(size)?)?.iter().rev().fold(0, |n, &x| n << 8 | usize::from(x)))
}

/// Where each file in the zip starts in the list at its end, and its name.
fn list(zip: &[u8]) -> Result<Vec<(usize, &[u8])>, String> {
    // The list is at the end; a comment of up to 64 KB may follow it.
    let end = (0..zip.len().saturating_sub(21)).rev().take(1 << 16).find(|&i| zip[i..].starts_with(b"PK\x05\x06")).ok_or_else(broken)?;
    let count = number(zip, end + 10, 2).ok_or_else(broken)?;
    let mut at = number(zip, end + 16, 4).ok_or_else(broken)?;
    let mut all = vec![];
    for _ in 0..count {
        let field = |o| number(zip, at + o, 2).ok_or_else(broken);
        let (long, more, note) = (field(28)?, field(30)?, field(32)?);
        all.push((at, zip.get(at + 46..at + 46 + long).ok_or_else(broken)?));
        at += 46 + long + more + note;
    }
    Ok(all)
}

fn broken() -> String {
    "this is not a complete zip file".into()
}

pub fn names(zip: &[u8]) -> Result<Vec<String>, String> {
    let mut all: Vec<String> = list(zip)?.into_iter().map(|e| String::from_utf8_lossy(e.1).into_owned()).collect();
    all.sort();
    Ok(all)
}

pub fn entry(zip: &[u8], name: &str) -> Result<Vec<u8>, String> {
    let at = list(zip)?.into_iter().find(|e| e.1 == name.as_bytes()).ok_or_else(|| format!("there is no {name} in this file"))?.0;
    let field = |o, n| number(zip, at + o, n).ok_or_else(broken);
    let (how, packed, full, start) = (field(10, 2)?, field(20, 4)?, field(24, 4)?, field(42, 4)?);
    let skip = |o| number(zip, start + o, 2).ok_or_else(broken);
    let from = start + 30 + skip(26)? + skip(28)?;
    let data = zip.get(from..from + packed).ok_or_else(broken)?;
    match how {
        0 => Ok(data.to_vec()),
        8 => decompress_to_vec_with_limit(data, full.min(MOST)).map_err(|e| format!("{name}: {e}")),
        _ => Err(format!("{name} is packed in a way this plugin can't read")),
    }
}

/// CRC-32.
pub(crate) fn check(data: &[u8]) -> u32 {
    !data.iter().fold(!0, |sum, &b| (0..8).fold(sum ^ u32::from(b), |s, _| if s & 1 == 1 { s >> 1 ^ 0xEDB8_8320 } else { s >> 1 }))
}

pub fn pack(name: &str, data: &[u8]) -> Vec<u8> {
    pack_all(&[(name.to_string(), data.to_vec())])
}

pub fn pack_all(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let size = |n: usize| u32::try_from(n).expect("a design or font is smaller than 4 GB").to_le_bytes();
    let count = u16::try_from(files.len()).expect("a font has fewer than 65536 letters").to_le_bytes();
    let (mut out, mut list) = (vec![], vec![]);
    for (name, data) in files {
        let packed = compress_to_vec(data, 6);
        // Version, flags, method 8, 1980-01-01: the same design always gives the same file.
        let mut head = vec![20, 0, 0, 0, 8, 0, 0, 0, 0x21, 0];
        head.extend(check(data).to_le_bytes());
        head.extend(size(packed.len()));
        head.extend(size(data.len()));
        head.extend(&size(name.len())[..2]);
        head.extend([0, 0]);
        list.extend([b"PK\x01\x02\x14\x00", head.as_slice(), &[0; 10], &size(out.len()), name.as_bytes()].concat());
        out.extend([b"PK\x03\x04", head.as_slice(), name.as_bytes(), &packed].concat());
    }
    let start = out.len();
    out.extend(&list);
    out.extend([b"PK\x05\x06\0\0\0\0".as_slice(), &count, &count, &size(list.len()), &size(start), &[0, 0]].concat());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_packed_comes_out_again() {
        let text = b"{\"a\": 1}".repeat(500);
        let zip = pack("document.json", &text);
        assert!(zip.len() < text.len() / 2);
        assert_eq!(entry(&zip, "document.json").unwrap(), text);
        assert_eq!(check(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn several_files() {
        let files = [("b/2.json".to_string(), vec![2; 90]), ("a.json".to_string(), vec![]), ("b/1.json".to_string(), vec![1, 2])];
        let zip = pack_all(&files);
        assert_eq!(names(&zip).unwrap(), ["a.json", "b/1.json", "b/2.json"]);
        for (name, data) in files {
            assert_eq!(entry(&zip, &name).unwrap(), data);
        }
    }

    #[test]
    fn broken_files_are_refused() {
        let zip = pack("document.json", b"{}");
        assert!(entry(&zip, "other.json").unwrap_err().contains("no other.json"));
        for n in 0..zip.len() {
            assert!(entry(&zip[..n], "document.json").is_err());
        }
        let mut lies = zip.clone();
        let list = zip.len() - 22 - 46 - 13;
        lies[list + 24] = 1; // it says it holds one byte
        assert!(entry(&lies, "document.json").is_err());
    }
}
