#!/usr/bin/env python3
"""Generate docs/model-comparison.svg from docs/models-benchmark.json.

Run whenever a speech-to-text model is added, replaced or re-benchmarked:

    python3 scripts/render-model-chart.py [data.json] [out.svg]

Winners, grouping, sorting, bar scales, column widths and the image height are
all derived from the data. Models are grouped by "mode" and sorted by WER.
A metric that has not been measured yet may be null; it is drawn as a dash.
The output is static SVG (no scripts, web fonts or foreignObject), so GitHub
renders it as is. Python standard library only.
"""

import html
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DATA_PATH = ROOT / "docs" / "models-benchmark.json"
OUT_PATH = ROOT / "docs" / "model-comparison.svg"

# One opaque dark surface, readable on both GitHub themes.
SURFACE, TILE, BORDER, RULE = "#141a24", "#1c2431", "#3a4557", "#2a3444"
INK, INK_2, INK_3 = "#f4f7fb", "#c3ccd9", "#98a4b5"
TRACK = "#263041"

# mode -> (mark color, group heading, explanation), in display order.
# The three colors are checked for color-blind separation on SURFACE.
MODES = {
    "offline": ("#00a888", "Offline", "private and free, audio never leaves your computer"),
    "cloud_zdr": ("#338ced", "Cloud, zero data retention", "provider keeps no audio (ZDR)"),
    "cloud": ("#e76624", "Cloud, standard", "provider's normal data policy applies"),
}
UNKNOWN_COLOR = "#8a94a3"

LANGS = [("en", "EN"), ("de", "DE"), ("es", "ES"), ("mixed", "Mixed")]
RATING = {"great": 3, "good": 2, "limited": 1, "none": 0}

METRICS = ["pricePerHour", "p50Seconds", "werPct"]  # lower is better for all

# Layout
W, PAD, GAP = 960, 32, 24
INNER = W - 2 * PAD
MODEL_W, LANG_W = 254, 47
GROUP_H, ROW_H = 38, 50


# --- text ------------------------------------------------------------------

def text_width(s, size, bold=False):
    """Conservative width estimate (Helvetica-like advances, rounded up)."""
    total = 0.0
    for c in str(s):
        if c in "iljI.,:;'|!·":
            total += 0.30
        elif c in "ftr()-[] /":
            total += 0.37
        elif c in "mwMW%@":
            total += 0.92
        elif ord(c) > 0x2E80:
            total += 1.05
        elif c.isupper() or c in "&+–—":
            total += 0.72
        else:
            total += 0.58
    return total * size * (1.06 if bold else 1.0)


def fit(s, size, max_w, bold=False, min_size=11):
    """Shrink, then ellipsize, so that text never leaves its box."""
    s = str(s)
    while size > min_size and text_width(s, size, bold) > max_w:
        size -= 0.5
    if text_width(s, size, bold) > max_w:
        while s and text_width(s + "…", size, bold) > max_w:
            s = s[:-1]
        s = s.rstrip() + "…"
    return s, size


def text(x, y, s, size=12, fill=INK_2, weight=400, anchor="start"):
    return (f'<text x="{x:.1f}" y="{y:.1f}" font-size="{size:g}" font-weight="{weight}" '
            f'fill="{fill}" text-anchor="{anchor}">{html.escape(str(s))}</text>')


def text_pair(x, y, s, size, weight, note, note_size, gap=8):
    """A label and a muted note; the renderer places the note, so the gap is exact."""
    tail = (f'<tspan dx="{gap}" font-size="{note_size:g}" font-weight="400" '
            f'fill="{INK_3}">{html.escape(str(note))}</tspan>') if note else ""
    return text(x, y, s, size, INK, weight).replace("</text>", tail + "</text>")


def rect(x, y, w, h, r, fill, extra=""):
    return (f'<rect x="{x:.1f}" y="{y:.1f}" width="{w:.1f}" height="{h:.1f}" '
            f'rx="{r:g}" fill="{fill}"{extra}/>')


