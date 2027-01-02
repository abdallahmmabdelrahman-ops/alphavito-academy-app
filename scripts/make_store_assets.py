"""Store tile and logo pictures for the MSIX package, made from app-icon.png.

    python scripts/make_store_assets.py app-icon.png OUT_DIR
"""
import sys
from PIL import Image

SIZES = {
    "StoreLogo.png": (50, 50),
    "Square44x44Logo.png": (44, 44),
    "Square150x150Logo.png": (150, 150),
    "Wide310x150Logo.png": (310, 150),
}


def main(src, out):
    icon = Image.open(src).convert("RGBA")
    for name, (w, h) in SIZES.items():
        side = min(w, h)
        logo = icon.resize((side, side), Image.LANCZOS)
        canvas = Image.new("RGBA", (w, h), (0, 0, 0, 0))
        canvas.paste(logo, ((w - side) // 2, (h - side) // 2), logo)
        canvas.save(f"{out}/{name}")


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
