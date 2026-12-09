#!/usr/bin/env python3
"""Print an AppStream metainfo file whose <releases> block is generated from docs/CHANGELOG.md.

usage: metainfo-releases.py METAINFO.xml CHANGELOG.md   (writes the result to stdout)
Only dated "## [x.y.z] - YYYY-MM-DD" sections become releases ("Unreleased" is skipped). The newest
section's bullet lines become its <description>. With no dated section a placeholder from
Cargo.toml's version is emitted so the file stays valid in dev builds.
"""
import re
import sys
from xml.sax.saxutils import escape

meta, log = sys.argv[1], sys.argv[2]
text = open(log, encoding="utf-8").read()
sections = re.split(r"(?m)^## \[", text)[1:]
releases = []
for s in sections:
    m = re.match(r"([^\]]+)\](?: - (\d{4}-\d{2}-\d{2}))?", s)
    if not m or m.group(1).lower() == "unreleased" or not m.group(2):
        continue
    bullets = [re.sub(r"\s+", " ", b).strip() for b in re.findall(r"(?m)^- (.+(?:\n  .+)*)", s)]
    releases.append((m.group(1), m.group(2), bullets[:8]))
if not releases:
    ws = re.search(r'(?m)^version *= *"([^"]+)"', open("Cargo.toml", encoding="utf-8").read())
    releases = [(ws.group(1) if ws else "0.0.0", "1970-01-01", [])]
out = ["  <releases>"]
for i, (v, d, b) in enumerate(releases):
    attrs = f'version="{escape(v)}" date="{d}"'
    if i == 0 and b:
        out.append(f"    <release {attrs}>")
        out.append("      <description>")
        out.append("        <ul>")
        out += [f"          <li>{escape(x[:300])}</li>" for x in b]
        out.append("        </ul>")
        out.append("      </description>")
        out.append("    </release>")
    else:
        out.append(f"    <release {attrs}/>")
out.append("  </releases>")
xml = open(meta, encoding="utf-8").read()
xml, n = re.subn(r"(?s)  <releases>.*?</releases>", lambda _: "\n".join(out), xml)
if n != 1:
    sys.exit("metainfo template must contain exactly one <releases> block")
sys.stdout.write(xml)
