//! For the tests: a program that says what is written at its own end. On Windows a script can't take the place of an `.exe`.

fn main() {
    let me = std::fs::read(std::env::current_exe().expect("it runs")).expect("it can be read");
    let end = String::from_utf8_lossy(&me[me.len().saturating_sub(4000)..]).into_owned();
    let word = std::env::args().nth(1).unwrap_or_default();
    match end.rsplit("#ANSWERS").next().unwrap_or_default().lines().find_map(|l| l.strip_prefix(&format!("{word}="))) {
        Some(answer) => println!("{answer}"),
        None => std::process::exit(3),
    }
}
