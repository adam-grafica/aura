#!/usr/bin/env python3
"""Genera el icono de Aura: escudo de presencia con aura potente.

Reproducible, sin dependencias fuera de Pillow. Salida:
  assets/branding/aura-icon-1024.png
  assets/branding/aura-icon-256.png
  assets/branding/aura.ico  (16, 24, 32, 48, 64, 128, 256)
"""
from __future__ import annotations

import math
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFilter, ImageOps

OUT = Path(__file__).resolve().parent
SS = 4  # supersampling
W = 1024 * SS

BG_TOP = (26, 31, 38, 255)      # #1A1F26
BG_BOTTOM = (12, 15, 19, 255)   # #0C0F13
TILE_BORDER = (42, 46, 53, 255) # #2A2E35
SHIELD_HI = (255, 255, 255)
SHIELD_LO = (138, 148, 162)     # #8A94A2
SHIELD_EDGE = (7, 9, 12, 255)   # #07090C
AURA = (123, 216, 143)          # #7BD88F
AURA_TEAL = (62, 214, 196)      # #3ED6C4
CORE = (217, 255, 230)          # #D9FFE6
DARK = (10, 12, 15, 255)


def rounded_mask(size: int, radius: float) -> Image.Image:
    mask = Image.new("L", (size, size), 0)
    draw = ImageDraw.Draw(mask)
    draw.rounded_rectangle([0, 0, size - 1, size - 1], radius=radius, fill=255)
    return mask


def vertical_gradient(size: int, top: tuple[int, int, int, int], bottom: tuple[int, int, int, int]) -> Image.Image:
    grad = Image.new("RGBA", (1, size))
    for y in range(size):
        t = y / max(1, size - 1)
        grad.putpixel((0, y), tuple(round(top[i] * (1 - t) + bottom[i] * t) for i in range(4)))
    return grad.resize((size, size), Image.Resampling.BILINEAR)


def shield_mask(size: int) -> Image.Image:
    """Escudo heráldico: hombros rectos y punta inferior curva."""
    cx = size / 2
    top = size * 0.175
    half = size * 0.258
    waist = top + size * 0.345
    tip = top + size * 0.630

    mask = Image.new("L", (size, size), 0)
    draw = ImageDraw.Draw(mask)
    draw.rounded_rectangle(
        [cx - half, top, cx + half, waist],
        radius=size * 0.042,
        fill=255,
    )

    # El tramo recto solapa el rectángulo redondeado para que no quede muesca
    # en los hombros; la curva empieza justo debajo.
    points: list[tuple[float, float]] = [
        (cx + half, waist - size * 0.055),
        (cx + half, waist + size * 0.015),
    ]
    right_start = (cx + half, waist + size * 0.015)
    right_ctrl = (cx + half * 0.985, top + size * 0.545)
    right_end = (cx, tip)
    for step in range(61):
        t = step / 60
        x = (1 - t) ** 2 * right_start[0] + 2 * (1 - t) * t * right_ctrl[0] + t * t * right_end[0]
        y = (1 - t) ** 2 * right_start[1] + 2 * (1 - t) * t * right_ctrl[1] + t * t * right_end[1]
        points.append((x, y))

    left_start = (cx, tip)
    left_ctrl = (cx - half * 0.985, top + size * 0.545)
    left_end = (cx - half, waist + size * 0.015)
    for step in range(1, 61):
        t = step / 60
        x = (1 - t) ** 2 * left_start[0] + 2 * (1 - t) * t * left_ctrl[0] + t * t * left_end[0]
        y = (1 - t) ** 2 * left_start[1] + 2 * (1 - t) * t * left_ctrl[1] + t * t * left_end[1]
        points.append((x, y))
    points.append((cx - half, waist - size * 0.055))

    draw.polygon(points, fill=255)
    return mask


def radial_alpha(size: int, power: float) -> Image.Image:
    # Image.radial_gradient: negro en el centro, blanco en el borde.
    inv = ImageOps.invert(Image.radial_gradient("L")).resize((size, size), Image.Resampling.BICUBIC)
    return inv.point(lambda v: int(255 * (v / 255) ** power))


