#!/usr/bin/env python3
"""Genera el lockup horizontal de Aura: escudo, nombre y lema."""
from __future__ import annotations

from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

OUT = Path(__file__).resolve().parent
W, H = 1600, 480
BG = (18, 20, 23, 255)
LINE = (42, 46, 53, 255)
TEXT = (236, 237, 239, 255)
MUTED = (168, 173, 181, 255)
ACCENT = (106, 169, 255, 255)
ICON_SIZE = 288
ICON_X, ICON_Y = 88, 96
TEXT_X = 448
TITLE_SIZE = 184
TAGLINE_SIZE = 50
FONT_BOLD = r"C:\Windows\Fonts\segoeuib.ttf"
FONT_REGULAR = r"C:\Windows\Fonts\segoeui.ttf"


def tracked(draw: ImageDraw.ImageDraw, text: str, font: ImageFont.FreeTypeFont, xy: tuple[int, int], spacing: int, fill: tuple[int, int, int, int]) -> None:
    x, y = xy
    for char in text:
        draw.text((x, y), char, font=font, fill=fill)
        box = draw.textbbox((0, 0), char, font=font)
        x += (box[2] - box[0]) + spacing


def main() -> None:
    canvas = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    draw = ImageDraw.Draw(canvas)
    draw.rounded_rectangle([0, 0, W - 1, H - 1], radius=44, fill=BG)
    draw.rounded_rectangle([0, 0, W - 1, H - 1], radius=44, outline=LINE, width=2)

    icon = Image.open(OUT / "aura-icon-256.png").convert("RGBA")
    icon = icon.resize((ICON_SIZE, ICON_SIZE), Image.Resampling.LANCZOS)
    canvas.alpha_composite(icon, (ICON_X, ICON_Y))

    title_font = ImageFont.truetype(FONT_BOLD, TITLE_SIZE)
    tagline_font = ImageFont.truetype(FONT_REGULAR, TAGLINE_SIZE)
    small_font = ImageFont.truetype(FONT_REGULAR, 26)

    tracked(draw, "AURA", title_font, (TEXT_X, 112), 14, TEXT)
    title_width = int(draw.textlength("AURA", font=title_font) + 3 * 14)
    draw.rectangle([TEXT_X, 318, TEXT_X + title_width, 322], fill=ACCENT)
    draw.text((TEXT_X, 344), "Windows con superpoderes", font=tagline_font, fill=MUTED)
    draw.text((TEXT_X, 416), "Presencia, protección y rendimiento medible", font=small_font, fill=MUTED)

    canvas.save(OUT / "aura-lockup.png")
    print("ok", OUT / "aura-lockup.png", (OUT / "aura-lockup.png").stat().st_size)


if __name__ == "__main__":
    main()
