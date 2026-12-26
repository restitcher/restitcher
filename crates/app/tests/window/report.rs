//! "Something look wrong?", against an inbox of our own on this computer that writes down everything that reaches it.

use super::*;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

const ASK: &str = "Something look wrong?";
const REVIEW: &str = "See what will be sent";

#[derive(Clone)]
struct Inbox {
    address: String,
    /// Every connection, with what came over it.
    got: Arc<Mutex<Vec<Vec<u8>>>>,
    /// The next answers; without one it takes the report.
    answers: Arc<Mutex<Vec<(u16, String)>>>,
}

fn inbox() -> Inbox {
    let door = TcpListener::bind("127.0.0.1:0").unwrap();
    let i = Inbox { address: format!("http://{}/report", door.local_addr().unwrap()), got: Default::default(), answers: Default::default() };
    let me = i.clone();
    std::thread::spawn(move || {
        for s in door.incoming().flatten() {
            me.got.lock().unwrap().push(vec![]);
            me.take(s);
        }
    });
    i
}

impl Inbox {
    fn take(&self, mut s: TcpStream) {
        let (mut all, mut part) = (vec![], [0; 65536]);
        loop {
            let n = s.read(&mut part).unwrap_or(0);
            all.extend(&part[..n]);
            let head = all.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4);
            let length = head.map(|h| {
                let text = String::from_utf8_lossy(&all[..h]).to_lowercase();
                h + text.lines().find_map(|l| l.strip_prefix("content-length: ")).expect("the size comes first").parse::<usize>().unwrap()
            });
            if n == 0 || length.is_some_and(|l| all.len() >= l) {
                break;
            }
        }
        *self.got.lock().unwrap().last_mut().unwrap() = all;
        let (status, text) = self.answers.lock().unwrap().pop().unwrap_or((201, "number ABC-234".into()));
        let _ = write!(s, "HTTP/1.1 {status} X\r\ncontent-type: text/plain\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{text}", text.len());
    }
    fn count(&self) -> usize {
        self.got.lock().unwrap().len()
    }
    /// The head of the request, then the text, the picture and the file.
    fn last(&self) -> (String, String, Vec<u8>, Vec<u8>) {
        let all = self.got.lock().unwrap().last().unwrap().clone();
        let at = all.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
        let line = at + all[at..].iter().position(|b| *b == b'\n').unwrap() + 1;
        let sizes: Vec<usize> = std::str::from_utf8(&all[at..line]).unwrap().trim().strip_prefix("restitcher-report 1 ").unwrap().split(' ').map(|n| n.parse().unwrap()).collect();
        let [t, p, f] = sizes[..] else { panic!("{sizes:?}") };
        assert_eq!(all.len(), line + t + p + f);
        let part = |from: usize, n: usize| all[line + from..line + from + n].to_vec();
        (String::from_utf8(all[..at].to_vec()).unwrap(), String::from_utf8(part(0, t)).unwrap(), part(t, p), part(t + p, f))
    }
}

/// A design named after a customer, opened by an app that has an inbox.
fn with_customer(address: &str, content: &[u8]) -> (Window, Hands, tempfile::TempDir) {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("Muller Bakery logo.svg");
    std::fs::write(&file, content).unwrap();
    let (mut w, hands) = window(Some(file));
    w.state_mut().inbox = address.into();
    (w, hands, d)
}
fn shapes() -> Vec<u8> {
    std::fs::read(sample("shapes.svg")).unwrap()
}
/// What the window says will be sent.
fn shown(w: &Window) -> String {
    labels(w).into_iter().find(|l| l.starts_with("Restitcher ")).unwrap_or_else(|| panic!("{:?}", labels(w)))
}
fn write(w: &mut Window, field: &str, text: &str) {
    w.get_by_label(field).focus();
    w.run_steps(3);
    w.get_by_label(field).type_text(text);
    w.run_steps(20);
}
fn missing(w: &Window, label: &str) -> bool {
    w.query_by_label(label).is_none()
}
const NOTE: &str = "What happened? You can leave this out";
const EMAIL: &str = "Email, if you want an answer";

