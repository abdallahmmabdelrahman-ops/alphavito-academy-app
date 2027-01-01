"""TEST BRANCH ONLY. Takes a picture of the whole screen and writes it to the log."""
import base64, io, subprocess, sys
from PIL import Image, ImageGrab
if sys.platform == "darwin":
    subprocess.run(["screencapture", "-x", "s.png"]); im = Image.open("s.png").convert("RGB")
else: im = ImageGrab.grab().convert("RGB")
w = int(sys.argv[2]) if len(sys.argv) > 2 else 900
im2 = im.resize((w, im.height * w // im.width)); f = io.BytesIO(); im2.save(f, "JPEG", quality=70); b = base64.b64encode(f.getvalue()).decode()
print("PIC-BEGIN", sys.argv[1], im.size); [print("PIC", b[i:i + 2000]) for i in range(0, len(b), 2000)]; print("PIC-END", flush=True)
