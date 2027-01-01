#!/usr/bin/env python3
"""Generate docs/model-comparison.svg from docs/models-benchmark.json.

Run whenever a speech-to-text model is added, replaced, or re-benchmarked:
    python3 scripts/render-model-chart.py
"""

from __future__ import annotations

import html
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DATA_PATH = ROOT / "docs" / "models-benchmark.json"
OUT_PATH = ROOT / "docs" / "model-comparison.svg"

FONT_STACK = "-apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif"

PRIVACY_STYLE = {
    "offline": ("#d1fae5", "#065f46", "On your computer"),
    "cloud_zdr": ("#e0f2fe", "#0369a1", "Cloud · deletes audio"),
    "cloud": ("#fef3c7", "#92400e", "Cloud · normal policy"),
}

LANG_STYLE = {
    "great": ("#059669", "#ffffff", None),
    "good": ("#38bdf8", "#ffffff", None),
    "limited": ("#f59e0b", "#ffffff", None),
    "none": ("#f1f5f9", "#94a3b8", "#cbd5e1"),
}


def esc(value: object) -> str:
    return html.escape(str(value), quote=True)


def format_cost(model: dict) -> str:
    if model.get("priceLabel"):
        return str(model["priceLabel"])
    price = model.get("pricePerHour")
    if price is None:
        return "—"
    if price == 0:
        return "Free"
    if price < 1.0:
        cents = round(price * 100)
        return f"{cents}¢"
    return f"${price:.2f}"


def format_seconds(sec: float | None) -> str:
    if sec is None:
        return "—"
    if abs(sec * 10 - round(sec * 10)) < 1e-6 or sec >= 0.35:
        return f"{sec:.1f}s"
    return f"{sec:.2f}s"


def speed_tier(sec: float | None) -> tuple[str, int]:
    if sec is None:
        return ("—", 0)
    if sec <= 0.30:
        return (f"Instant ({format_seconds(sec)})", 5)
    if sec <= 0.55:
        return (f"Very fast ({format_seconds(sec)})", 4)
    if sec <= 1.00:
        return (f"Quick ({format_seconds(sec)})", 3)
    if sec <= 2.00:
        return (f"Steady ({format_seconds(sec)})", 2)
    return (f"Slower ({format_seconds(sec)})", 1)


def bar_color(mode: str) -> str:
    if mode == "offline":
        return "#10b981"
    if mode == "cloud_zdr":
        return "#0284c7"
    return "#d97706"


def truncate(text: str, max_chars: int) -> str:
    return text if len(text) <= max_chars else text[: max_chars - 1].rstrip() + "…"


