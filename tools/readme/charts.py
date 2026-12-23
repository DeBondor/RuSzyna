# SPDX-License-Identifier: MPL-2.0
"""Draws the charts of README.md into docs/charts.

    python tools/readme/charts.py            writes them
    python tools/readme/charts.py --check    says whether the ones there are up to date

Coverage is counted from the column "Status" in docs/PARITY.md. The other numbers are in docs/charts/measured.json and
docs/charts/cost.json, with where they come from.
"""
import json
import re
import sys
from html import escape
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "docs" / "charts"
WIDTH = 880
STYLE = """<style>
:root{--bg:#fff;--fg:#1f2328;--muted:#59636e;--track:#e4e8ec;--s1:#0a3069;--s2:#0969da;--s3:#80ccff}
@media(prefers-color-scheme:dark){:root{--bg:#0d1117;--fg:#e6edf3;--muted:#9198a1;--track:#2a313c;--s1:#cae8ff;--s2:#4493f8;--s3:#1f4f99}}
text{font:14px -apple-system,BlinkMacSystemFont,"Segoe UI",sans-serif;font-variant-numeric:tabular-nums;fill:var(--fg)}
.m{fill:var(--muted);font-size:13px}.h{font-size:16px;font-weight:600}.e{text-anchor:end}
</style>"""


def text(x, y, words, kind=""):
    return f'<text x="{x:g}" y="{y:g}"' + (f' class="{kind}"' if kind else "") + f">{escape(str(words))}</text>"


def bar(x, y, width, colour, height=10):
    return f'<rect x="{x:g}" y="{y:g}" width="{max(width, 0):.1f}" height="{height}" rx="2" fill="var(--{colour})"/>'


def stacked(x, y, width, parts, height=10):
    """Parts of a whole side by side, two pixels apart. `parts` are pairs of a number and a colour."""
    whole = sum(n for n, _ in parts)
    shown = [(n, colour) for n, colour in parts if n]
    room = width - 2 * (len(shown) - 1)
    out = []
    for n, colour in shown:
        out.append(bar(x, y, room * n / whole, colour, height))
        x += room * n / whole + 2
    return "".join(out)


def picture(height, title, description, body):
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {WIDTH} {height}" role="img" aria-labelledby="t d">\n'
        f'<title id="t">{escape(title)}</title>\n<desc id="d">{escape(description)}</desc>\n{STYLE}\n'
        f'<rect width="{WIDTH}" height="{height}" fill="var(--bg)"/>\n' + "\n".join(body) + "\n</svg>\n"
    )


def features():
    """The features of docs/PARITY.md by area: how many work in the window, are done, are part done, are open."""
    areas, area = {}, None
    for line in (ROOT / "docs" / "PARITY.md").read_text(encoding="utf-8").splitlines():
        if line.startswith("#"):
            found = re.match(r"### 4\.\d+ (.+)", line)
            area = found.group(1) if found else None
        elif area and line.startswith("|") and not re.match(r"^\|[ :|-]+\|$", line):
            cells = [cell.strip() for cell in line.strip("|").split("|")]
            if cells[0] == "Feature":
                continue
            status = cells[-1]
            kind = 0 if "works in the window" in status else 1 if status.startswith("done") else 2 if status.startswith("part done") else 3
            areas.setdefault(area, [0, 0, 0, 0])[kind] += 1
    return areas


COLOURS = ["s1", "s2", "s3", "track"]


def coverage():
    areas = features()
    total = [sum(counts[i] for counts in areas.values()) for i in range(4)]
    names = ["work in the window", "written, not joined yet", "written in part", "open"]
    body = [text(0, 20, f"{total[0] + total[1]} of {sum(total)} features are written, {total[0]} of them work in the window", "h")]
    body.append(stacked(0, 36, WIDTH, list(zip(total, COLOURS)), 14))
    x = 0
    for n, name, colour in zip(total, names, COLOURS):
        body += [bar(x, 67, 10, colour), text(x + 16, 77, f"{n} {name}", "m")]
        x += 16 + 7 * len(f"{n} {name}") + 24
    y = 118
    body += [text(330, y - 14, "of all features in the area", "m"), text(790, y - 14, "written", "m e"), text(WIDTH, y - 14, "of", "m e")]
    for area, counts in areas.items():
        body += [text(0, y + 10, area), stacked(330, y, 390, list(zip(counts, COLOURS)))]
        body += [text(790, y + 10, counts[0] + counts[1], "e"), text(WIDTH, y + 10, sum(counts), "m e")]
        y += 27
    said = ", ".join(f"{n} {name}" for n, name in zip(total, names))
    return picture(y, "Coverage of the features of MaSzyna", f"Of {sum(total)} features: {said}.", body)