def build_aura(size: int, cx: float, cy: float) -> Image.Image:
    layer = Image.new("RGBA", (size, size), (0, 0, 0, 0))

    # Halo verde: núcleo brillante que se apaga hacia el borde.
    alpha = radial_alpha(size, 2.0).point(lambda v: int(v * 0.98))
    halo = Image.new("RGBA", (size, size), AURA + (255,))
    halo.putalpha(alpha)
    layer = Image.alpha_composite(layer, halo)

    # Segundo halo teal más abierto, para dar profundidad.
    alpha2 = radial_alpha(size, 1.35).point(lambda v: int(v * 0.42))
    halo2 = Image.new("RGBA", (size, size), AURA_TEAL + (255,))
    halo2.putalpha(alpha2)
    layer = Image.alpha_composite(layer, halo2)

    # Ondas concéntricas: la "presencia" que se siente al entrar.
    waves = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    draw = ImageDraw.Draw(waves)
    for index, radius in enumerate(range(int(size * 0.19), int(size * 0.53), int(size * 0.032))):
        fade = max(0.0, 1.0 - (radius / (size * 0.55)))
        width = max(2, int(size * 0.0035))
        color = AURA if index % 2 == 0 else AURA_TEAL
        draw.ellipse(
            [cx - radius, cy - radius, cx + radius, cy + radius],
            outline=color + (int(110 * fade),),
            width=width,
        )
    waves = waves.filter(ImageFilter.GaussianBlur(size * 0.0018))
    layer = Image.alpha_composite(layer, waves)

    # Rayos finos.
    rays = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    draw = ImageDraw.Draw(rays)
    for index in range(28):
        angle = (index / 28) * math.tau + 0.07 * math.sin(index * 1.7)
        inner = size * 0.21
        outer = size * (0.46 + 0.035 * math.sin(index * 2.3))
        x1, y1 = cx + math.cos(angle) * inner, cy + math.sin(angle) * inner
        x2, y2 = cx + math.cos(angle) * outer, cy + math.sin(angle) * outer
        color = AURA if index % 2 == 0 else AURA_TEAL
        draw.line([(x1, y1), (x2, y2)], fill=color + (46,), width=max(2, int(size * 0.0025)))
    rays = rays.filter(ImageFilter.GaussianBlur(size * 0.0015))
    layer = Image.alpha_composite(layer, rays)

    return layer


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    size = W
    cx = size / 2
    cy = size * 0.47

    tile_mask = rounded_mask(size, radius=size * 0.225)
    background = vertical_gradient(size, BG_TOP, BG_BOTTOM)

    # Aura detrás del escudo.
    canvas = Image.alpha_composite(background, build_aura(size, cx, cy))

    # Sombra del escudo.
    shield = shield_mask(size)
    shadow = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    shadow.paste((0, 0, 0, 170), (0, 0), shield)
    shadow = shadow.filter(ImageFilter.GaussianBlur(size * 0.018))
    shadow = ImageChops.offset(shadow, 0, int(size * 0.012))
    canvas = Image.alpha_composite(canvas, shadow)

    # Relleno plateado con degradado vertical y brillo diagonal.
    grad = Image.linear_gradient("L").resize((size, size), Image.Resampling.BICUBIC)
    silver = ImageOps.colorize(ImageOps.invert(grad), black=SHIELD_LO, white=SHIELD_HI).convert("RGBA")

    sheen = Image.new("L", (size, size), 0)
    draw = ImageDraw.Draw(sheen)
    draw.ellipse(
        [cx - size * 0.30, cy - size * 0.42, cx + size * 0.06, cy - size * 0.02],
        fill=110,
    )
    sheen = sheen.filter(ImageFilter.GaussianBlur(size * 0.045))
    sheen_rgba = Image.new("RGBA", (size, size), (255, 255, 255, 0))
    sheen_rgba.putalpha(sheen)
    silver = Image.alpha_composite(silver, sheen_rgba)

    shield_layer = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    shield_layer.paste(silver, (0, 0), shield)

    # Borde oscuro y bisel interior.
    inner = shield.filter(ImageFilter.MinFilter(31))
    edge = ImageChops.subtract(shield, inner)
    edge_layer = Image.new("RGBA", (size, size), SHIELD_EDGE)
    edge_layer.putalpha(edge)
    shield_layer = Image.alpha_composite(shield_layer, edge_layer)

    bevel = ImageChops.subtract(inner, inner.filter(ImageFilter.MinFilter(9)))
    bevel_layer = Image.new("RGBA", (size, size), (255, 255, 255, 70))
    bevel_layer.putalpha(bevel.point(lambda v: int(v * 0.55)))
    shield_layer = Image.alpha_composite(shield_layer, bevel_layer)

    canvas = Image.alpha_composite(canvas, shield_layer)

    # Núcleo de aura dentro del escudo.
    core_y = size * 0.425
    glow = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    draw = ImageDraw.Draw(glow)
    spike = size * 0.105
    draw.ellipse([cx - spike, core_y - spike, cx + spike, core_y + spike], fill=AURA + (90,))
    glow = glow.filter(ImageFilter.GaussianBlur(size * 0.028))
    canvas = Image.alpha_composite(canvas, glow)

    star = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    draw = ImageDraw.Draw(star)
    s = size * 0.043
    points = [
        (cx, core_y - s),
        (cx + s * 0.30, core_y - s * 0.30),
        (cx + s, core_y),
        (cx + s * 0.30, core_y + s * 0.30),
        (cx, core_y + s),
        (cx - s * 0.30, core_y + s * 0.30),
        (cx - s, core_y),
        (cx - s * 0.30, core_y - s * 0.30),
    ]
    draw.polygon(points, fill=CORE + (255,))
    draw.line(points + [points[0]], fill=(255, 255, 255, 230), width=max(2, int(size * 0.0025)))
    canvas = Image.alpha_composite(canvas, star)

    # Borde interior de la baldosa.
    tile_edge = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    draw = ImageDraw.Draw(tile_edge)
    inset = size * 0.009
    draw.rounded_rectangle(
        [inset, inset, size - 1 - inset, size - 1 - inset],
        radius=size * 0.218,
        outline=TILE_BORDER,
        width=max(2, int(size * 0.0035)),
    )
    canvas = Image.alpha_composite(canvas, tile_edge)

    # Recorte final de la baldosa.
    transparent = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    canvas = Image.composite(canvas, transparent, tile_mask)

    final = canvas.resize((1024, 1024), Image.Resampling.LANCZOS)
    final.save(OUT / "aura-icon-1024.png")
    final.resize((256, 256), Image.Resampling.LANCZOS).save(OUT / "aura-icon-256.png")

    sizes = [(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)]
    final.save(OUT / "aura.ico", format="ICO", sizes=sizes)
    print("ok", OUT / "aura.ico", (OUT / "aura.ico").stat().st_size)


if __name__ == "__main__":
    main()
