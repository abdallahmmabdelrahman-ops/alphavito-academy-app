"""Makes the app icons from the Alphavito mark (scripts/logo/mark.png, the symbol cut from Alphavito's own logo file):
  app-icon.png         the mark on a white rounded tile: Windows, macOS and Android 7
  app-icon-fg.png      the mark alone, small enough that Android's round and square masks never cut it
  app-icon-mono.png    its shape in one colour, for Android 13's themed icons
  app-icon.json        names them for `tauri icon`, which makes every size
To change the logo, replace mark.png (transparent background, cropped tight, at least 800 px wide) and
dist/mark.png (the same, 480 px wide, for the opening screen). Run from the repository's root."""
import json
import os
from PIL import Image, ImageDraw

SIZE = 1024
mark = Image.open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "logo", "mark.png")).convert("RGBA")


def placed(width, base=None):
    """The mark, `width` pixels wide, in the middle of a SIZE x SIZE picture."""
    img = base or Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    m = mark.resize((width, round(mark.height * width / mark.width)), Image.LANCZOS)
    img.alpha_composite(m, ((SIZE - m.width) // 2, (SIZE - m.height) // 2))
    return img


# Drawn four times larger, then reduced, for a smooth edge.
tile = Image.new("L", (SIZE * 4, SIZE * 4), 0)
ImageDraw.Draw(tile).rounded_rectangle((160, 160, SIZE * 4 - 160, SIZE * 4 - 160), radius=840, fill=255)
white = Image.new("RGBA", (SIZE, SIZE), (255, 255, 255, 255))
white.putalpha(tile.resize((SIZE, SIZE), Image.LANCZOS))

placed(760, white).save("app-icon.png")
fg = placed(480)
fg.save("app-icon-fg.png")
black = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 255))
black.putalpha(fg.getchannel("A"))
black.save("app-icon-mono.png")
with open("app-icon.json", "w") as f:
    json.dump({"default": "app-icon.png", "bg_color": "#ffffff", "android_fg": "app-icon-fg.png", "android_monochrome": "app-icon-mono.png"}, f)
print("wrote app-icon.png, app-icon-fg.png, app-icon-mono.png and app-icon.json")