#[test]
fn nothing_is_sent_before_send_and_then_exactly_what_was_shown() {
    let inbox = inbox();
    let (mut w, hands, d) = with_customer(&inbox.address, &shapes());
    until(&mut w, "Take it to");
    picture(&mut w, "r1-opened");
    press(&mut w, "Bold Bobbin");
    hands.lock().unwrap().0.push(d.path().join("Muller Bakery final.vemb"));
    press(&mut w, "Convert");
    until(&mut w, "Ready for Bold Bobbin");
    picture(&mut w, "r2-saved");
    press(&mut w, ASK);
    picture(&mut w, "r3-form");
    press(&mut w, REVIEW);
    assert!(w.query_by_label("Tap what's wrong, or write a few words.").is_some(), "an empty report helps nobody");
    picture(&mut w, "r3-form-empty");
    press(&mut w, "Gaps");
    press(&mut w, "Wrong colors");
    write(&mut w, NOTE, "The edge of the bread is open.\nSecond line with ä and ×.");
    write(&mut w, EMAIL, "someone@example.com");
    picture(&mut w, "r4-form-filled");
    press(&mut w, REVIEW);
    until(&mut w, "This will be sent");
    picture(&mut w, "r5-look");
    let text = shown(&w);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(inbox.count(), 0, "nothing goes out before Send, not even a look if anyone is there");

    press(&mut w, "Send");
    until(&mut w, "Sent, thank you");
    picture(&mut w, "r6-sent");
    assert!(w.query_by_label("Report ABC-234").is_some());
    assert_eq!(inbox.count(), 1);
    let (head, sent, png, file) = inbox.last();
    assert_eq!(sent, text, "word for word");
    let version = env!("CARGO_PKG_VERSION");
    for line in [
        &format!("Restitcher {version} on "),
        "Problem: Gaps, Wrong colors\n",
        "Email: someone@example.com\n",
        "From: Ink/Stitch (.svg)\nTo: Bold Bobbin (.vemb)\n",
        &format!("Ink/Stitch {version}"),
        "\nPicture of the design: ",
        "\nNote:\nThe edge of the bread is open.\nSecond line with ä and ×.",
    ] {
        assert!(sent.contains(line), "{line:?} is missing in {sent}");
    }
    assert!(png.starts_with(b"\x89PNG") && file.is_empty() && !sent.contains("Design file"));
    // nobody's name, and nothing about this computer
    let mut never = vec!["Muller".to_string(), "Bakery".into(), "final".into(), d.path().to_string_lossy().into_owned(), d.path().file_name().unwrap().to_string_lossy().into_owned()];
    never.extend(["HOME", "USERPROFILE"].iter().filter_map(|v| std::env::var(v).ok()));
    for name in never {
        assert!(!sent.contains(&name) && !head.contains(&name), "{name} in {head}{sent}");
    }
    let lines: Vec<String> = head.lines().skip(1).filter_map(|l| Some(l.split_once(':')?.0.to_lowercase())).collect();
    assert!(lines.iter().all(|l| ["host", "content-type", "content-length", "user-agent", "accept"].contains(&l.as_str())), "{head}");

    press(&mut w, "Done");
    until(&mut w, "Ready for Bold Bobbin");
    assert_eq!(inbox.count(), 1);
}

