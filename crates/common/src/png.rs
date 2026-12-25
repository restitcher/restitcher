//! A picture as a PNG file, as simple as the format allows.

use crate::zip::check;
use miniz_oxide::deflate::compress_to_vec_zlib;

/// `rgba` has four bytes for every point, row by row.
pub fn png(size: [usize; 2], rgba: &[u8]) -> Vec<u8> {
    let number = |n: usize| u32::try_from(n).expect("a picture is smaller than 4 GB").to_be_bytes();
    let mut rows = vec![];
    for row in rgba.chunks(size[0].max(1) * 4) {
        rows.push(0); // as it is, not as the difference to the row above
        rows.extend(row);
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let head = [&number(size[0]), &number(size[1]), [8, 6, 0, 0, 0].as_slice()].concat();
    for (name, data) in [(b"IHDR", head), (b"IDAT", compress_to_vec_zlib(&rows, 6)), (b"IEND", vec![])] {
        let part = [name.as_slice(), &data].concat();
        out.extend(number(data.len()));
        out.extend(&part);
        out.extend(check(&part).to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parts_of_a_picture() {
        let file = png([2, 1], &[255, 0, 0, 255, 0, 0, 0, 0]);
        assert_eq!(file[..16], *b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR");
        assert_eq!(file[16..29], [0, 0, 0, 2, 0, 0, 0, 1, 8, 6, 0, 0, 0]);
        let size = u32::from_be_bytes(file[33..37].try_into().unwrap()) as usize;
        assert_eq!(miniz_oxide::inflate::decompress_to_vec_zlib(&file[41..41 + size]).unwrap(), [0, 255, 0, 0, 255, 0, 0, 0, 0]);
        assert!(file.ends_with(b"\0\0\0\0IEND\xaeB`\x82"), "the number every PNG ends with");
    }
}
