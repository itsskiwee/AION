#!/usr/bin/env python3
"""Convert `AION: TEMPLATE ...` serial lines into a Rust template table."""
import re
import sys
from pathlib import Path

line_re = re.compile(r"AION: TEMPLATE word=([a-z ]+) samples=(\d+) pcm=([0-9a-fA-F]+)")
words = {
    "aion", "open", "close", "notes", "files", "clock", "monitor", "settings",
    "volume", "up", "down", "louder", "quieter", "mute", "yes", "no", "cancel",
    "stop", "status", "network", "help", "read", "restart", "shutdown", "open notes",
}
records = []
for line in sys.stdin:
    match = line_re.search(line)
    if not match:
        continue
    word, count_text, hex_text = match.groups()
    if word not in words:
        raise SystemExit(f"unknown word: {word}")
    if len(hex_text) != int(count_text) * 4:
        raise SystemExit(f"sample count does not match serial payload for {word}")
    samples = [int(hex_text[i:i + 4], 16) for i in range(0, len(hex_text), 4)]
    samples = [n - 65536 if n >= 32768 else n for n in samples]
    records.append((word, samples))

if not records:
    raise SystemExit("no AION: TEMPLATE lines found on stdin")
target = Path("crates/aion-ml/src/templates.rs")
with target.open("w", encoding="utf-8") as out:
    out.write("//! Owner-recorded offline keyword templates.\n")
    out.write("pub const TEMPLATES: &[(&str, &[i16])] = &[\n")
    for word, samples in records:
        out.write(f'    ("{word}", &[\n')
        for start in range(0, len(samples), 16):
            out.write("        " + ", ".join(map(str, samples[start:start + 16])) + ",\n")
        out.write("    ]),\n")
    out.write("];\n")
print(f"wrote {len(records)} template(s) to {target}")
