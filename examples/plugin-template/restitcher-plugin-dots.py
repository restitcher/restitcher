#!/usr/bin/env python3
"""A complete, read-only plugin in 40 lines. Copy it and replace `read`.

The example format is a text file: a color, then one "x y" per line in inches with y up. It becomes one running line.
Try it:  restitcher --plugin restitcher-plugin-dots.py inspect sample.dots
"""
import json
import sys

INFO = {
    "contract": 1,
    "id": "dots",
    "name": "Dots (example)",
    "version": "1.0",  # for people, when something goes wrong
    "extensions": [".dots"],
    "reads": {"design": ["run"]},
    "writes": {},  # empty = read-only
}


def read(file):
    with open(file, encoding="utf-8") as f:
        color, *lines = [line.strip() for line in f if line.strip()]
    points = [tuple(float(v) * 25.4 for v in line.split()) for line in lines]  # inches to mm
    path = " L ".join(f"{round(x, 4)},{round(-y, 4)}" for x, y in points)  # y points down
    return {
        "format": "embroidery-intent", "version": "1.0.0", "kind": "design",
        "source": {"format": "dots"},
        "palette": [{"id": "t1", "hex": color.lower()}],
        "objects": [{"id": "line", "type": "run", "thread": "t1", "path": "M " + path,
                     "stitch": {"length_mm": 2.5}, "guessed": ["stitch.length_mm"]}],
        "warnings": [],
    }


if __name__ == "__main__":
    try:
        if sys.argv[1] == "info":
            print(json.dumps(INFO))
        elif sys.argv[1] == "read":
            print(json.dumps(read(sys.argv[-1])))
        else:
            sys.exit("this plugin is read-only")
    except (OSError, ValueError) as e:
        sys.exit(str(e))