def dot(x, y, r, fill, extra=""):
    return f'<circle cx="{x:.1f}" cy="{y:.1f}" r="{r:g}" fill="{fill}"{extra}/>'


def rule(y):
    return f'<line x1="{PAD}" y1="{y:.1f}" x2="{W - PAD}" y2="{y:.1f}" stroke="{RULE}"/>'


# --- data ------------------------------------------------------------------

def color_of(m):
    return MODES.get(m["mode"], (UNKNOWN_COLOR,))[0]


def label_of(m, key):
    v = m.get(key)
    if v is None:
        return "–"
    if key == "pricePerHour":
        return m.get("priceLabel") or ("Free" if v == 0 else f"${v:.2f}")
    return f"{v:.2f} s" if key == "p50Seconds" else f"{v:.2f}%"


def best(models, key):
    """All models tied for the lowest measured value."""
    known = [m for m in models if m.get(key) is not None]
    low = min((m[key] for m in known), default=None)
    return [m for m in known if m[key] == low]


def fit_names(tied, size, max_w, bold=False):
    """First tied model plus "+n"; only the name is ever shortened."""
    extra = f" +{len(tied) - 1}" if len(tied) > 1 else ""
    s, size = fit(tied[0]["name"], size, max_w - text_width(extra, size, bold), bold)
    return s + extra, size


def rating(m, lang):
    return RATING[m["languages"].get(lang, "none")]


def check(models):
    if not models:
        raise SystemExit("models-benchmark.json lists no models")
    for m in models:
        missing = [k for k in ("name", "mode", "languages") if k not in m]
        if missing:
            raise SystemExit(f"{m.get('name', m)}: missing {', '.join(missing)}")
        bad = [v for v in m["languages"].values() if v not in RATING]
        if bad:
            raise SystemExit(f"{m['name']}: unknown language rating {bad[0]!r}")


# --- sections --------------------------------------------------------------

def tiles(models, y):
    """Four winner tiles. Price, speed and accuracy also name the best model on
    the other side of the offline/cloud divide."""
    gap, h = 12, 142
    w = (INNER - 3 * gap) / 4
    cards = []
    for title, key in (("Lowest price", "pricePerHour"), ("Fastest", "p50Seconds"),
                       ("Most accurate", "werPct")):
        top = best(models, key)
        if not top:
            cards.append((title, "–", "", "Not measured yet", None))
            continue
        top_offline = top[0]["mode"] == "offline"
        others = best([m for m in models if (m["mode"] == "offline") != top_offline], key)
        unit = {"pricePerHour": "per hour" if top[0][key] else "",
                "p50Seconds": "median", "werPct": "word errors"}[key]
        second = ("Best in the cloud" if top_offline else "Best offline", others, key) if others else None
        cards.append((title, label_of(top[0], key), unit, top, second))
    full = [m for m in models if all(rating(m, k) == 3 for k, _ in LANGS)]
    cheap = best(full, "pricePerHour")
    cards.append(("EN, DE, ES and mixed", f"{len(full)} of {len(models)}", "models",
                  "Excellent in all four",
                  ("Cheapest of these", cheap, "pricePerHour") if cheap else None))

    out = []
    for i, (title, value, unit, who, second) in enumerate(cards):
        x = PAD + i * (w + gap)
        ix, iw = x + 16, w - 32
        out.append(rect(x, y, w, h, 10, TILE))
        out.append(text(ix, y + 25, title, 12.5, INK_2, 600))
        out.append(text_pair(ix, y + 58, value, 28, 700, unit, 12))
        if isinstance(who, list):
            s, size = fit_names(who, 13.5, iw - 15, True)
            out.append(dot(ix + 4, y + 75.5, 4, color_of(who[0])))
            out.append(text(ix + 15, y + 80, s, size, INK, 600))
        else:
            s, size = fit(who, 13.5, iw, True)
            out.append(text(ix, y + 80, s, size, INK, 600))
        if second:
            caption, tied, key = second
            value = label_of(tied[0], key)
            out.append(f'<line x1="{ix:.1f}" y1="{y + 94}" x2="{ix + iw:.1f}" y2="{y + 94}" stroke="{BORDER}"/>')
            out.append(text(ix, y + 111, caption, 11, INK_3))
            s, size = fit_names(tied, 12, iw - 15 - 8 - text_width(value, 12, True))
            out.append(dot(ix + 4, y + 124, 3.5, color_of(tied[0])))
            out.append(text(ix + 15, y + 128, s, size, INK_2))
            out.append(text(ix + iw, y + 128, value, 12, INK, 600, "end"))
    return out, y + h


