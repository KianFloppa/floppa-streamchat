#!/usr/bin/env python3
"""Fails if a string literal in the UI code contains emoji or symbol glyphs (arrows, stars, check marks).
They don't look the same on every PC, so the app draws its icons with lines instead.
Emoji inside chat messages are fine: they come from chat, not from our strings."""
import pathlib, re, sys
ROOT = pathlib.Path(__file__).resolve().parent.parent
BAD = re.compile(r"[←-⇿⌀-⏿─-➿⬀-⯿\U0001F000-\U0001FAFF]")
problems = []
for f in ["src/app.rs", "src/split.rs", "src/layout.rs"]:
    for n, line in enumerate((ROOT / f).read_text(encoding="utf-8").splitlines(), 1):
        for lit in re.findall(r'"((?:[^"\\]|\\.)*)"', line):
            if BAD.search(lit):
                problems.append(f"{f}:{n}: {lit}")
if problems:
    print("symbol glyphs in UI text:\n" + "\n".join(problems))
    sys.exit(1)
print("glyph check ok")
