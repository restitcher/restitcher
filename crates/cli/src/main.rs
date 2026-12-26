use restitcher_core::{choose, convert, count, deliver, kit, plugin, plugin::Plugin, sewing, sewing::Sewn, Allow, Error, Report};
use embroidery_intent::{Severity, Warning};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const HELP: &str = "\
restitcher: convert editable embroidery files between programs

  restitcher convert IN OUT [--force] [--allow-loss] [--json]
  restitcher set-text FONT WORDS OUT [--height MM] [--force]    words from a font, as a design
  restitcher inspect IN [--json]          what is in a file (--json: the whole intent document)
  restitcher check FILE.json              is this a valid intent document?
  restitcher plugins                      which formats are installed
  restitcher add-plugin FILE              install a plugin you downloaded; it runs with your rights, so only from someone you trust
  restitcher remove-plugin ID             take one of those away again
  restitcher test-plugin SAMPLE           read, write, read again: does anything change silently?
  restitcher compare ORIGINAL.dst CONVERTED.dst [--picture OUT.svg] [--json]
                                          both sewn by their own program: does it still sew the same?

Options:
  --plugin FILE        use a plugin that is not installed (may be repeated)
  --from ID, --to ID   choose the plugin when several know the same extension
  --key-file FILE      a key file of your own, passed to the plugins used
Plugins are programs called restitcher-plugin-*. They are found next to restitcher, in your own plugin folder (add-plugin), and in the
folders in RESTITCHER_PLUGIN_PATH.
Keys can also go to a plugin through an environment variable. See docs/PLUGINS.md.";

#[derive(Default)]
struct Args {
    words: Vec<String>,
    flags: Vec<String>,
    plugins: Vec<PathBuf>,
    from: Option<String>,
    to: Option<String>,
    key_file: Option<PathBuf>,
    height: Option<f64>,
    picture: Option<PathBuf>,
}

fn parse() -> Result<Args, String> {
    let mut a = Args::default();
    let mut it = std::env::args().skip(1);
    while let Some(w) = it.next() {
        let mut value = || it.next().ok_or(format!("{w} needs a value"));
        match w.as_str() {
            "--plugin" => a.plugins.push(value()?.into()),
            "--from" => a.from = Some(value()?),
            "--to" => a.to = Some(value()?),
            "--height" => {
                let v = value()?;
                a.height = Some(v.replace("mm", "").trim().parse().map_err(|_| format!("{v} is not a height in mm"))?);
            }
            "--picture" => a.picture = Some(value()?.into()),
            "--key-file" => a.key_file = Some(value()?.into()),
            "--force" | "--allow-loss" | "--json" => a.flags.push(w),
            "-h" | "--help" => a.words.insert(0, "help".into()),
            _ if w.starts_with("--") => return Err(format!("unknown option {w}")),
            _ => a.words.push(w),
        }
    }
    Ok(a)
}

fn main() -> ExitCode {
    match parse().and_then(|a| run(&a).map_err(|e| e.to_string())) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("restitcher: {e}");
            ExitCode::from(2)
        }
    }
}

fn own_folder() -> Result<PathBuf, Error> {
    plugin::folder().ok_or_else(|| Error::File("there is no home folder to keep plugins in".into()))
}

fn load(a: &Args) -> Result<Vec<Plugin>, Error> {
    let mut list = a.plugins.iter().map(|p| Plugin::load(p)).collect::<Result<Vec<_>, _>>()?;
    let (found, broken) = plugin::find();
    for e in broken {
        eprintln!("restitcher: skipped a plugin: {e}");
    }
    for p in found {
        if !list.iter().any(|q| q.info.id == p.info.id) {
            list.push(p);
        }
    }
    list.iter_mut().for_each(|p| p.key_file = a.key_file.clone());
    Ok(list)
}

fn show(report: &Report, input: &Path, output: &Path, json: bool) {
    if json {
        return println!("{}", serde_json::to_string_pretty(report).expect("a report is always JSON"));
    }
    println!("{} -> {}", input.display(), output.display());
    for (kind, n) in &report.objects {
        println!("  {n} {}", format!("{kind:?}").to_lowercase());
    }
    // The same message for many objects is one line here; --json has them all.
    let mut lines: Vec<(&Warning, usize)> = vec![];
    for w in &report.warnings {
        match lines.iter_mut().find(|(l, _)| l.severity == w.severity && l.message == w.message) {
            Some((_, n)) => *n += 1,
            None => lines.push((w, 1)),
        }
    }
    for (w, n) in lines {
        let what = match w.severity {
            Severity::Info => "note",
            Severity::Changed => "changed",
            Severity::Lost => "LOST",
        };
        println!("  {what}: {}{}", w.object.as_ref().map(|o| format!("{o}: ")).unwrap_or_default(), w.message);
        if n > 1 {
            println!("      and {} more like it", n - 1);
        }
    }
}

