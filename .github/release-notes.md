Restitcher opens an embroidery design made in one program in another one, with satins, fills, settings and sewing order still editable.

**New in 0.5.3**

- **Satins no longer fan out in Ink/Stitch.** In designs from other programs, some were sewn askew, with long stitches right across the shape.
- **A design with a tiny, folded satin could make Ink/Stitch stop with an error,** and then nothing was sewn. That is fixed.
- **Opening Ink/Stitch files:** satins with a ragged, random edge keep their width. Other programs get an even edge, and Restitcher says so. Before, such letters
  came over much too thin.
- **`.rde` and `.be` files (plugins):** satins come over with a truer spacing, and very thin stems stay satins. Update those two plugins too.
- Cross stitch, tartan and decorative stitches still become plain ones; Restitcher says so when it does that.

**New in 0.5.2**

- **Designs sew closer to the original in ZigZag and Bold Bobbin.** Most satins now get the amount of thread they should, and settings such as spacing, pull and
  underlay are converted to what each program really does with them.
- **Bold Bobbin:** far fewer loose threads between shapes. The thread is cut where it would show.
- **Opening Ink/Stitch and Bold Bobbin files:** settings come along truer.
- Your plugins stay as they are. **You have 0.5.0 or newer?** Press the update button in the app. **An older version?** Download this one by hand once.

**New in 0.5.1**

- **Mac: a click in the window where you choose a file or a place to save could close the app.** It doesn't any more. Every version before this one has it.

**New in 0.5.0**

- **Restitcher updates itself.** Once a day it looks for a new version of the app and of the plugins we publish, and installs it when you press the
  button. You can switch that off, or press "Look now". It only takes files signed with our key.
- **`.rde` files (plugin) come over closer to the original:** letters, underlay, fill edges and thread cuts. Get the new plugin too.
- **Ink/Stitch:** a long loose thread after a line is cut. The underlay of narrow satins and fills stays as it was.
- **Pull compensation** that a format can't hold makes the shape wider, as before; now Restitcher says so.

**More formats, as plugins:** see the [list of plugins](https://github.com/topics/restitcher-plugin). Drop one on the window to add it.

**Good to know**

- These are early days. Nothing here has been sewn on a machine by us yet: sew a test before you trust a converted design, and keep the original.
- Before you share a converted font, check that its license allows it. Restitcher says so when the file doesn't tell.
- The downloads are not signed, so your system warns you the first time. The [readme](https://github.com/restitcher/restitcher#readme) says what to do.
- `SHA256SUMS.txt` shows whether a download arrived intact.
- Something look wrong? Press that button in the app, or [open an issue](https://github.com/restitcher/restitcher/issues), best with a small design of your own that shows it.

Restitcher is an independent project, not affiliated with the makers of any program named here.
