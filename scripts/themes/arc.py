#!/usr/bin/env python3
"""The Arc themes, from open-design's Arc design system (nexu-io/open-design, MIT): Sunset as the
app's own (src/ui/theme.json), Twilight and Aurora (src/ui/themes/arc.json), each light and dark.

    python3 scripts/themes/arc.py           write them
    python3 scripts/themes/arc.py --check   exit 1 when a file on disk is not what it writes

Light is Arc's: ink on white frosted glass over the theme's gradient, white at 0.5 for hover, 0.7
for a pane, 0.85 for what is active. Arc has no dark mode; this one is derived. The gradient's
stops each go halfway to Glass Dark's colour (20, 20, 25), and its glass is Glass Dark at 0.4,
0.6 and 0.8, the spec's 0.6 for a pane. Text is Arc's inverse ink, and hairlines and outlines
are white at the alphas light gives black.

The kit fills its surfaces opaque and GPUI blurs nothing behind them, so a colour the kit paints
is the colour its glass shows over the gradient's middle. The surfaces the app paints straight onto
the backdrop keep Arc's alpha: the title, status and tab bars, the tabs, the sidebar and its
hover. So do the borders and the hover and selected-row washes, which lie over whatever is under
them.

The panes the app paints over the backdrop take colours of the app's own, as the gradient does:
`glass.pane`, the glass at a pane's alpha, and `glass.border`, the glass edge, white at 0.4 in
light and at 0.1 in dark, an edge lighter than the dark glass as light's is than its own.

The theme colour (the gradient's start) fills primary buttons, with white text where white
reads 4.5:1 on it and Arc's ink where it does not. The buttons themselves (`button.primary.*`)
take the theme's gradient from that colour to the gradient's end, at 135°, its end moved as far
as the text needs to read on it too; hovered, the same (the app grows its shadow), pressed, both
stops a step darker. The default button is the pane's glass. A pill, a tag, is the selected
row's wash (the theme colour at 0.16) under the link colour, which reads on it too.

Text reads 4.5:1 and the focus ring and caret 3:1 on what they are drawn on, a translucent surface
checked over the background and over each stop of the gradient. A colour short of its floor moves the least lightness that meets it, and
every move is printed, as the app's contrast test (themes.rs) measures them.
"""
import colorsys
import json
import sys
from pathlib import Path

from vscode_to_app import (BLACK, MARK, SPARE, TEXT, WHITE, contrast, hexs, lightness, mix, nudge, over, parse,
                           readable, shade)

UI = Path(__file__).resolve().parent.parent.parent / "src" / "ui"

INK, INK_SECONDARY, INK_MUTED, INK_INVERSE = map(parse, ["#1A1A1F", "#54545A", "#8C8C93", "#FAFAFA"])
GLASS_DARK = parse("#141419")
SUCCESS, WARNING, ERROR = map(parse, ["#48BB78", "#F6AD55", "#F56565"])
GLASS = {False: (WHITE, (0.5, 0.7, 0.85)), True: (GLASS_DARK, (0.4, 0.6, 0.8))}
HAIRLINE, OUTLINE = 0.06, 0.18
GLASS_EDGE = {False: 0.4, True: 0.1}
SUBTLE_HOVER, PILL = 0.1, 0.16
SHOWS = 1.1
DARK_MARK_LIGHTNESS = 0.76

FILES = [
    ("theme.json", "Realtime Tex", "Realtime Tex Desktop, after the Arc design system (open-design, MIT)",
     [("Sunset", "#FF7E5F", "#FEB47B", "Realtime Tex Light", "Realtime Tex Dark")]),
    ("themes/arc.json", "Arc", "The Arc design system (nexu-io/open-design, MIT), its gradients",
     [("Twilight", "#7F5AF0", "#E84393", "Twilight Light", "Twilight Dark"),
      ("Aurora", "#16F2B3", "#0DB4F7", "Aurora Light", "Aurora Dark")]),
]

KIT = {"font.family": "Inter", "mono_font.family": "Menlo", "mono_font.size": 13, "radius": 12, "radius.lg": 16}


def opaque(c, a):
    return c[:3] + (a,)