#[test]
fn the_design_file_and_the_picture_are_the_users_choice() {
    let inbox = inbox();
    let (mut w, _, _d) = with_customer(&inbox.address, &shapes());
    until(&mut w, "Take it to");
    press(&mut w, ASK);
    press(&mut w, "Wrong direction");
    w.get_by_label("Include this picture").scroll_to_me();
    w.run_steps(20);
    press(&mut w, "Include this picture");
    press(&mut w, "Include the design file");
    picture(&mut w, "r7-with-file");
    press(&mut w, REVIEW);
    let text = shown(&w);
    picture(&mut w, "r8-look-with-file");
    assert!(text.contains("\nDesign file: Muller Bakery logo.svg, "), "{text}");
    press(&mut w, "Send");
    until(&mut w, "Sent, thank you");
    let (_, sent, png, file) = inbox.last();
    assert_eq!(sent, text);
    assert!(png.is_empty() && !sent.contains("Picture"));
    assert_eq!(file, shapes());
    press(&mut w, "Done");
    until(&mut w, "Take it to"); // the design is still open
}

#[test]
fn when_it_fails_it_says_so_and_keeps_everything() {
    let inbox = inbox();
    let (mut w, _, d) = with_customer("http://127.0.0.1:1/report", b"<svg"); // nobody is there
    until(&mut w, "I can't open this one");
    picture(&mut w, "r9-trouble");
    press(&mut w, ASK);
    assert!(missing(&w, "Include this picture"), "there is none");
    press(&mut w, "Won't open");
    write(&mut w, NOTE, "It opened last week.");
    press(&mut w, REVIEW);
    let text = shown(&w);
    assert!(text.contains("I can't open this one. ") && !text.contains("uller") && !text.contains(&*d.path().to_string_lossy()), "{text}");
    press(&mut w, "Send");
    until(&mut w, "I can't reach the inbox. Are you online?");
    picture(&mut w, "ra-offline");
    assert_eq!(shown(&w), text);
    press(&mut w, "Back");
    assert_eq!(w.get_by_label(NOTE).value().as_deref(), Some("It opened last week."));
    press(&mut w, REVIEW);

    w.state_mut().inbox = inbox.address.clone();
    let page = "<html>Please log in to the hotel's internet. number ABC-234</html>";
    let down = "The inbox isn't working right now. Please try again later.";
    for (n, (status, answer, says)) in [
        (503, "paused", "Reports are paused right now. Please try again another day."),
        (429, "wait", "That was a lot at once. Please wait a minute and try again."),
        (429, "full", "The inbox is full for today. Please try again tomorrow."),
        (413, "too large", "This is too large for the inbox. Leave out the design file or the picture and try again."),
        (503, "not working", down),
        (429, page, down), // Cloudflare's own page when all of its free requests are used up
        (200, page, down),
        (201, page, down),
        (302, "", down),
    ]
    .into_iter()
    .enumerate()
    {
        inbox.answers.lock().unwrap().push((status, answer.into()));
        press(&mut w, if n == 0 { "Send" } else { "Try again" });
        until(&mut w, says);
        assert!(w.query_by_label("Open a GitHub issue").is_some(), "there is another way");
        assert_eq!(shown(&w), text);
        assert_eq!(inbox.count(), n + 1, "one press, one try");
        if answer == "paused" {
            picture(&mut w, "ra-paused");
        }
    }
    press(&mut w, "Try again");
    until(&mut w, "Sent, thank you");
    assert_eq!(inbox.last().1, text);
}

#[test]
fn a_design_that_is_too_large_stays_here() {
    let inbox = inbox();
    let mut large = b"<svg".to_vec();
    large.resize(5 * 1024 * 1024 + 1, b' ');
    let (mut w, _, _d) = with_customer(&inbox.address, &large);
    until(&mut w, "I can't open this one");
    press(&mut w, ASK);
    assert!(w.query_by_label("The design file can't come along: it is larger than 5 MB.").is_some());
    assert!(missing(&w, "Include the design file"));
    picture(&mut w, "rb-too-large");
}

