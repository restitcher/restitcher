# Plan

## Goal

You should be able to try a design or font in any program and still take it to another one later.

## How

- One open format in the middle ([FORMAT.md](FORMAT.md)). Every program is a [plugin](PLUGINS.md), also the ones that come with the project.
  The core never learns about a program.
- Nothing is dropped silently: every conversion ends with what was kept, changed or lost.
- Nobody's word is taken for it. **A step is done when the result was sewn in the real program next to the original** and stitch count, thread
  length and position match, not when the code runs. Reading back what we wrote can't find a wrong unit or default.
- Clean sources only: files made for this project, published documentation, and measuring what a program does. No vendor files, no keys, no code
  from projects with a stricter license, no copy-protected files.

## Steps

| # | Step | Done when |
|---|---|---|
| 1 | Format, core, command line, Ink/Stitch designs | **done**: 22 files sewn before and after, 20 with the same stitch count, 2 within 0.07% |
| 2 | Ink/Stitch fonts, read and write | **done**: words in 139 fonts set by us and by Ink/Stitch, both sewn: 66 with the same stitch count and size, 122 within 1% (see below) |
| 3 | A first plugin from outside, in another language | **done**: three read-only plugins in Python, written outside this project: two design formats and a font format. A font read by one of them and set by Ink/Stitch matches ours; the core didn't change |
| 4 | Two unfamiliar formats in a row | **done**: two more design formats read without a new field in the format |
| 5 | More kinds of stitching | **done**: applique, several colors, zigzag lines, rows that spread out, rings, round and bent rows, motifs. A real file of each was read without changing the format, so it is version 1.0. Objects a plugin can't read as a shape can still come over as plain stitches |
| 6 | A second open-source program: ZigZag designs, read and write | **done**: 10 designs opened and saved again, both sewn by ZigZag: 6 with the same stitches, 4 within 4%. 9 of them sewn by Ink/Stitch, and 7 Ink/Stitch designs sewn by ZigZag: the stitches run the same way within 2 to 8 degrees (median); stitch counts are 77% to 138%, because each program fills and underlays in its own way (see below) |
| 7 | Bold Bobbin designs (`.vemb`), read and write; its maker agreed | **done**: about 490 objects in edited files come out as in the program itself; files of its own saved again sew the same. 14 designs from another program sewn by Bold Bobbin: 7 pass [the bar](PLUGINS.md#the-bar), and in the others all shapes are there but some areas get more or less thread. 13 files sewn by Ink/Stitch: the stitches lie on 88 to 99% of the same area and run the same way within 2 to 6 degrees; most have small areas with less thread, because each program underlays in its own way (see below) |
| 8 | An app: drop a file, choose a format, done. Plugins are added by dropping them on the same window | **done**: its tests press the real buttons with the real plugins on Linux and Windows; started on macOS and Linux |

### Known gaps in step 7

- **Lettering** is read as the satins and fills it is made of, not as text that can be typed over.
- **Pixel fills, stipple and other special fills** become plain fills elsewhere, with a warning.
- **Text and applique:** applique is written back as one object if its three steps are still next to each other. Text is written as shapes.
- **Satins drawn as one outline** have the same limits as in step 6.
- **Jagged sides:** Bold Bobbin measures the spacing along every tooth. A satin like that from another program gets a wider spacing, for the same
  amount of thread, with a warning.
- **Cutting the thread:** Bold Bobbin leaves jumps of up to 10 mm uncut. In designs from elsewhere the thread is cut where it would show, so
  there are more cuts.
- **What belongs to the paid plan** stays marked in a file that is saved again.

### Known gaps in step 6

- **Lettering that is still text** in a ZigZag file is left out, with a warning: the font isn't in the file.
- **What ZigZag decides when it sews** is worked out on reading: parts under other shapes are cut away, and a color is sewn in one go where
  nothing is in between. ZigZag gets its whole shapes back. The order for caps (from the middle out) is not worked out; there is a warning.
- **Cutting the thread:** Ink/Stitch only cuts where it is told to, so its files say it wherever a thread would show. Parts of a fill that
  don't hang together become objects of their own for that, which can mean a few more cuts than in ZigZag.
- **Satins drawn as one outline:** other programs want two sides. They are worked out for rings and plain bands; a shape with branches, such
  as an H, becomes a fill, with a warning. Lines that divide a satin into parts are only kept for ZigZag itself.
- **Pull compensation** is one number per object in ZigZag. If the sides differ or the satin gets narrower, the sides are moved instead.
- **Special stitches** (such as cross stitch, sketch and gradient) become plain fills or lines elsewhere, with a warning.

### Known gaps in step 2

- Helper lines are left out, with a warning: guide lines that bend the rows of a fill or ripple (4 fonts come out visibly different: more
  thread, straight rows) and pattern lines that add needle points (3 fonts; the thread is the same, some needle points are missing).
- Ripples between two or more lines are taken apart into single lines, with a warning.
- Fonts whose satins Ink/Stitch routes itself (`auto_satin`) keep the order they were drawn in: up to 4% less thread.
- The rest is within 2.5%. One very large font took Ink/Stitch too long to sew for a comparison.

## Decisions

- **Plugins are programs, not libraries.** Any language works, a crash can't take the converter down, and a plugin can have its own license.
- **A font is its own kind of document**: letters are small designs with an advance, plus kerning. Text can be set from any font we can read.
- **A writer refuses rather than guesses.** If something doesn't fit, the conversion stops before writing, unless told otherwise.
- **License:** MIT or Apache 2.0, so anyone can contribute and build on it.