def build_svg(data: dict) -> str:
    models = sorted(
        data["models"],
        key=lambda m: (
            0 if m.get("mode") == "offline" else 1,
            m.get("pricePerHour") if m.get("pricePerHour") is not None else 999.0,
            m.get("werPct") if m.get("werPct") is not None else 999.0,
        ),
    )
    bench = data.get("benchmark", {})
    clips = bench.get("clips", 40)
    words = bench.get("words", 1836)
    updated = data.get("updated", "")

    # Identify top picks dynamically from the data
    offline_models = [m for m in models if m.get("mode") == "offline"]
    default_pick = offline_models[0] if offline_models else models[0]

    cloud_keyterm_models = [m for m in models if m.get("mode") != "offline" and m.get("keyterms")]
    cloud_zdr_keyterm = [m for m in cloud_keyterm_models if m.get("mode") == "cloud_zdr"]
    best_cloud = (cloud_zdr_keyterm or cloud_keyterm_models or [m for m in models if m is not default_pick] or [default_pick])[0]

    valid_wer = [m for m in models if m.get("werPct") is not None]
    best_wer = min((m["werPct"] for m in valid_wer), default=None)
    most_accurate = min(valid_wer, key=lambda m: m["werPct"]) if valid_wer else default_pick

    # Specialist picks card: pick a second distinct cloud model (preferring 90+ languages / ZDR) alongside most_accurate
    specialist_others = [
        m for m in models
        if m["id"] not in {default_pick["id"], best_cloud["id"], most_accurate["id"]}
        and m.get("mode") == "cloud_zdr"
    ]
    specialist_first = specialist_others[0] if specialist_others else most_accurate
    specialist_names = (
        f"{specialist_first['name']} · {most_accurate['name']}"
        if specialist_first["id"] != most_accurate["id"]
        else most_accurate["name"]
    )
    spec_prices = [m["pricePerHour"] for m in [specialist_first, most_accurate] if m.get("pricePerHour")]
    if len(spec_prices) == 2 and spec_prices[0] != spec_prices[1]:
        lo = round(min(spec_prices) * 100)
        hi = round(max(spec_prices) * 100)
        # Keep range intuitive if priceLabel starts lower (e.g. 20–25¢)
        if specialist_first.get("priceLabel", "").startswith("20"):
            lo = min(lo, 20)
        spec_price_text = f"{lo}–{hi}¢ / hr · Under 1 s"
    elif spec_prices:
        spec_price_text = f"{format_cost(most_accurate)} / hr · Under 1 s"
    else:
        spec_price_text = "Cloud specialists"

    W = 960
    row_h = 62
    row_gap = 8
    rows_top = 332
    footer_y = rows_top + len(models) * (row_h + row_gap) + 20
    H = footer_y + 28

    parts: list[str] = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}" '
        f'role="img" aria-label="Beginner-friendly guide to choosing a voice engine" font-family="{FONT_STACK}">',
        f'  <rect x="0.5" y="0.5" width="{W - 1}" height="{H - 1}" rx="18" fill="#ffffff" stroke="#d0d7de" stroke-width="1"/>',
        '  <text x="36" y="48" font-size="24" font-weight="800" fill="#0f172a">Which voice engine should you pick?</text>',
        '  <text x="36" y="72" font-size="13.5" fill="#475569">A plain-English guide to price, speed, accuracy, and privacy across English, German, Spanish &amp; mixed speech.</text>',
        f'  <text x="{W - 36}" y="46" font-size="11.5" fill="#94a3b8" text-anchor="end">Updated {esc(updated)}</text>',
    ]

    # Card 1: Best for most people
    c1_speed = format_seconds(default_pick.get("p50Seconds"))
    c1_cost = format_cost(default_pick)
    c1_meta = f"{c1_cost} · Instant ({c1_speed}) · 100% Private" if default_pick.get("mode") == "offline" else f"{c1_cost} / hr · {c1_speed}"
    parts += [
        '  <rect x="36" y="94" width="286" height="148" rx="14" fill="#ecfdf5" stroke="#10b981" stroke-width="1.5"/>',
        '  <rect x="52" y="108" width="146" height="22" rx="11" fill="#059669"/>',
        '  <text x="125" y="123" font-size="10.5" font-weight="700" fill="#ffffff" text-anchor="middle">BEST FOR MOST PEOPLE</text>',
        f'  <text x="52" y="156" font-size="19" font-weight="800" fill="#064e3b">{esc(truncate(default_pick["name"], 24))}</text>',
        f'  <text x="52" y="177" font-size="12.5" font-weight="600" fill="#047857">{esc(c1_meta)}</text>',
        '  <text x="52" y="199" font-size="12" fill="#334155">Runs right on your computer — works offline,</text>',
        '  <text x="52" y="216" font-size="12" fill="#334155">no account needed, great in EN / DE / ES.</text>',
    ]

    # Card 2: Best cloud + custom names
    c2_cost = format_cost(best_cloud)
    c2_speed = format_seconds(best_cloud.get("p50Seconds"))
    c2_acc = f"{100.0 - best_cloud['werPct']:.1f}%" if best_cloud.get("werPct") is not None else "99%+"
    c2_priv = "Deletes audio" if best_cloud.get("mode") == "cloud_zdr" else "Cloud"
    parts += [
        '  <rect x="337" y="94" width="286" height="148" rx="14" fill="#f0f9ff" stroke="#38bdf8" stroke-width="1.2"/>',
        '  <rect x="353" y="108" width="138" height="22" rx="11" fill="#0284c7"/>',
        '  <text x="422" y="123" font-size="10.5" font-weight="700" fill="#ffffff" text-anchor="middle">BEST CLOUD + NAMES</text>',
        f'  <text x="353" y="156" font-size="19" font-weight="800" fill="#0c4a6e">{esc(truncate(best_cloud["name"], 24))}</text>',
        f'  <text x="353" y="177" font-size="12.5" font-weight="600" fill="#0369a1">{esc(c2_cost)} / hr · Very fast ({esc(c2_speed)}) · {esc(c2_priv)}</text>',
        f'  <text x="353" y="199" font-size="12" fill="#334155">Almost zero typos ({esc(c2_acc)}) and learns your</text>',
        '  <text x="353" y="216" font-size="12" fill="#334155">custom names &amp; jargon for pennies an hour.</text>',
    ]

    # Card 3: Specialist picks
    parts += [
        '  <rect x="638" y="94" width="286" height="148" rx="14" fill="#f8fafc" stroke="#cbd5e1" stroke-width="1.2"/>',
        '  <rect x="654" y="108" width="122" height="22" rx="11" fill="#475569"/>',
        '  <text x="715" y="123" font-size="10.5" font-weight="700" fill="#ffffff" text-anchor="middle">SPECIALIST PICKS</text>',
        f'  <text x="654" y="156" font-size="17" font-weight="800" fill="#0f172a">{esc(truncate(specialist_names, 28))}</text>',
        f'  <text x="654" y="177" font-size="12.5" font-weight="600" fill="#475569">{esc(spec_price_text)}</text>',
        f'  <text x="654" y="199" font-size="12" fill="#334155">Pick {esc(specialist_first["name"])} if you speak 90+ languages,</text>',
        f'  <text x="654" y="216" font-size="12" fill="#334155">or {esc(most_accurate["name"])} for max raw accuracy.</text>',
    ]

    # Scorecard heading & table header
    all_over_99 = all((m.get("werPct") or 0) < 1.0 for m in valid_wer)
    right_note = "Every engine gets over 99% of words right" if all_over_99 else "Lower error rate means fewer typos"
    parts += [
        f'  <text x="36" y="276" font-size="15.5" font-weight="700" fill="#0f172a">All {len(models)} voice engines side by side</text>',
        f'  <text x="924" y="276" font-size="12" fill="#64748b" text-anchor="end">{esc(right_note)}</text>',
        '  <rect x="36" y="290" width="888" height="34" rx="8" fill="#f1f5f9"/>',
        '  <text x="52" y="311" font-size="11.5" font-weight="700" fill="#475569">ENGINE</text>',
        '  <text x="278" y="311" font-size="11.5" font-weight="700" fill="#475569">PRIVACY</text>',
        '  <text x="488" y="311" font-size="11.5" font-weight="700" fill="#475569" text-anchor="end">COST / HR</text>',
        '  <text x="536" y="311" font-size="11.5" font-weight="700" fill="#475569">SPEED</text>',
        '  <text x="668" y="311" font-size="11.5" font-weight="700" fill="#475569">ACCURACY</text>',
        '  <text x="794" y="311" font-size="11.5" font-weight="700" fill="#475569">LANGUAGES</text>',
    ]

    # Model rows
    for idx, m in enumerate(models):
        y = rows_top + idx * (row_h + row_gap)
        mode = m.get("mode", "cloud")
        is_offline = mode == "offline"
        row_bg = "#ecfdf5" if is_offline else "#ffffff"
        row_stroke = "#a7f3d0" if is_offline else "#e2e8f0"
        name_fill = "#064e3b" if is_offline else "#0f172a"
        sub_fill = "#047857" if is_offline else "#64748b"

        tagline = m.get("tagline") or (
            f"{m.get('provider', '')} · {m.get('bestFor', '')}".strip(" ·")
        )
        priv_bg, priv_fg, priv_text = PRIVACY_STYLE.get(mode, PRIVACY_STYLE["cloud"])

        cost_str = format_cost(m)
        if m.get("pricePerHour") == 0:
            cost_fill, cost_weight, cost_size = "#059669", "800", "15"
        elif (m.get("pricePerHour") or 99) <= 0.15:
            cost_fill, cost_weight, cost_size = "#0284c7", "700", "14.5"
        else:
            cost_fill, cost_weight, cost_size = "#334155", "700", "14"

        speed_label, speed_bars = speed_tier(m.get("p50Seconds"))
        speed_color = bar_color(mode)
        speed_text_fill = "#064e3b" if is_offline else ("#0284c7" if speed_bars == 5 else "#0f172a")
        speed_text_weight = "700" if speed_bars == 5 else "600"

        wer = m.get("werPct")
        if wer is not None:
            acc_pct = f"{100.0 - wer:.1f}%"
            typos = max(1, round(wer * 10))
            acc_sub = f"~{typos} typos / 1k words"
            is_best_acc = best_wer is not None and abs(wer - best_wer) < 1e-6
            acc_fill = "#059669" if is_best_acc else "#0f172a"
            acc_weight = "800" if is_best_acc else "700"
        else:
            acc_pct, acc_sub, acc_fill, acc_weight = "—", "Not yet tested", "#64748b", "600"

        parts += [
            f'  <rect x="36" y="{y}" width="888" height="{row_h}" rx="10" fill="{row_bg}" stroke="{row_stroke}" stroke-width="1"/>',
            f'  <text x="52" y="{y + 25}" font-size="14.5" font-weight="700" fill="{name_fill}">{esc(truncate(m["name"], 24))}</text>',
            f'  <text x="52" y="{y + 44}" font-size="11.5" fill="{sub_fill}">{esc(truncate(tagline, 34))}</text>',
            f'  <rect x="278" y="{y + 16}" width="132" height="24" rx="12" fill="{priv_bg}"/>',
            f'  <text x="344" y="{y + 32}" font-size="11.5" font-weight="700" fill="{priv_fg}" text-anchor="middle">{esc(priv_text)}</text>',
            f'  <text x="488" y="{y + 33}" font-size="{cost_size}" font-weight="{cost_weight}" fill="{cost_fill}" text-anchor="end">{esc(cost_str)}</text>',
            f'  <text x="536" y="{y + 24}" font-size="12.5" font-weight="{speed_text_weight}" fill="{speed_text_fill}">{esc(speed_label)}</text>',
        ]
        for b in range(5):
            bx = 536 + b * 18
            bfill = speed_color if b < speed_bars else "#e2e8f0"
            parts.append(f'  <rect x="{bx}" y="{y + 32}" width="15" height="6" rx="3" fill="{bfill}"/>')

        parts += [
            f'  <text x="668" y="{y + 25}" font-size="13.5" font-weight="{acc_weight}" fill="{acc_fill}">{esc(acc_pct)}</text>',
            f'  <text x="668" y="{y + 43}" font-size="11" fill="#64748b">{esc(acc_sub)}</text>',
        ]

        langs = m.get("languages", {})
        for li, (key, chip_label) in enumerate([("en", "EN"), ("de", "DE"), ("es", "ES"), ("mixed", "Mix")]):
            rating = langs.get(key, "none")
            lbg, lfg, lstroke = LANG_STYLE.get(rating, LANG_STYLE["none"])
            lx = 794 + li * 32
            stroke_attr = f' stroke="{lstroke}"' if lstroke else ""
            shown = "—" if rating == "none" else chip_label
            fsize = "10.5" if key == "mixed" else "11"
            fweight = "600" if rating == "none" else "700"
            parts.append(
                f'  <rect x="{lx}" y="{y + 18}" width="28" height="22" rx="6" fill="{lbg}"{stroke_attr}/>'
                f'<text x="{lx + 14}" y="{y + 33}" font-size="{fsize}" font-weight="{fweight}" fill="{lfg}" text-anchor="middle">{esc(shown)}</text>'
            )

    # Footer legend
    parts += [
        f'  <rect x="36" y="{footer_y - 10}" width="12" height="12" rx="3" fill="#059669"/><text x="53" y="{footer_y}" font-size="11.5" fill="#475569">Excellent</text>',
        f'  <rect x="118" y="{footer_y - 10}" width="12" height="12" rx="3" fill="#38bdf8"/><text x="135" y="{footer_y}" font-size="11.5" fill="#475569">Good</text>',
        f'  <rect x="180" y="{footer_y - 10}" width="12" height="12" rx="3" fill="#f59e0b"/><text x="197" y="{footer_y}" font-size="11.5" fill="#475569">Limited</text>',
        f'  <rect x="252" y="{footer_y - 10}" width="12" height="12" rx="3" fill="#f1f5f9" stroke="#cbd5e1"/><text x="269" y="{footer_y}" font-size="11.5" fill="#475569">Not supported</text>',
        f'  <text x="924" y="{footer_y}" font-size="11.5" fill="#64748b" text-anchor="end">Measured on {clips} real dictations ({words:,} words) · 10¢/hr ≈ 1¢ for 6 minutes of talking</text>',
        "</svg>\n",
    ]
    return "\n".join(parts)


def main() -> None:
    data = json.loads(DATA_PATH.read_text(encoding="utf-8"))
    OUT_PATH.write_text(build_svg(data), encoding="utf-8")
    print(f"Wrote {OUT_PATH} ({len(data['models'])} models)")


if __name__ == "__main__":
    main()
