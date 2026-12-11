from PIL import Image
from pathlib import Path
base = Path(r"C:\Users\Admin\Documents\Proyecto predeterminado\Aura\assets\branding")
ico = Image.open(base / "aura.ico")
print("sizes", ico.info.get("sizes"))
for size in (16, 32, 48):
    ico.size = (size, size)
    frame = ico.convert("RGBA")
    frame.resize((size * 12, size * 12), Image.Resampling.NEAREST).save(base / f"preview-{size}.png")
    print("frame", size, frame.size)
