"""Imagen lateral del asistente de instalacion (AuraSetup.exe).

Compone aura-icon-1024.png sobre el fondo del tema (#121417) con el
wordmark y el tagline. Salida: aura-wizard.bmp (400x1000, el panel del
asistente lo estira a su altura). Reproducible con Pillow.
"""
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parent
W, H = 400, 1000
BG = (0x12, 0x14, 0x17)
FG = (0xEC, 0xED, 0xEF)
MUTED = (0xA8, 0xAD, 0xB5)
ACCENT = (0x6A, 0xA9, 0xFF)
FONT_DIR = Path("C:/Windows/Fonts")


def font(name, size):
    path = FONT_DIR / name
    return ImageFont.truetype(str(path), size) if path.exists() else ImageFont.load_default()


def centered(draw, y, text, fnt, fill):
    bbox = draw.textbbox((0, 0), text, font=fnt)
    x = (W - (bbox[2] - bbox[0])) // 2
    draw.text((x, y), text, font=fnt, fill=fill)


def main():
    img = Image.new("RGB", (W, H), BG)
    icon = Image.open(ROOT / "aura-icon-1024.png").convert("RGBA")
    icon = icon.resize((280, 280), Image.LANCZOS)
    img.paste(icon, ((W - 280) // 2, 130), icon)
    draw = ImageDraw.Draw(img)
    centered(draw, 470, "Aura", font("seguisb.ttf", 104), FG)
    centered(draw, 610, "Windows con superpoderes", font("segoeui.ttf", 40), MUTED)
    centered(draw, 900, "Fluidez · Red · Batería", font("segoeui.ttf", 34), ACCENT)
    out = ROOT / "aura-wizard.bmp"
    img.save(out, format="BMP")
    print("OK", out, out.stat().st_size)


if __name__ == "__main__":
    main()