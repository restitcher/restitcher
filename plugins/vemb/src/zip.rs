//! As much of the zip format as one file inside needs.

use miniz_oxide::{deflate::compress_to_vec, inflate::decompress_to_vec_with_limit};

/// Far more than any design, so a broken or malicious file can't fill the memory.
const MOST: usize = 1 << 30;

fn number(b: &[u8], at: usize, size: usize) -> Option<usize> {
    Some(b.get(at..at.checked_add(size)?)?.iter().rev().fold(0, |n, &x| n << 8 | usize::from(x)))
}

pub fn entry(zip: &[u8], name: &str) -> Result<Vec<u8>, String> {
    let broken = || "this is not a complete zip file".to_string();
    // The list of files is at the end; a comment of up to 64 KB may follow it.
    let end = (0..zip.len().saturating_sub(21)).rev().take(1 << 16).find(|&i| zip[i..].starts_with(b"PK\x05\x06")).ok_or_else(broken)?;
    let count = number(zip, end + 10, 2).ok_or_else(broken)?;
    let mut at = number(zip, end + 16, 4).ok_or_else(broken)?;
    for _ in 0..count {
        let field = |o, n| number(zip, at + o, n).ok_or_else(broken);
        let (how, packed, full) = (field(10, 2)?, field(20, 4)?, field(24, 4)?);
        let (long, more, note, start) = (field(28, 2)?, field(30, 2)?, field(32, 2)?, field(42, 4)?);
        if zip.get(at + 46..at + 46 + long) == Some(name.as_bytes()) {
            let skip = |o| number(zip, start + o, 2).ok_or_else(broken);
            let from = start + 30 + skip(26)? + skip(28)?;
            let data = zip.get(from..from + packed).ok_or_else(broken)?;
            return match how {
                0 => Ok(data.to_vec()),
                8 => decompress_to_vec_with_limit(data, full.min(MOST)).map_err(|e| format!("{name}: {e}")),
                _ => Err(format!("{name} is packed in a way this plugin can't read")),
            };
        }
        at += 46 + long + more + note;
    }
    Err(format!("there is no {name} in this file"))
}

fn check(data: &[u8]) -> u32 {
    !data.iter().fold(!0, |sum, &b| (0..8).fold(sum ^ u32::from(b), |s, _| if s & 1 == 1 { s >> 1 ^ 0xEDB8_8320 } else { s >> 1 }))
}

pub fn pack(name: &str, data: &[u8]) -> Vec<u8> {
    let packed = compress_to_vec(data, 6);
    let size = |n: usize| u32::try_from(n).expect("a design is smaller than 4 GB").to_le_bytes();
    // Version, flags, method 8, 1980-01-01: the same design always gives the same file.
    let mut head = vec![20, 0, 0, 0, 8, 0, 0, 0, 0x21, 0];
    head.extend(check(data).to_le_bytes());
    head.extend(size(packed.len()));
    head.extend(size(data.len()));
    head.extend(&size(name.len())[..2]);
    head.extend([0, 0]);
    let mut out = [b"PK\x03\x04", head.as_slice(), name.as_bytes(), &packed].concat();
    let list = out.len();
    out.extend([b"PK\x01\x02\x14\x00", head.as_slice(), &[0; 14], name.as_bytes()].concat());
    let long = out.len() - list;
    out.extend([b"PK\x05\x06\0\0\0\0\x01\0\x01\0".as_slice(), &size(long), &size(list), &[0, 0]].concat());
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
