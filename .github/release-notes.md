Restitcher opens an embroidery design made in one program in another one, with satins, fills, settings and sewing order still editable.

**New in 0.4.0**

- **Fills whose rows follow a line** are kept from and to Ink/Stitch (guided fill), and from `.rde` files (plugin). ZigZag and Bold Bobbin can't do
  that: they get the finished lines if the file has them, or else straight rows, and Restitcher says so.
- **Satin rings go around once.** Some closed satins with pull compensation, a border around a badge for example, went back over themselves and were
  sewn twice. If you converted one before, convert it again.
- **Update your plugins too:** the ones for `.rde` and `.eof` have new versions with these fixes.
- **For people who write plugins:** a fill can have a `guide`. Say `"guides": true` in `info` if yours can hold one; if not, you get the finished lines.

**More formats, as plugins:** see the [list of plugins](https://github.com/topics/restitcher-plugin). Drop one on the window to add it.

**Good to know**

- These are early days. Nothing here has been sewn on a machine by us yet: sew a test before you trust a converted design, and keep the original.
- Before you share a converted font, check that its license allows it. Restitcher says so when the file doesn't tell.
- The downloads are not signed, so your system warns you the first time. The [readme](https://github.com/restitcher/restitcher#readme) says what to do.
- `SHA256SUMS.txt` shows whether a download arrived intact.
- Something look wrong? Press that button in the app, or [open an issue](https://github.com/restitcher/restitcher/issues), best with a small design of your own that shows it.

Restitcher is an independent project, not affiliated with the makers of any program named here.