def table(models, y):
    """Aligned table in which every metric cell carries its own bar."""
    langs_x = W - PAD - LANG_W * len(LANGS)
    metrics_x = PAD + MODEL_W
    value_w = [max(text_width(label_of(m, k), 13, True) for m in models) + 10 for k in METRICS]
    # Equal bar lengths in all columns, whatever the value labels need.
    bar_w = (langs_x - metrics_x - GAP * len(METRICS) - sum(value_w)) / len(METRICS)
    cols, x = [], metrics_x
    for k, vw in zip(METRICS, value_w):
        peak = max((m[k] for m in models if m.get(k) is not None), default=0) or 1
        cols.append((k, x, vw, peak))
        x += vw + bar_w + GAP

    out = [text(PAD, y + 12, "Model", 12, INK, 600)]
    heads = [("Price", "$ per hour"), ("Speed", "median wait"), ("Word error rate", "")]
    for (_, x, _, _), (head, sub) in zip(cols, heads):
        out.append(text_pair(x, y + 12, head, 12, 600, sub, 11, 6))
    for i, (_, head) in enumerate(LANGS):
        out.append(text(langs_x + (i + 0.5) * LANG_W, y + 12, head, 12, INK, 600, "middle"))
    y += 24

    winners = {k: [id(m) for m in best(models, k)] for k in METRICS}
    order = list(MODES) + sorted({m["mode"] for m in models} - set(MODES))
    for mode in order:
        rows = [m for m in models if m["mode"] == mode]
        if not rows:
            continue
        rows.sort(key=lambda m: (m.get("werPct") is None, m.get("werPct") or 0, m["name"]))
        color, head, note = MODES.get(mode, (UNKNOWN_COLOR, mode.replace("_", " ").capitalize(), ""))
        out.append(rule(y))
        out.append(dot(PAD + 5, y + 21, 5, color))
        out.append(text_pair(PAD + 18, y + 25.5, head, 13, 700, note, 12))
        y += GROUP_H
        for m in rows:
            mid = y + ROW_H / 2 - 4
            avail = MODEL_W - 18 - 16
            s, size = fit(m["name"], 14, avail, True)
            room = avail - text_width(s, size, True) - 8
            p, psize = fit(m.get("provider", ""), 12, room) if room > 36 else ("", 12)
            out.append(text_pair(PAD + 18, mid - 2, s, size, 600, p, psize))
            s, size = fit(m.get("bestFor", ""), 12, avail)
            out.append(text(PAD + 18, mid + 15, s, size, INK_2))

            for k, x, vw, peak in cols:
                v, label = m.get(k), label_of(m, k)
                won = id(m) in winners[k]
                if won:
                    out.append(rect(x - 7, mid - 11, text_width(label, 13, True) + 14, 22, 6,
                                    color, f' fill-opacity="0.2" stroke="{color}"'))
                out.append(text(x, mid + 4.5, label, 13, INK if won else INK_2, 700 if won else 500))
                if v is not None:
                    bx = x + vw + 4
                    full = bar_w - 4
                    out.append(rect(bx, mid - 4, full, 8, 4, TRACK))
                    if v > 0:
                        out.append(rect(bx, mid - 4, max(8, full * v / peak), 8, 4, color))

            for i, (k, _) in enumerate(LANGS):
                cx, n = langs_x + (i + 0.5) * LANG_W, rating(m, k)
                if n == 0:
                    out.append(text(cx, mid + 4.5, "None", 12, INK_3, 500, "middle"))
                    continue
                out.extend(pips(cx, mid, n))
            y += ROW_H
        y += 4
    out.append(rule(y))
    return out, y


