# For coding agents

Restitcher moves embroidery designs and fonts between programs with the digitizer's intent intact. Read [CONTRIBUTING.md](CONTRIBUTING.md) first; its
rules count for you too, above all **what we can't accept**. This page has what you'd otherwise get wrong.

## Where things are

| | |
|---|---|
| `crates/format` | the format's types, schema and checks. [docs/FORMAT.md](docs/FORMAT.md) describes it: change both together |
| `crates/core` | runs plugins, makes the report. It must never mention an embroidery program |
| `crates/cli` | the `restitcher` command |
| `crates/app` | the window. It only asks the core; anything about files, formats or plugins belongs in `crates/core` |
| `crates/update` | new versions: the signed list, fetching, and swapping old for new. The app shows it; the web page doesn't have it |
| `crates/web`, `web` | the window as a web page. `crates/web` hands the app its plugins, `web/page.js` does what only a browser can |
| `plugins/inkstitch`, `plugins/zigzag`, `plugins/vemb` | plugins like any other: separate programs, no shortcuts into the core. Only the web page has them built in, and asks them in the same words |
| `crates/common` | what the plugins share: reading SVG shapes and colors, geometry, the two sides of a satin |
| `crates/sew` | from shapes and settings to needle points, for plugins whose program wants finished stitches in its files |
| `examples/plugin-template` | the smallest complete plugin, in Python |
| `tests/synthetic` | test files drawn for this project |

## Check your work

```
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo run --locked -q -p restitcher -- --plugin examples/plugin-template/restitcher-plugin-dots.py inspect examples/plugin-template/sample.dots
```

The web page: `python3 scripts/web.py` builds it into `dist/web` (it says which tools it needs), `node --test web/test.js` compares what it writes with the command.
A plugin reads and writes files through `plugin_common::files`, not `std::fs`: a page has no disk.

If you change the window, look at it: `RESTITCHER_PICTURES=FOLDER cargo test --workspace` saves a picture of every screen (this needs a graphics driver; the
tests themselves don't). Its style: soft shapes in pastel colors, no outlines, as few words as possible.

Passing tests don't prove that a design sews right. If your change can move a stitch, sew a design in both programs and run
`restitcher compare` (see [the bar](docs/PLUGINS.md#the-bar)). If you can't, say so in the pull request; don't write that it works.

## Easy to get wrong

- **y points down**, angles count counterclockwise, and everything is in millimetres and degrees.
- **Fill spacing counts every row.** Some programs count only the rows going one way, so their number is twice ours.
- **Pull compensation is per side**, not the total.
- **Automatic values stay automatic**: keep `auto` and store the value the program came to next to it.
- **Never drop or guess in silence.** Left out: a `lost` warning. Different: `changed`. Worked out by you: list the field in `guessed`.
- **Both rails of a satin run the same way.** Swapping or reversing one twists the column.
- **Rails are walked evenly between the rungs**, however many points they have. If your program pairs the points of the two rails, turn them into
  rungs when reading, and rungs into points when writing (`crates/common/src/pairs.rs`).
- Text is UTF-8 and paths can have spaces, on Windows too.

## Don't

- add a field to the format or a dependency in passing: give it its own pull request that says why it's needed. A large effort is discussed in an
  issue first
- add a design, font or sample you didn't draw for this project
- put a secret key of any kind in a file, or say where to get one; the user brings their own (`--key-file`)
- change a test's expected value only to make it pass
- put names, email addresses or paths from your computer in code, tests or commits