def physics(data):
    body = [text(0, 20, "Vehicle physics: the same as the C++ to the last bit", "h")]
    y = 48
    for row in data["rows"]:
        share = row["same"] / row["of"]
        percent = f"{int(share * 100000) / 1000:.3f} %" if share > 0.999 else f"{share * 100:.1f} %"
        body += [text(0, y + 10, row["name"]), bar(330, y, 270, "track"), bar(330, y, 270 * share, "s2"), text(675, y + 10, percent, "e")]
        body.append(text(WIDTH, y + 10, f"{row['same']:,} of {row['of']:,}", "m e"))
        y += 27
    said = "; ".join(f"{row['name']}: {row['same']:,} of {row['of']:,}" for row in data["rows"])
    return picture(y, "Vehicle physics compared with the C++", said, body)


def loading(data):
    most = max(row["files"][1] for row in data["rows"])
    scale = 420 / most
    body = [text(0, 20, "Reading a scenery: from its files and from the cache", "h")]
    body += [bar(0, 37, 10, "s3"), text(16, 47, "from the files, fastest to slowest run", "m"), bar(270, 37, 10, "s2"), text(286, 47, "from the cache", "m")]
    y = 72
    for row in data["rows"]:
        low, high = row["files"]
        body += [text(0, y + 11, row["name"]), text(310, y + 11, row["size"], "m e")]
        body += [bar(330, y - 2, low * scale, "s3"), f'<rect x="{330 + low * scale:g}" y="{y - 2}" width="{(high - low) * scale:g}" height="10" rx="2" fill="var(--s3)" opacity=".5"/>']
        body += [text(338 + high * scale, y + 7, f"{low}–{high} s", "m"), bar(330, y + 10, row["cache"] * scale, "s2"), text(338 + row["cache"] * scale, y + 20, f"{row['cache']} s")]
        y += 40
    said = "; ".join(f"{row['name']}: {row['files'][0]} to {row['files'][1]} s from the files, {row['cache']} s from the cache" for row in data["rows"])
    return picture(y - 8, "Time to read a scenery", said, body)


def cost(data):
    areas = sorted(data["areas"], key=lambda area: -area["usd"])
    dollars, calls = sum(area["usd"] for area in areas), sum(area["calls"] for area in areas)
    tokens = sum(sum(area["tokens"]) for area in areas)
    most = areas[0]["usd"]
    body = [text(0, 20, f"≈ ${dollars:,.0f}", "h"), text(WIDTH, 20, f"{calls:,} calls · {tokens / 1e9:.1f} billion tokens · {data['from']} to {data['to']}", "m e")]
    body += [text(690, 50, "calls", "m e"), text(790, 50, "tokens", "m e"), text(WIDTH, 50, "cost", "m e")]
    y = 62
    for area in areas:
        body += [text(0, y + 10, area["name"]), bar(380, y, 240 * area["usd"] / most, "s2")]
        body += [text(690, y + 10, f"{area['calls']:,}", "m e"), text(790, y + 10, f"{sum(area['tokens']) / 1e6:,.0f} M", "m e"), text(WIDTH, y + 10, f"${area['usd']:,.0f}", "e")]
        y += 27
    said = "; ".join(f"{area['name']}: ${area['usd']:,.0f}" for area in areas)
    return picture(y, "Estimated cost by area of work", said, body)


def main():
    measured = json.loads((OUT / "measured.json").read_text(encoding="utf-8"))
    spent = json.loads((OUT / "cost.json").read_text(encoding="utf-8"))
    charts = {"coverage": coverage(), "physics": physics(measured["physics"]), "loading": loading(measured["loading"]), "cost": cost(spent)}
    old = []
    for name, drawn in charts.items():
        file = OUT / f"{name}.svg"
        if "--check" not in sys.argv:
            file.write_text(drawn, encoding="utf-8", newline="\n")
        elif not file.exists() or file.read_text(encoding="utf-8") != drawn:
            old.append(name)
    if old:
        sys.exit(f"out of date: {', '.join(old)}; run python tools/readme/charts.py")


if __name__ == "__main__":
    main()