def pips(cx, cy, n):
    return [dot(cx + (j - 1) * 10, cy, 3.5, INK) if j < n else
            dot(cx + (j - 1) * 10, cy, 3, "none", f' stroke="{INK_3}"') for j in range(3)]


def footer(data, y):
    b = data.get("benchmark", {})
    out, x = [], PAD
    for n, label in ((3, "Excellent"), (2, "Good"), (1, "Limited")):
        out.extend(pips(x + 14, y + 20, n))
        out.append(text(x + 32, y + 24, label, 12, INK_2))
        x += 32 + text_width(label, 12) + 20
    out.append(text(W - PAD, y + 24, "Shorter bars are better. Outlined values are the best in their column.",
                    12, INK_2, anchor="end"))
    notes = []
    if b.get("words"):
        notes.append(f"One wrong word in {b['words']:,} is {100 / b['words']:.2f}%, so small accuracy gaps are only a few words.")
    notes.append(f"Updated {data.get('updated', '')}")
    out.append(text(PAD, y + 46, notes[0] if len(notes) > 1 else "", 12, INK_3))
    out.append(text(W - PAD, y + 46, notes[-1], 12, INK_3, anchor="end"))
    return out, y + 46


def build_svg(data):
    models = data["models"]
    check(models)
    b = data.get("benchmark", {})
    how = []
    if b.get("clips"):
        how.append(f"{b['clips']} real dictation clips ({b['minutes']:g} min, {b['words']:,} words)")
    if b.get("hardware"):
        how.append(f"offline on {b['hardware']}")
    if b.get("cloudRoute"):
        how.append(f"cloud via {b['cloudRoute']}")

    body = [text(PAD, 46, "Speech-to-text models compared", 23, INK, 700)]
    s, size = fit(", ".join(how), 13, INNER)
    body.append(text(PAD, 69, s, size, INK_3))
    part, y = tiles(models, 90)
    body += part
    part, y = table(models, y + 28)
    body += part
    part, y = footer(data, y)
    body += part
    height = round(y + 24)

    desc = "; ".join(
        f"{m['name']}: {label_of(m, 'pricePerHour')} per hour, {label_of(m, 'p50Seconds')} median, "
        f"{label_of(m, 'werPct')} word error rate, "
        + ", ".join(f"{head} {m['languages'].get(k, 'none')}" for k, head in LANGS)
        for m in models)
    return "\n".join([
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{height}" '
        f'viewBox="0 0 {W} {height}" role="img" aria-labelledby="title desc" '
        'font-family="-apple-system, BlinkMacSystemFont, \'Segoe UI\', Helvetica, Arial, sans-serif" '
        'style="font-variant-numeric: tabular-nums">',
        '<title id="title">Speech-to-text models compared by price, speed, accuracy and language</title>',
        f'<desc id="desc">{html.escape(desc)}</desc>',
        rect(0.5, 0.5, W - 1, height - 1, 14, SURFACE, f' stroke="{BORDER}"'),
        *body, "</svg>", ""])


def main():
    src = Path(sys.argv[1]) if len(sys.argv) > 1 else DATA_PATH
    dst = Path(sys.argv[2]) if len(sys.argv) > 2 else OUT_PATH
    data = json.loads(src.read_text(encoding="utf-8"))
    dst.write_text(build_svg(data), encoding="utf-8")
    print(f"Wrote {dst} ({len(data['models'])} models)")


if __name__ == "__main__":
    main()