def make(name, accent, stops, dark):
    """One theme's colours, each brought to its floor before the next is made."""
    accent = parse(accent)
    start, end = (mix(parse(s), GLASS_DARK, 0.5) if dark else parse(s) for s in stops)
    tint, (hover, pane, active) = GLASS[dark]
    middle = mix(start, end, 0.5)
    line = WHITE if dark else BLACK
    c, notes = {}, []

    def shows(key):
        """What surface `key` shows: itself, or, translucent, itself over each backdrop."""
        s = c[key]
        return [s] if s[3] == 1 else [over(s, b) for b in (c["background"], start, end)]

    def floor(key, ratio, on):
        against = [s for k in on for s in shows(k)]
        worst = min(contrast(c[key], a) for a in against)
        if worst < ratio:
            fixed = nudge(c[key], against, ratio * SPARE, c["background"])
            if fixed is None:
                raise SystemExit(f"{name}: no lightness of {key} {hexs(c[key])} stands {ratio}:1 on {on}")
            notes.append(f"{name}: {key} {hexs(c[key])} -> {hexs(fixed)} ({worst:.2f} -> "
                         f"{min(contrast(fixed, a) for a in against):.2f}:1 on {', '.join(on)})")
            c[key] = fixed

    def wash(alpha, on):
        while contrast(over(opaque(accent, alpha), c[on]), c[on]) < SHOWS:
            alpha += 0.02
        return opaque(accent, alpha)

    for key in ["background", "popover.background", "list.background"]:
        c[key] = over(opaque(tint, active), middle)
    for key in ["muted.background", "secondary.background", "group_box.background"]:
        c[key] = over(opaque(tint, pane), middle)
    for key in ["title_bar.background", "status_bar.background", "sidebar.background", "sidebar.accent.background"]:
        c[key] = opaque(tint, hover)
    c["tab_bar.background"] = c["tab.background"] = opaque(BLACK, 0)
    c["tab.active.background"] = opaque(tint, active)
    c["glass.pane"] = opaque(tint, pane)
    c["glass.border"] = opaque(WHITE, GLASS_EDGE[dark])

    surfaces = ["background", "popover.background", "muted.background", "title_bar.background",
                "status_bar.background", "sidebar.background", "tab.active.background", "glass.pane"]
    c["foreground"] = INK_INVERSE if dark else INK
    floor("foreground", TEXT, surfaces)
    c["muted.foreground"] = INK_MUTED if dark else INK_SECONDARY
    floor("muted.foreground", TEXT, surfaces)
    c["secondary.hover.background"] = mix(c["secondary.background"], c["foreground"], 0.05)
    c["secondary.active.background"] = mix(c["secondary.background"], c["foreground"], 0.1)

    c["primary.background"] = accent
    c["primary.foreground"] = WHITE if contrast(WHITE, accent) >= TEXT else INK
    floor("primary.background", TEXT, ["primary.foreground"])
    for key, by in [("primary.hover.background", 0.05 if dark else -0.05),
                    ("primary.active.background", -0.05 if dark else -0.1)]:
        c[key] = shade(c["primary.background"], by)
        floor(key, TEXT, ["primary.foreground"])
    lit = max(colorsys.rgb_to_hls(*accent[:3])[1], DARK_MARK_LIGHTNESS)
    mark = lightness(accent, lit) if dark else accent
    for key, ratio in [("ring", MARK), ("caret", MARK), ("link", TEXT)]:
        c[key] = mark
        floor(key, ratio, ["background"])
    for key in ["link.hover", "link.active"]:
        c[key] = shade(c["link"], 0.06 if dark else -0.1)
        floor(key, TEXT, ["background"])
    c["selection.background"] = accent
    c["list.active.border"] = c["ring"]
    c["button.background"] = c["muted.background"]

    def readable_stop(stop, what):
        if contrast(c["primary.foreground"], stop) >= TEXT:
            return stop
        fixed = nudge(stop, [c["primary.foreground"]], TEXT * SPARE, c["background"])
        if fixed is None:
            raise SystemExit(f"{name}: no lightness of {what} {hexs(stop)} carries the button's text")
        notes.append(f"{name}: {what} {hexs(stop)} -> {hexs(fixed)} (under the button's text)")
        return fixed

    ramp = lambda a, b: f"linear-gradient(135deg, {hexs(a)}, {hexs(b)})"
    far = readable_stop(parse(stops[1]), "the button gradient's end")
    pressed = -0.05 if dark else -0.1
    ramps = {
        "button.primary.background": ramp(c["primary.background"], far),
        "button.primary.hover.background": ramp(c["primary.background"], far),
        "button.primary.active.background": ramp(
            c["primary.active.background"], readable_stop(shade(far, pressed), "its pressed end")),
    }
    c["accent.background"] = wash(SUBTLE_HOVER, "popover.background")
    c["list.hover.background"] = wash(SUBTLE_HOVER, "list.background")
    c["list.active.background"] = wash(PILL, "list.background")
    # a pill is that wash under text in the link colour, the theme colour that reads as text
    c["pill"] = over(c["list.active.background"], c["popover.background"])
    floor("link", TEXT, ["pill"])
    del c["pill"]

    for key in ["border", "sidebar.border", "title_bar.border", "status_bar.border", "window.border"]:
        c[key] = opaque(line, HAIRLINE)
    c["input.border"] = opaque(line, OUTLINE)
    c["switch.background"] = mix(c["background"], c["foreground"], 0.25)

    for key, color in [("success", SUCCESS), ("warning", WARNING), ("danger", ERROR)]:
        c[f"{key}.background"] = color
        c[f"{key}.foreground"] = readable([WHITE, INK], color)

    for key in ["popover.foreground", "secondary.foreground", "sidebar.foreground", "sidebar.accent.foreground",
                "accent.foreground", "tab.active.foreground"]:
        c[key] = c["foreground"]
    c["tab.foreground"] = c["muted.foreground"]

    c["gradient.start"], c["gradient.end"] = start, end
    return {**{k: hexs(v) for k, v in c.items()}, **ramps}, notes


def theme_file(set_name, author, palettes):
    themes, notes = [], []
    for _, start, end, light, dark in palettes:
        for name, is_dark in [(light, False), (dark, True)]:
            colors, n = make(name, start, (start, end), is_dark)
            themes.append({"name": name, "mode": "dark" if is_dark else "light", **KIT, "colors": colors})
            notes += n
    text = json.dumps({"name": set_name, "author": author, "themes": themes}, indent=2, ensure_ascii=False) + "\n"
    return text, notes


def main():
    check = "--check" in sys.argv[1:]
    stale = []
    for file, set_name, author, palettes in FILES:
        path = UI / file
        text, notes = theme_file(set_name, author, palettes)
        print("\n".join(notes))
        if check:
            if not path.exists() or path.read_text(encoding="utf-8") != text:
                stale.append(file)
        else:
            path.write_text(text, encoding="utf-8")
            print(f"wrote src/ui/{file}")
    if stale:
        raise SystemExit(f"out of date (run scripts/themes/arc.py): {', '.join(stale)}")


if __name__ == "__main__":
    main()
