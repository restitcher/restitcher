# Contributing

Bug reports, sample files you drew yourself, plugins and fixes are all welcome.

## Report a problem

The easiest way is in the app: **Something look wrong?** next to your design. [What happens to a report](reports/README.md). Or open an issue here:

Say which program the design came from, which one you took it to, and what came out wrong. Add the output of `restitcher inspect FILE` and,
if you can, a small design **you made yourself** that shows it. Please don't post designs or fonts you bought, or a customer's file.

## Add a format

Read [docs/PLUGINS.md](docs/PLUGINS.md) and start from `examples/plugin-template`. You don't need our permission or a change here: a plugin can live
in your own repository, with your own license. If it should come with Restitcher, send a pull request. It then has to be in Rust, so nobody
has to install anything extra to use it, and pass [the bar for plugins](docs/PLUGINS.md#the-bar).

## Change something here

1. Just send a pull request; you don't need an issue first, and we'll consider it. Only if it's going to be a large effort, open an issue so we can
   discuss it before you put the time in. Every plugin depends on the [format](docs/FORMAT.md): a new field there is optional, so files made earlier
   keep working, and the pull request says which design needs it.
2. Build and check. All of these have to pass; GitHub runs them on Linux and Windows:
   ```
   cargo clippy --workspace --all-targets --locked -- -D warnings
   cargo test --workspace --locked
   ```
3. Add a test that fails without your change.
4. If stitches can come out differently, sew a design in the real programs and run `restitcher compare ORIGINAL.dst CONVERTED.dst --picture OUT.svg`.
   Put the result and the picture in the pull request. Reading back our own output can't find a wrong unit or default.
5. Update the docs your change touches. Keep a pull request to one subject.

## What we can't accept

- **Code from projects with a stricter license**, such as Ink/Stitch (GPL). Looking at what a program *does* is fine; copying how it's written isn't.
- **Files that aren't yours:** designs, fonts or samples from a vendor, a shop or a customer. Test files are drawn by hand for this project.
- **Secret keys.** We never include one, or say where to get one. If a format needs a key, you bring your own: the plugin takes it with
  `--key-file FILE`, and without it stops and says so.

## Where things are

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

## Make a release

Change the version in `Cargo.toml`, run `cargo check`, write `.github/release-notes.md`, commit, push the tag `vVERSION`. It becomes a draft; add the macOS download, built on a Mac, then read it over and publish.
Apps in use hear of it when the release also has `updates.json` and `updates.json.sig`: the newest versions with their sizes and SHA-256, signed with a key
that isn't in this repository. `crates/update` says what it holds, and `cargo run -p restitcher-update --example updates -- check LIST FOLDER` whether the
app would take it.
The same tag puts the web page online if GitHub Pages is switched on.

By contributing you agree that your work is under the project's terms: [MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), at the user's choice.