#[test]
fn a_dropped_file_doesnt_throw_away_what_was_written() {
    let (mut w, _, _d) = with_customer("http://127.0.0.1:1/report", &shapes());
    until(&mut w, "Take it to");
    press(&mut w, ASK);
    write(&mut w, NOTE, "Half a senten");
    w.input_mut().hovered_files.push(Default::default());
    w.run_steps(3);
    assert!(missing(&w, "Let go!"));
    assert_eq!(w.get_by_label(NOTE).value().as_deref(), Some("Half a senten"));
}

/// The smallest window there is, and as much text as fits in the note.
#[test]
fn a_small_window_and_a_long_note() {
    let (mut w, _, _d) = with_customer("http://127.0.0.1:1/report", &shapes());
    w.set_size(vec2(440.0, 540.0));
    until(&mut w, "Take it to");
    picture(&mut w, "rc-small-opened");
    press(&mut w, ASK);
    picture(&mut w, "rd-small-form");
    let line = "The left edge has gaps where the satin meets the fill. ";
    for _ in 0..12 {
        write(&mut w, NOTE, line);
    }
    picture(&mut w, "re-small-long");
    assert!(w.get_by_label(NOTE).rect().max.y < 470.0, "the end, where someone writes, stays in view");
    write(&mut w, NOTE, &line.repeat(100));
    let kept = w.get_by_label(NOTE).value().unwrap();
    assert_eq!(kept.chars().count(), 4000, "the rest is cut off where it can be seen");
    press(&mut w, REVIEW);
    picture(&mut w, "rf-small-look");
    assert!(shown(&w).ends_with(kept.trim()));
    for _ in 0..12 {
        w.key_press(Key::PageDown);
        w.run_steps(20);
    }
    picture(&mut w, "rg-small-look-end");
    press(&mut w, "Send");
    until(&mut w, "I can't reach the inbox. Are you online?");
    picture(&mut w, "rh-small-offline");
}

/// Restitcher has one look, light. Even if something sets the dark theme, every screen stays the same, also where people write.
#[test]
fn dark_changes_nothing() {
    let (mut w, _, _d) = with_customer("http://127.0.0.1:1/report", &shapes());
    until(&mut w, "Take it to");
    let same = |w: &mut Window, name: &str| {
        if std::env::var_os("RESTITCHER_PICTURES").is_none() {
            return; // no graphics driver to draw with
        }
        w.ctx.set_theme(Theme::Light);
        w.run_steps(3);
        let light = w.render().unwrap();
        w.ctx.set_theme(Theme::Dark);
        w.run_steps(3);
        picture(w, name);
        let off = light.pixels().zip(w.render().unwrap().pixels()).filter(|(a, b)| a.0.iter().zip(b.0).any(|(x, y)| x.abs_diff(y) > 70)).count();
        // egui smooths the edges of letters a little differently, and the text cursor may blink
        assert!(off < 400, "{name}: {off} pixels are different");
    };
    same(&mut w, "rk-dark-opened");
    press(&mut w, ASK);
    press(&mut w, "Gaps");
    same(&mut w, "rl-dark-empty");
    write(&mut w, NOTE, "Light on dark?");
    same(&mut w, "rm-dark-form");
    press(&mut w, REVIEW);
    same(&mut w, "rn-dark-look");
    press(&mut w, "Send");
    until(&mut w, "I can't reach the inbox. Are you online?");
    same(&mut w, "ro-dark-offline");
}

