# Restitcher

Open an embroidery design made in one program in another one, with satins, fills, settings and sewing order still editable.
Not a stitch-file converter: it moves what the digitizer meant.

![Drop a design, choose a program, done](docs/app.png)

**[Try it in your browser](https://restitcher.github.io/restitcher/)**, nothing to install. Your designs stay on your computer. It knows Ink/Stitch, ZigZag and
Bold Bobbin; the app can learn more.

**The app:** open `Restitcher.app` (macOS), `restitcher-app.exe` (Windows) or `restitcher-app` (Linux), drop a design on it and choose where to take it.
Afterwards it says what was changed or left out. The file you opened is never touched.

**More formats:** drop a plugin on the same window and say yes. [Find plugins here](https://github.com/topics/restitcher-plugin).

**New versions:** once a day the app looks whether there is one. It installs nothing before you press Update, and it says nothing about you; the switch is
under Formats.

**Something look wrong?** Press that button in the app. It shows what it will send, and sends nothing until you say so. [What happens to a report](reports/README.md).

**In a terminal:**

```
restitcher convert design.svg other.svg     convert, and say what was kept, changed or lost
restitcher set-text font.json "Hello" words.svg --height 25
                                            set words in a font from any program
restitcher inspect design.svg --json        the design in the open intermediate format
restitcher plugins                          which formats are installed
restitcher add-plugin FILE                  one more format
restitcher compare a.dst b.dst              does the converted design still sew like the original?
```

> **No affiliation.** Restitcher is an independent project. It is not affiliated with, endorsed by or supported by any company or project whose
> files it can open or save, or whose programs are named here. Names and trademarks belong to their owners and are only used to say which files
> are meant.

**Early days.** Working, read and write:

- [Ink/Stitch](https://inkstitch.org): designs and fonts
- [ZigZag](https://github.com/simpsoka/zigzag): designs; fonts only as outlines (`.ttf`), because ZigZag makes the stitches itself
- [Bold Bobbin](https://boldbobbin.com): designs (`.vemb`) and fonts (`.bbf`)

Ink/Stitch and ZigZag both save SVG files; Restitcher can tell them apart. Name a new ZigZag file `NAME.zigzag.svg`, or say `--to zigzag`.
Other formats are added as [plugins](docs/PLUGINS.md), some of them in repositories of their own; see the [plan](docs/PLAN.md).

- `crates/format`: the [intent format](docs/FORMAT.md), its schema and checks
- `crates/core`: runs plugins and makes the report; knows no embroidery program
- `crates/cli`: the `restitcher` command
- `crates/app`: the window, on top of the same core
- `crates/update`: looks for new versions and puts them in place
- `crates/web`, `web`: the same window as a web page, with the three plugins built in. A design stays in the browser
- `crates/common`: what the plugins share
- `crates/sew`: makes stitches from shapes and settings, for formats that keep the stitches in the file
- `reports`: the inbox for problem reports
- `plugins/inkstitch`, `plugins/zigzag`, `plugins/vemb`: the plugins in the download, separate programs like all others

Build and test: `cargo test --workspace`. Every change is tested on Linux and Windows, and every release on macOS too. Want to help? See [CONTRIBUTING.md](CONTRIBUTING.md).

**Downloads are not signed.** Your system will warn you the first time:

- **macOS:** `xattr -dr com.apple.quarantine FOLDER` on the unpacked folder.
- **Windows:** "More info", then "Run anyway".
- An update from inside the app is checked against our signature, so there is no warning.
- `SHA256SUMS.txt` on the release page shows whether a download arrived intact. If you'd rather not trust it, build it yourself.

A new release: change the version in `Cargo.toml`, run `cargo check`, write `.github/release-notes.md`, commit, push the tag `vVERSION`. It becomes a draft; add the macOS download, built on a Mac, then read it over and publish.
Apps in use hear of it when the release also has `updates.json` and `updates.json.sig`: the newest versions with their sizes and SHA-256, signed with a key
that isn't in this repository. `crates/update` says what it holds, and `cargo run -p restitcher-update --example updates -- check LIST FOLDER` whether the
app would take it.
The same tag puts the web page online if GitHub Pages is switched on.

Licensed under [MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), whichever you prefer. Contributions are under the same terms. Please don't
copy code from projects with a stricter license, such as Ink/Stitch (GPL).
