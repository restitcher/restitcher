//! Sews a design and writes it as a DST file, to look at it or to compare it: `restitcher read FILE | cargo run --example dst OUT.dst`
use embroidery_sew::{sew, How};
use std::io::Read;

fn main() {
    let mut text = String::new();
    std::io::stdin().read_to_string(&mut text).expect("a document on stdin");
    let doc = embroidery_intent::parse(&text).expect("a document");
    let out = std::env::args().nth(1).expect("the name of the new file");
    let sewn = sew(&doc);
    let mut code: Vec<u8> = vec![];
    let mut at = [0i32; 2];
    let mut put = |by: [i32; 2], kind: u8| {
        let mut t = [0u8, 0, kind | 3];
        for (axis, mut v) in [by[0], by[1]].into_iter().enumerate() {
            // Balanced ternary, largest first: byte, bit for plus, bit for minus.
            let bits = [[(2, 2, 3), (1, 2, 3), (0, 2, 3), (1, 0, 1), (0, 0, 1)], [(2, 5, 4), (1, 5, 4), (0, 5, 4), (1, 7, 6), (0, 7, 6)]][axis];
            for ((byte, plus, minus), size) in bits.into_iter().zip([81, 27, 9, 3, 1]) {
                let rest = (size - 1) / 2;
                if v > rest {
                    t[byte] |= 1 << plus;
                    v -= size;
                } else if v < -rest {
                    t[byte] |= 1 << minus;
                    v += size;
                }
            }
        }
        code.extend(t);
    };
    let mut before: Option<&embroidery_sew::Part> = None;
    for part in &sewn.parts {
        if before.is_some_and(|b| b.stop || b.object.thread != part.object.thread) {
            put([0, 0], 0xc0);
        }
        before = Some(part);
        for n in &part.needles {
            let to = [(n.at[0] * 10.0).round() as i32, (-n.at[1] * 10.0).round() as i32];
            let long = (to[0] - at[0]).abs().max((to[1] - at[1]).abs());
            let mut steps = ((long + 120) / 121).max(1);
            if n.how == How::Cut {
                // More jumps than the distance needs mean that the thread is cut.
                steps = (f64::from(to[0] - at[0]).hypot(f64::from(to[1] - at[1])) / 121.0).ceil().max(3.0) as i32 + 1;
            }
            for k in 1..=steps {
                let next = [0, 1].map(|i| at[i] + (to[i] - at[i]) / (steps - k + 1));
                put([next[0] - at[0], next[1] - at[1]], if n.how == How::Sew { 0 } else { 0x80 });
                at = next;
            }
            if n.how != How::Sew {
                put([0, 0], 0);
            }
        }
    }
    code.extend([0, 0, 0xf3]);
    let mut file = format!("LA:{:<16}\r", "sewn").into_bytes();
    file.resize(512, b' ');
    file.extend(code);
    std::fs::write(out, file).expect("the file can be written");
    for w in &sewn.warnings {
        eprintln!("{:?} {}: {}", w.severity, w.object.as_deref().unwrap_or(""), w.message);
    }
}
