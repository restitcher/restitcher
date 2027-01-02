# Restitcher

Move an embroidery design from one program to another and keep it editable: satins, fills, settings and sewing order come along, not just stitches.

![Drop a design, choose a program, done](docs/app.png)

**[Try it in your browser](https://restitcher.github.io/restitcher/)** with nothing to install, or [download the app](#install). Either way your designs stay on your computer.

## Supported formats

Every design format below can be opened and saved, so you can go from any one to any other.

| Program | Designs | Fonts | How to get it |
|---|---|---|---|
| [Ink/Stitch](https://inkstitch.org) | `.svg` | `font.json` | built in |
| [ZigZag](https://github.com/simpsoka/zigzag) | `.svg` | `.ttf`, save only (outlines) | built in |
| [Bold Bobbin](https://boldbobbin.com) | `.vemb` | `.bbf` | built in |
| The one that saves `.rde` | `.rde` | | [free plugin](https://github.com/topics/restitcher-plugin) |
| The one that saves `.be` | `.be` | | [free plugin](https://github.com/topics/restitcher-plugin) |
| The one that saves `.eof` | `.eof`, not version 6 | | [free plugin](https://github.com/topics/restitcher-plugin), test version |

- **Plugins need the app.** The browser version has the three built-in programs only.
- **Machine files such as `.dst` and `.pes` are not supported.** They hold only stitches. Convert the design, open it in the other program and export the machine file there.
- **Ink/Stitch and ZigZag both use `.svg`.** Restitcher can tell them apart.

These are early days: sew a test before you trust a converted design, and keep the original.

## Install

1. Go to the **[latest release](https://github.com/restitcher/restitcher/releases/latest)** and download the file for your computer:

   | Computer | File ending in |
   |---|---|
   | Windows | `windows-x64.zip` |
   | Mac (macOS 11 or newer) | `macos.tar.gz` |
   | Linux | `linux-x64.tar.gz`, or `linux-arm64.tar.gz` for ARM |

2. Unpack it.
3. Open the app. The downloads are not signed, so Windows and macOS stop it the first time:
   - **Windows:** open `restitcher-app.exe`. If a warning appears, click **More info**, then **Run anyway**.
   - **Mac:** open Terminal and type `xattr -dr com.apple.quarantine` and a space. Drag the unpacked folder onto the Terminal window and press Return.
     Then open `Restitcher.app`.
   - **Linux:** run `restitcher-app`.

`SHA256SUMS.txt` on the release page shows whether a download arrived intact.

### Add a plugin

1. Find it in the [list of plugins](https://github.com/topics/restitcher-plugin), open its **Releases** and download the file for your computer.
2. Drop it on the Restitcher window and choose **Add it**.

Anyone can put a plugin on that list. A plugin is a program, so only add one from someone you trust.

### Updates

The app looks for a new version once a day and installs it only when you press Update. You can switch that off under **Formats**.

## Use it

1. Drop a design on the window.
2. Choose the program to take it to.
3. Press **Convert**. Restitcher saves a new file and tells you what was changed or left out. Your original is never touched.

**Something look wrong?** Press that button in the app. It shows you what it will send, and sends nothing until you say so. [What happens to a report](reports/README.md).

## In a terminal

The download also has a `restitcher` command:

```
restitcher convert design.svg other.vemb    convert, and say what was kept, changed or lost
restitcher set-text font.json "Hello" words.svg --height 25
                                            set words in a font from any program
restitcher inspect design.svg --json        the design in the open intermediate format
restitcher plugins                          which formats are installed
restitcher add-plugin FILE                  one more format
restitcher compare a.dst b.dst              does the converted design still sew like the original?
```

To save for ZigZag, name the new file `NAME.zigzag.svg` or add `--to zigzag`.

## For developers

- [Contributing](CONTRIBUTING.md): build, test, and where things are
- [Write a plugin](docs/PLUGINS.md) for another format
- [The open intermediate format](docs/FORMAT.md)
- [The plan](docs/PLAN.md)

## License

Licensed under [MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), whichever you prefer. Contributions are under the same terms. Please don't
copy code from projects with a stricter license, such as Ink/Stitch (GPL).

> **No affiliation.** Restitcher is an independent project. It is not affiliated with, endorsed by or supported by any company or project whose
> files it can open or save, or whose programs are named here. Names and trademarks belong to their owners and are only used to say which files
> are meant.
