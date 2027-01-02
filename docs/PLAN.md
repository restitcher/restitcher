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
| 7 | Bold Bobbin designs (`.vemb`), read and write; its maker agreed | **done**: about 490 objects in edited files come out as in the program itself; files of its own saved again sew the same. 143 designs from two other programs sewn by Bold Bobbin: 101 pass [the bar](PLUGINS.md#the-bar) (72 of the 96 it was tuned on, 29 of 47 others), and in the rest all shapes are there but some areas get more or less thread, or a thread isn't cut. 13 files sewn by Ink/Stitch: the stitches lie on 88 to 99% of the same area and run the same way within 2 to 6 degrees; most have small areas with less thread, because each program underlays in its own way (see below) |
| 8 | An app: drop a file, choose a format, done. Plugins are added by dropping them on the same window | **done**: its tests press the real buttons with the real plugins on Linux and Windows; started on macOS and Linux |
| 9 | Fonts for Bold Bobbin (`.bbf`), read and write; outlines for ZigZag (`.ttf`) | **done**, see [fonts](#step-9-fonts) |

### Step 9: fonts

**Bold Bobbin, read.** The 6 fonts that come with it, four texts each at 12, 20 and 200 mm: every part of every word lies where the program's own
text tool puts it, within 0.002 mm, with the pairs and joined letters (fi).

**Bold Bobbin, write.** Those 6 fonts written by us, three words each at 11, 20 and 180 mm, set and sewn by the program itself: stitch counts within
0.5%, the same cuts and jumps. Also all 140 fonts of Ink/Stitch written as `.bbf`, and one word
from each set by Bold Bobbin: in 136 every part is in its place within 0.25 mm (capitals as large as they were drawn; 120 of them within 0.1 mm).
The other 4: three Arabic ones, and one whose letters are plain stitches, which Bold Bobbin can't take.

- **Other forms of a letter** that a program puts in by itself (swashes, the joined forms of Arabic) are left out, with a warning. Arabic
  letters don't join.
- **Hebrew** runs to the left, numbers in it to the right: a word is set as Bold Bobbin and Ink/Stitch set it.
- **Plain stitches** in letters (3 fonts of Ink/Stitch have some) only go along with `--allow-loss`, and are left out.
- **Sizes:** a font can have other shapes for larger words. They are kept; Ink/Stitch has no place for them and gets the smallest.
- **Threads between letters** are Bold Bobbin's choice: it leaves jumps of up to 10 mm uncut, also in its own fonts.
- **One color:** Bold Bobbin sews a text in one color, letter by letter. Fonts with several colors lose them, with a warning.
- **The license** stays in the font, and a font that may not be passed on says so when it is opened.

**ZigZag, write only.** ZigZag takes ordinary font files and makes the stitches itself, so a font gets there as outlines, widths and pairs, called
"NAME Restitched"; what the digitizer did stays behind, and the report says so. Fonts of single lines go there as single lines and are sewn as
running stitch. If a font has satins and also lines, the lines become narrow satins. A `.ttf` can't be opened: it has no stitches in it.

### Known gaps in step 7

- **Lettering** is read as the satins and fills it is made of, not as text that can be typed over.
- **Pixel fills, stipple and other special fills** become plain fills elsewhere, with a warning.
- **Text and applique:** applique is written back as one object if its three steps are still next to each other. Text is written as shapes.
- **Satins drawn as one outline** have the same limits as in step 6.
- **Slanted and jagged satins:** Bold Bobbin measures the spacing along the longer side, every tooth of it. We convert it both ways, so the number there
  can differ from the one in the other program, for the same amount of thread. In one satin that is straight in one place and slanted in another, one
  number can't be right everywhere.
- **Underlay in narrow shapes** goes up to the edge, because Bold Bobbin would walk there and back between its parts, with several times the thread.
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
  It also never makes a satin wider by more than a tenth on each side, whatever the number says: where more was asked for, the sides are moved.
- **Spacing in a satin:** ZigZag measures it along the longer side, from rung to rung. We convert it both ways, so the number in ZigZag can
  differ from the one in the other program, for the same amount of thread. In one column that is straight in one place and slanted in
  another, one number can't be right everywhere: some parts come out a little denser, others a little more open.
- **Special stitches** (such as cross stitch, sketch and gradient) become plain fills or lines elsewhere, with a warning.

### Known gaps in step 2

- Helper lines are left out, with a warning: guide lines that bend the rows of a fill or ripple (4 fonts come out visibly different: more
  thread, straight rows) and pattern lines that add needle points (3 fonts; the thread is the same, some needle points are missing).
- Ripples between two or more lines are taken apart into single lines, with a warning.
- Fonts whose satins Ink/Stitch routes itself (`auto_satin`) keep the order they were drawn in: up to 4% less thread.
- The rest is within 2.5%. One very large font took Ink/Stitch too long to sew for a comparison.

## Decisions

- **Plugins are programs, not libraries.** Any language works, a crash can't take the converter down, and a plugin can have its own license.
  A web page can't start programs, so there the three plugins of this project are built in; they get the same questions in the same words, and work in a
  second copy of the page's program, so a crash still can't take the window down.
- **A font is its own kind of document**: letters are small designs with an advance, plus kerning. Text can be set from any font we can read.
- **A writer refuses rather than guesses.** If something doesn't fit, the conversion stops before writing, unless told otherwise.
- **License:** MIT or Apache 2.0, so anyone can contribute and build on it.
