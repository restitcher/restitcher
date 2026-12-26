# Plugins

Every file format is a plugin, also the ones that come with this project. The core only knows the
[embroidery intent format](FORMAT.md): it checks files, runs plugins, and reports what was kept, changed or lost.
Adding a program never needs a change to the core.

## Install one

1. Download the plugin for your system. [Repositories with the topic `restitcher-plugin`](https://github.com/topics/restitcher-plugin) are a good place to
   look. Anyone can put that topic on their repository, so being listed there says nothing about whether a plugin is any good.
2. Drop it on the Restitcher window and say yes. In a terminal: `restitcher add-plugin FILE`.

That's all; the app shows it under "Formats", where you can remove it again. **A plugin runs with your rights, like any program: only add one from someone you
trust.** Restitcher asks before it starts a new one for the first time.

**New versions:** the plugins made by the same people as Restitcher are updated along with the app when you press Update there. For any other one, drop the new
version on the window.

It is copied to your own plugin folder: `~/Library/Application Support/Restitcher/plugins` on macOS, `%APPDATA%\Restitcher\plugins` on Windows and
`~/.local/share/restitcher/plugins` on Linux. A plugin you added goes before one with the same id that came with Restitcher.

## What it is

A plugin is a program in any language, called `restitcher-plugin-NAME`, that answers three commands:

```
info                 -> what it can do, as JSON
read  [options] FILE -> the intent document on stdout
write [options] FILE < document   -> writes FILE; a JSON list of warnings on stdout ([] if there are none)
```

If something goes wrong: a readable message on stderr and an exit code other than 0.

```json
{
  "contract": 1,
  "id": "inkstitch",
  "name": "Ink/Stitch",
  "version": "0.1.0",
  "extensions": [".svg"],
  "reads":  {"design": ["satin", "fill", "run"]},
  "writes": {"design": ["satin", "fill", "run"]}
}
```

- **Version** is your plugin's own one and can be left out. A problem report from the app says which one was used. The app updates
  only plugins whose version is three numbers, like this one.
- **Extensions** are the end of the file name, so a font that is always called `font.json` can say exactly that.
- **Endings only fonts have:** list them in `extensions` and also in `"font_extensions": [".bbf"]`. The app then proposes the right ending for a
  font and for a design. Leave it out if your format has one ending for both, or no fonts.
- **Programs that share an extension:** say `"recognizes": true` if your plugin can tell its own files, and answer `recognizes FILE` with
  `true` or `false`. For reading, the core asks first. What nobody recognizes, and every new file, goes to the plugin that doesn't say this. A
  longer extension wins without asking: `.zigzag.svg` before `.svg`.
- **More than one file:** a writer may put other files next to the one it was asked for; the core moves them all at once.
- **Read-only or write-only:** leave `writes` or `reads` empty. Designs and fonts are listed separately (`"font": [...]`).
- **What won't fit:** the core compares the document with `writes` before the plugin runs. Lettering a writer doesn't know becomes plain
  shapes. Anything else that doesn't fit stops the conversion, unless the user chose `--allow-loss`.
- **Rows that follow a line:** say `"guides": true` if your fills can have a `guide`. If not, the core gives you the finished lines instead.
- **Warnings:** a writer reports every value it couldn't keep, with the object's id and `changed` or `lost`.
- **Settings only your program has** go under `ext.YOUR-ID` in the object, so they survive a trip through this format.
- **Options:** `--key-file FILE` if the user gave one. A key can also come from an environment variable. Never print or log it, and never
  put a key, or a way to get one, in this project.
- **Files that need a key:** without a key from the user, stop and say so. Copy-protected fonts and designs from a shop stay closed.

Plugins are found in the folders in `RESTITCHER_PLUGIN_PATH` (full paths, with `:` between them, `;` on Windows), in the user's plugin folder and next to
`restitcher`; the first one with an id wins. `--plugin FILE` uses one directly.

**The name** is the file extension: `restitcher-plugin-abc` reads `.abc` files. That way no company's name is in it. Which program the files
come from is said in `name` and in the readme, together with this: the plugin has no affiliation with the company behind that program. Plugins for
open-source programs that share an extension, such as `.svg`, have the program's name instead.

**Not every plugin is in the download.** Some live in a repository of their own, made and kept apart from this one. They work the same way
once they are added. This project doesn't depend on them.

## Which language

Any language works, but the person who installs your plugin has to be able to run it. So:

- **Plugins that come with Restitcher are written in Rust.** They are in the download, ready to run; nobody has to install anything else.
- **Your own plugin:** best is one program that runs by itself (Rust, Go, C...), built for each system. Python 3 is fine too if it needs nothing
  beyond Python's own library; say in its readme that Python is needed.
- In short: Rust preferred, Python fine. A plugin in Python that many people use can move into the project by being rewritten in Rust, once both
  give the same result for every sample.

## How a plugin is started

- **Linux and macOS:** like any program, so a script needs a first line such as `#!/usr/bin/env python3` and permission to run (`chmod +x`).
- **Windows:** an `.exe` starts as it is. A Python plugin (a name ending in `.py`, or that same first line) is started with `py`, or else
  `python`, so Python has to be installed. Other scripts don't start there. A Python script works on all three systems.
- **Text is UTF-8** in both directions. On Windows, Python is told so (`PYTHONUTF8=1`); a program in another language has to see to it itself.

## Share yours

- **One file for each system,** ready to run, on your repository's release page: `restitcher-plugin-abc-windows-x64.exe`, `restitcher-plugin-abc-macos`,
  `restitcher-plugin-abc-linux-x64`. Not in a zip: people drop the file on the window as they got it. Restitcher takes the rest of the name off, makes it
  runnable and replaces an earlier version. The name has to begin with `restitcher-plugin-`, and the id is small letters, digits and `-`.
- **Put the topic `restitcher-plugin` on the repository,** then "Find plugins" in the app leads to it.

## Make one

Copy `examples/plugin-template/restitcher-plugin-dots.py`, a complete read-only plugin in about 50 lines. Then:

1. `restitcher --plugin YOURS inspect SAMPLE`: is everything there?
2. `restitcher --plugin YOURS test-plugin SAMPLE`: reads, writes and reads again. Any difference you didn't warn about fails. It also moves a
   small design around on the hoop: a chosen place has to come back, and without one the design has to be in the middle
   ([`hoop_center`](FORMAT.md)). `plugin_common::place` does both. If your program can't keep a place, warn with the code `place-lost`.
3. Sew the design in its own program and the converted one in the other program, export both as DST, and compare them:
   `restitcher compare ORIGINAL.dst CONVERTED.dst --picture OUT.svg`. Step 2 can't see a wrong default, unit or angle; this can.
4. Look at the picture. The original is on the left, the converted design on the right, and what failed is marked in red.

## The bar

A plugin that comes with Restitcher, or that we link to, has to pass this:

- **`test-plugin` passes** on samples that together have every kind of object the plugin knows. For plugins in this project, GitHub runs it.
- **`compare` passes** on at least five different designs in each direction the plugin works: reading, writing or both. GitHub doesn't have
  the programs, so the results and pictures go in the pull request.
- **What fails is announced.** If the other program can't do something, the plugin warns about exactly that. Say in its readme what is lost.

`compare` fails if:

| | |
|---|---|
| a layer too many or too few | much more or less thread than the original on 12 mm² or more |
| loose threads | more threads over 1 mm between shapes that aren't cut. Not counted: hidden under later stitches, or there in the original too |
| thread that is missing | more than 20 mm, or half a percent, where the other design has none within half a millimetre |
| thread over bare cloth | the same the other way around, or a single thread on its own |
| thread changes | another number of colors in a row |
| size | off by more than 1.5 mm |
| direction | half of the surface is more than 10 degrees off |
| thread length | off by more than 25% |

Smaller differences are listed under "look at": two programs never sew exactly the same. Passing doesn't prove that a design is right. Both
files can have the same fault, and rows that are too far apart in a small place can be missed, so step 4, looking at the pictures, isn't optional.

Samples in this project are drawn by hand for it. Please don't add files from a vendor or a customer.