/// The whole form without a mouse, and with the names a screen reader needs.
#[test]
fn a_report_with_only_the_keyboard() {
    let inbox = inbox();
    let (mut w, _, _d) = with_customer(&inbox.address, b"<svg");
    until(&mut w, "I can't open this one");
    let go = |w: &mut Window, label: &str| {
        for _ in 0..25 {
            if w.query_by_label(label).is_some_and(|n| n.is_focused()) {
                return;
            }
            w.key_press(Key::Tab);
            w.run_steps(3);
        }
        panic!("Tab never comes to {label:?}");
    };
    let space = |w: &mut Window| {
        w.key_press(Key::Space);
        w.run_steps(20);
    };
    go(&mut w, ASK);
    space(&mut w);
    go(&mut w, "Won't open");
    space(&mut w);
    go(&mut w, NOTE);
    picture(&mut w, "ri-keyboard");
    w.get_by_label(NOTE).type_text("typed");
    w.run_steps(5);
    go(&mut w, "Include the design file");
    go(&mut w, EMAIL);
    go(&mut w, "Open a GitHub issue");
    picture(&mut w, "rj-keyboard-end");
    let seen = w.get_by_label("Open a GitHub issue").rect();
    assert!(seen.max.y < 530.0, "Tab brings it into view: {seen:?}");
    go(&mut w, REVIEW);
    space(&mut w);
    go(&mut w, "Send");
    space(&mut w);
    until(&mut w, "Sent, thank you");
    let sent = inbox.last().1;
    assert!(sent.contains("Problem: Won't open") && sent.ends_with("Note:\ntyped"), "{sent}");
}

#[test]
fn without_an_inbox_nobody_is_asked() {
    let (mut w, _, _d) = with_customer("", b"<svg");
    until(&mut w, "I can't open this one");
    assert!(missing(&w, ASK));
    let (mut w, _, _d) = with_customer("", &shapes());
    until(&mut w, "Take it to");
    assert!(missing(&w, ASK));
}

/// Two files know how to use the network, and each is started in one place: a report when a person presses Send, and the look for new versions, which sends
/// nothing (`crates/update`). Whoever adds another one has to change this test and say why.
#[test]
fn only_a_report_and_the_look_for_updates_use_the_network() {
    let mut found = vec![];
    let mut folders = vec![root().join("crates"), root().join("plugins")];
    while let Some(folder) = folders.pop() {
        for f in std::fs::read_dir(folder).unwrap().flatten().map(|f| f.path()) {
            if f.is_dir() {
                folders.extend((!f.ends_with("tests") && !f.ends_with("examples")).then_some(f)); // nobody gets those
            } else if f.extension().is_some_and(|e| e == "rs") {
                let text = std::fs::read_to_string(&f).unwrap();
                let name = f.strip_prefix(root()).unwrap().to_string_lossy().replace('\\', "/");
                for word in ["ureq::Agent", "std::net", "TcpStream", "UdpSocket", "reqwest", "report::send(", "Signed::fetch("] {
                    found.extend((0..text.matches(word).count()).map(|_| format!("{name}: {word}")));
                }
            }
        }
    }
    found.sort();
    let expected = [
        "crates/app/src/lib.rs: report::send(",
        "crates/app/src/report.rs: ureq::Agent",
        "crates/app/src/update.rs: Signed::fetch(",
        "crates/update/src/get.rs: ureq::Agent",
    ];
    assert_eq!(found, expected);
}

/// Against the real inbox on this computer: see reports/README.md. The numbers it prints can be looked up there.
#[test]
#[ignore = "needs the Worker running here, with its address in RESTITCHER_INBOX"]
fn a_real_inbox_takes_it() {
    let address = std::env::var("RESTITCHER_INBOX").expect("RESTITCHER_INBOX=http://127.0.0.1:8787/report");
    for with_file in [false, true] {
        let (mut w, _, _d) = with_customer(&address, &shapes());
        until(&mut w, "Take it to");
        press(&mut w, ASK);
        press(&mut w, "Gaps");
        write(&mut w, NOTE, "A test with ä and ×.");
        if with_file {
            w.get_by_label("Include the design file").scroll_to_me();
            w.run_steps(20);
            press(&mut w, "Include the design file");
        }
        press(&mut w, REVIEW);
        println!("{}", shown(&w));
        press(&mut w, "Send");
        until(&mut w, "Sent, thank you");
        println!("== {}, with the design: {with_file}", labels(&w).into_iter().find(|l| l.starts_with("Report ")).unwrap());
    }
}
