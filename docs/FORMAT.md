# The embroidery intent format, version 1

What the digitizer meant (shapes, stitch types, settings, order), so a design or font made in one program can be opened in another.
Schema: `crates/format/schema/embroidery-intent-v1.schema.json`. Example: `tests/synthetic/shapes.intent.json`.

## Rules every reader and writer follows

1. **Units.** Millimetres and degrees. x right, y **down**. The origin can be anywhere, and a reader doesn't move the design. `hoop_center` (since 1.1)
   is the middle of the hoop, for a design that was put somewhere else on purpose. Missing means that the design is in the middle, wherever it
   is drawn. A writer keeps the place, or warns (`place-lost`).
2. **Write the defaults out.** Programs have different defaults, so a reader stores the value that would be used, not "missing".
   Missing means the reader doesn't know.
3. **Automatic stays automatic.** `{"auto": true, "value": 0.41, "scale": 0.9}`: `value` is what the source program came to, `scale` its
   adjustment. A writer without auto uses `value` and warns. `"underlay": "auto"` never becomes no underlay: a writer picks a plain one and warns.
4. **Say what was guessed.** `guessed: ["rails", "stitch.spacing_mm"]` lists fields the file doesn't store and the reader worked out.
5. **Never drop anything silently.** Settings only one program has go under `ext.<program>`. A writer uses its own `ext` block, ignores
   the others and warns when something is `changed` or `lost`.
6. **No keys inside.** If a file needs a key and the user gave none, the reader stops and says so (`protected-file`). Copy-protected fonts
   and designs from a shop stay closed.

## Numbers that programs define differently

| Field | Meaning here |
|---|---|
| `spacing_mm`, satin | distance between two stitches landing on the **same** rail (peak to peak) |
| `spacing_mm`, fill | distance between neighboring rows, counting every row. Some programs count every second one: their 0.40 is 0.20 here |
| `angle_deg` | direction of the rows; 0 = horizontal, positive = **counterclockwise as you see it** |
| `pull_mm` | added **per side**: `[first rail, second rail]`; for fills `[row start, row end]`. `pull_percent` = of the width, per side |
| `spacing_end_mm`, fill | `spacing_mm` is the distance where the rows start, this is where they end; in between it grows evenly with every millimeter. They start on the side at `angle_deg` + 90: the top for 0, the left for 90. With `rows: "round"` they start in the middle. A program with even rows only uses `(end - start) / ln(end / start)`, which takes the same number of rows |
| `split_mm` | longest satin stitch before it is split |
| `short_stitch_inset` | 0 to 1, share of the width |
| underlay `inset_mm` | distance from the edge inward |
| `stagger` | rows until the needle points line up again |

## Objects (in sewing order)

- **satin**, one of three shapes:
  - `rails`: two paths, both in sewing direction. Two closed paths make a ring.
  - `center` + `width_mm`: a line with a constant width.
  - `outline`: a shape sewn as satin without rails. Not every writer can turn this into rails. `rungs` can say which way the stitches cross it.
  - `rungs`: optional lines `[point on rail 1, point on rail 2]` that set the stitch direction. Between rungs both rails are walked evenly.
    A program that sews from point to point instead, where both rails have the same number of points, says that with rungs.
- **fill**: `areas`, each an `outline` with its own `holes`. `stitch.rows` says how the rows lie. The names describe what is sewn, because
  programs use the word "contour" for two different things:
  - `straight`
  - `rings`: along the edge, ring inside ring (contour fill in Ink/Stitch)
  - `round`: circles or a spiral around the middle, cut off at the edge (circular fill in Ink/Stitch)
  - `bent`: from one end to the other, bending with the edge on both sides
  - missing: something else, see `ext`
  `guide` instead: a line, and every row is a copy of it, moved over (guided fill in Ink/Stitch). If the source has the finished
  lines, they are in `objects`; the core gives those to every writer that can't follow a line.
- **run**: `path`, with `repeats` and `bean`.
- **manual**: `points`, every one a needle point.
- **lettering**: `text` (words, font, height, spacing, baseline) **and** `objects` with the finished shapes. A writer that has the font
  can use the text; every other writer uses the shapes and warns.
- **motif**: a small drawing repeated along a `path` or over `areas`. `motif` has the drawing once (`path`, as large as it is sewn, around 0,0,
  for a line that runs to the right) and `step_mm`; for areas also `row_mm`, `shift_mm` (every second row), `angle_deg` and `cut` (at the edge, or
  whole motifs only). Like lettering it **also** has the finished lines in `objects`, for every writer without motifs.

All: `entry` / `exit` points, `after` (`auto`, `sew`, `jump`, `trim`, `stop`), `group`, `underlay` (a list with its settings, or `"auto"`).
Paths are SVG path data with absolute M, L, C, Z, one subpath each.

## Fonts

`kind: "font"` has a `font` instead of `objects`. Each glyph is a small design on its own: origin at the left end of the baseline.
`height_mm` is the capital height all numbers belong to; scale everything (also kerning) by `wanted height / height_mm`.

- `advance_mm` per glyph, plus `letter_spacing_mm` that is always added between letters
- `kerning`: `left`, `right`, `mm` (minus = closer). Two letters with a space between them are not a pair;
  a font can have pairs with the space itself (`" "`).
- `layer` on an object: a word is sewn layer by layer, all of 0 before 1, so a word in three colors changes color twice instead of after every
  part of every letter. Only for fonts drawn for it; missing = 0.
- `direction`: `rtl` for letters that run to the left, such as Hebrew. `left` and `right` in `kerning` are still first and second as typed.
- `variant` for alternates, `from_height_mm` for a version made for larger sizes
- `min_height_mm`, `max_height_mm`, `line_mm`, `space_mm`, `license`, `based_on`

## Versions

Later 1.x versions only add optional fields, so old files keep working. A program that meets a file from a later version leaves out the fields
it doesn't know and says so (`newer-field`). A new kind of object it can't read stops it.

## Harder kinds of stitching

Tried with at least one file each: read, sewn, passed on to another program and sewn again.

| Kind | How it is stored | What a program without it gets |
|---|---|---|
| Applique | ordinary objects: placement line, tack-down line, cover (satin or fill), with `after: "stop"` before the fabric goes on and before it is trimmed | everything. A program without stops changes to the same color instead, which also stops the machine |
| Several colors in one letter | every object of a glyph has its own `thread`, and a `layer` for the order in words | everything |
| Zigzag line | satin with `center` and `width_mm`, `underlay: []` | everything |
| Satin with parallel lines | `stitch.pattern: "parallel"`: straight across, a step along the side, straight back. `spacing_mm` is the distance between two lines | a zigzag with that spacing: just as even, with more thread |
| Rows that spread out | `spacing_mm` and `spacing_end_mm` | even rows, same amount of thread |
| Rings, round and bent rows | `stitch.rows` | straight rows |
| Motif | `motif` and the finished lines | the finished lines |
| Rows that follow a line | `guide`, and the finished lines if they are known | the finished lines, or straight rows |
| Color blend | `ext`; `thread` is its first color | one color |
| Cross stitch, meander, tartan, ripple | `ext` | a plain fill or line |
| Sequins, chenille | not yet | |
