"""Recorta los detalles de la guia y rehace la marca del asistente.

- energia-top.bmp: detalle ampliado del desplegable «Con bateria»
  (280x50 nativo) para la pagina de configuracion del asistente.
- energia-bottom.bmp: detalle ampliado de «Se activa a las 30%»
  (245x40 nativo): el control del Ahorro de energia.
- aura-wizard.bmp: composicion 400x1000 con el texto ajustado a la
  caja (sin recortes) y aire inferior.
"""
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parent.parent
GUIDE = ROOT / "guide"
BRANDING = ROOT / "branding"
FONT_DIR = Path("C:/Windows/Fonts")


def font(name, size):
    p = FONT_DIR / name
    return ImageFont.truetype(str(p), size) if p.exists() else ImageFont.load_default()


def fitted(draw, text, name, start_size, max_w):
    size = start_size
    while size > 10:
        f = font(name, size)
        if draw.textlength(text, font=f) <= max_w:
            return f
        size -= 4
    return font(name, 10)


def centered(draw, y, text, fnt, fill, width=400):
    tw = draw.textlength(text, font=fnt)
    draw.text(((width - tw) / 2, y), text, font=fnt, fill=fill)


def main():
    src = Image.open(GUIDE / "energia-bateria.png").convert("RGB")
    print("captura original", src.size)
    top = src.crop((740, 100, 1020, 150))
    top.save(GUIDE / "energia-top.bmp", format="BMP")
    bottom = src.crop((780, 622, 1025, 662))
    bottom.save(GUIDE / "energia-bottom.bmp", format="BMP")

    img = Image.new("RGB", (400, 1000), (0x12, 0x14, 0x17))
    icon = Image.open(BRANDING / "aura-icon-1024.png").convert("RGBA")
    icon = icon.resize((240, 240), Image.LANCZOS)
    img.paste(icon, ((400 - 240) // 2, 90), icon)
    draw = ImageDraw.Draw(img)
    centered(draw, 360, "Aura", font("seguisb.ttf", 96), (0xEC, 0xED, 0xEF))
    tag = font("segoeui.ttf", 38)
    centered(draw, 500, "Windows con", tag, (0xA8, 0xAD, 0xB5))
    centered(draw, 552, "superpoderes", tag, (0xA8, 0xAD, 0xB5))
    bottom_f = fitted(draw, "Fluidez - Red - Bateria", "segoeui.ttf", 34, 360)
    centered(draw, 880, "Fluidez - Red - Bateria", bottom_f, (0x6A, 0xA9, 0xFF))
    out = BRANDING / "aura-wizard.bmp"
    img.save(out, format="BMP")
    print("OK top", top.size, top.__class__.__name__, "bottom", bottom.size,
          "wizard", out.stat().st_size)


if __name__ == "__main__":
    main()