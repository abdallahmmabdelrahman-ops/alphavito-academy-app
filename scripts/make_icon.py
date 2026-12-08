"""Draws the app icon (navy rounded square, gold "AV") as app-icon.png, 1024 x 1024.
The release workflow turns it into every icon size with `tauri icon`."""
import sys
from PIL import Image, ImageDraw, ImageFont

SIZE = 1024
NAVY = (22, 35, 63, 255)
GOLD = (201, 162, 39, 255)

img = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
d = ImageDraw.Draw(img)
d.rounded_rectangle((40, 40, SIZE - 40, SIZE - 40), radius=210, fill=NAVY)
d.rounded_rectangle((40, 40, SIZE - 40, SIZE - 40), radius=210, outline=GOLD, width=26)

font = None
for name in ("DejaVuSans-Bold.ttf", "arialbd.ttf", "Arial Bold.ttf", "LiberationSans-Bold.ttf"):
    try:
        font = ImageFont.truetype(name, 470)
        break
    except OSError:
        continue
if font is None:
    font = ImageFont.load_default()

text = "AV"
box = d.textbbox((0, 0), text, font=font)
w, h = box[2] - box[0], box[3] - box[1]
d.text(((SIZE - w) / 2 - box[0], (SIZE - h) / 2 - box[1] - 10), text, font=font, fill=GOLD)

out = sys.argv[1] if len(sys.argv) > 1 else "app-icon.png"
img.save(out)
print("wrote", out)
