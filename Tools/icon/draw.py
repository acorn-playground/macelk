# Draws MacElk's icon layers (1024x1024 PNGs) for Resources/AppIcon.icon:
# the BASIC prompt in the Electron's own ">" (from OS 1.00's font) and its
# underline cursor, over a band of the Electron's cream case and dark grey
# keys. Also a flat preview. (As MacBeeb's Tools/icon/draw.py.)
#
#   python3 Tools/icon/draw.py OUTDIR

import sys
from PIL import Image, ImageDraw

S = 1024
out = sys.argv[1]

# OS 1.00's ">" (bit 7 leftmost), rows 0-7 of its 8x8 cell.
GT = [0x30, 0x18, 0x0C, 0x06, 0x0C, 0x18, 0x30, 0x00]
U = 44                      # one pixel
# Two cells, ">" and the cursor, centred on what's drawn (">" is in
# columns 2-6 of its cell; the cursor fills all eight of the next).
LEFT = (S - 14 * U) // 2 - 2 * U
TOP = 180
WHITE = (255, 255, 255, 255)

prompt = Image.new("RGBA", (S, S))
d = ImageDraw.Draw(prompt)
for r in range(8):
    for c in range(8):
        if GT[r] >> (7 - c) & 1:
            x, y = LEFT + c * U, TOP + r * U
            d.rectangle([x, y, x + U - 1, y + U - 1], fill=WHITE)
# The cursor: the next cell's bottom row (the Electron's underline).
cx, cy = LEFT + 8 * U, TOP + 7 * U
d.rectangle([cx, cy, cx + 8 * U - 1, cy + U - 1], fill=WHITE)
prompt.save(f"{out}/prompt.png")

# The case: the Electron's light cream, with its dark grey keys.
CASE = (226, 220, 204, 255)
GREY = (66, 64, 62, 255)
keys = Image.new("RGBA", (S, S))
d = ImageDraw.Draw(keys)
BAND = 690
d.rectangle([0, BAND, S, S], fill=CASE)
n, w, gap = 5, 150, 22
x0 = (S - (n * w + (n - 1) * gap)) // 2
for i in range(n):
    x = x0 + i * (w + gap)
    d.rounded_rectangle([x, BAND + 60, x + w, BAND + 170], radius=20, fill=GREY)
# Staggered by half a key, as on the keyboard.
for i in range(n - 1):
    x = x0 + i * (w + gap) + (w + gap) // 2
    d.rounded_rectangle([x, BAND + 200, x + w, BAND + 310], radius=20, fill=GREY)
keys.save(f"{out}/keys.png")

# A flat preview, masked to a rounded square.
preview = Image.new("RGBA", (S, S), (0, 0, 0, 0))
screen = Image.new("RGBA", (S, S), (18, 20, 26, 255))
screen.alpha_composite(prompt)
screen.alpha_composite(keys)
mask = Image.new("L", (S, S), 0)
ImageDraw.Draw(mask).rounded_rectangle([0, 0, S - 1, S - 1], radius=230, fill=255)
preview.paste(screen, (0, 0), mask)
preview.save(f"{out}/preview.png")