fn run(a: &Args) -> Result<bool, Error> {
    let words: Vec<&str> = a.words.iter().map(String::as_str).collect();
    let flag = |f: &str| a.flags.iter().any(|x| x == f);
    let allow = Allow { loss: flag("--allow-loss"), replace: flag("--force") };
    match words.as_slice() {
        ["convert", input, output] => {
            let (input, output) = (Path::new(input), Path::new(output));
            let plugins = load(a)?;
            let from = choose(&plugins, input, a.from.as_deref(), true)?;
            let to = choose(&plugins, output, a.to.as_deref(), false)?;
            let report = convert(from, input, to, output, allow)?;
            show(&report, input, output, flag("--json"));
            Ok(true)
        }
        ["set-text", font, text, output] => {
            let (font, output) = (Path::new(font), Path::new(output));
            let plugins = load(a)?;
            let from = choose(&plugins, font, a.from.as_deref(), true)?;
            let to = choose(&plugins, output, a.to.as_deref(), false)?;
            let words = embroidery_intent::set_text(&from.read(font)?, &text.replace("\\n", "\n"), a.height).map_err(Error::Unsupported)?;
            let report = deliver(words, from, to, output, allow)?;
            show(&report, font, output, flag("--json"));
            Ok(true)
        }
        ["inspect", input] => {
            let plugins = load(a)?;
            let doc = choose(&plugins, Path::new(input), a.from.as_deref(), true)?.read(Path::new(input))?;
            if flag("--json") {
                println!("{}", serde_json::to_string_pretty(&doc).expect("a document is always JSON"));
                return Ok(true);
            }
            println!("{:?} from {}, {} threads", doc.kind, doc.source.format, doc.palette.len());
            for (kind, n) in count(&doc) {
                println!("  {n} {}", format!("{kind:?}").to_lowercase());
            }
            doc.warnings.iter().for_each(|w| println!("  {:?}: {}", w.severity, w.message));
            Ok(true)
        }
        ["compare", original, converted] => {
            let (original, converted) = (Sewn::open(Path::new(original))?, Sewn::open(Path::new(converted))?);
            let c = sewing::compare(&original, &converted);
            if let Some(file) = &a.picture {
                let fail = |e| Error::File(format!("{}: {e}", file.display()));
                std::fs::write(file, sewing::picture(&original, &converted, &c)).map_err(fail)?;
            }
            if flag("--json") {
                println!("{}", serde_json::to_string_pretty(&c).expect("a comparison is always JSON"));
            } else {
                print!("{}", sewing::text(&c));
            }
            Ok(c.failed.is_empty())
        }
        ["check", file] => {
            let text = std::fs::read_to_string(file).map_err(|e| Error::File(format!("{file}: {e}")))?;
            let doc = embroidery_intent::parse(&text).map_err(|e| Error::BadDocument(file.to_string(), e))?;
            println!("fine: {} objects", doc.walk().len());
            Ok(true)
        }
        ["plugins"] => {
            for p in load(a)? {
                let kinds = |m: &std::collections::BTreeMap<embroidery_intent::Kind, Vec<embroidery_intent::ObjectKind>>| {
                    let v: Vec<String> = m.keys().map(|k| format!("{k:?}s").to_lowercase()).collect();
                    if v.is_empty() { "nothing".to_string() } else { v.join(" and ") }
                };
                println!("{:<16} {:<14} reads {}, writes {}", p.info.id, p.info.extensions.join(" "), kinds(&p.info.reads), kinds(&p.info.writes));
            }
            Ok(true)
        }
        ["add-plugin", file] => {
            let p = plugin::add(Path::new(file), &own_folder()?)?;
            println!("added {} ({}), as {}", p.info.name, p.info.extensions.join(" "), p.program.display());
            Ok(true)
        }
        ["remove-plugin", id] => {
            plugin::remove(id, &own_folder()?)?;
            println!("removed {id}");
            Ok(true)
        }
        ["test-plugin", sample] => {
            let plugins = load(a)?;
            let p = choose(&plugins, Path::new(sample), a.from.as_deref(), true)?;
            let folder = std::env::temp_dir().join(format!("restitcher-kit-{}", std::process::id()));
            std::fs::create_dir_all(&folder).map_err(|e| Error::File(e.to_string()))?;
            let result = kit::round_trip(p, Path::new(sample), &folder).and_then(|mut all| {
                let place = kit::place(&[p], &folder)?;
                all.passed.extend(place.passed);
                all.failed.extend(place.failed);
                Ok(all)
            });
            let _ = std::fs::remove_dir_all(&folder);
            let result = result?;
            result.passed.iter().for_each(|m| println!("ok   {m}"));
            result.failed.iter().for_each(|m| println!("FAIL {m}"));
            println!("Now sew the result in the real program and compare: a wrong unit or angle passes this test.");
            Ok(result.failed.is_empty())
        }
        [] | ["help", ..] => {
            println!("{HELP}");
            Ok(true)
        }
        _ => Err(Error::Unsupported("that command is not understood, see restitcher --help".into())),
    }
}
