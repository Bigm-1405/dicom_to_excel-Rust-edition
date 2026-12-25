#!/usr/bin/env python3
"""Draw the application icon and write every format the packages need.

Original artwork: a spreadsheet card with a bone (radiography) on a navy tile.
Run only when the artwork changes; the outputs are committed.

    python3 tools/make_icons.py            # needs Pillow >= 10
"""

from pathlib import Path

from PIL import Image, ImageDraw

SIZE = 1024
NAVY = (31, 56, 100)
BLUE = (46, 117, 182)
PALE = (214, 228, 247)
WHITE = (255, 255, 255)
GRID = (168, 188, 220)
TEAL = (18, 138, 134)


def vertical_gradient(size, top, bottom):
    column = Image.new("RGB", (1, size))
    for y in range(size):
        t = y / (size - 1)
        column.putpixel((0, y), tuple(round(a + (b - a) * t) for a, b in zip(top, bottom)))
    return column.resize((size, size))


def artwork():
    """The full-bleed 1024 px tile."""
    tile = vertical_gradient(SIZE, BLUE, NAVY).convert("RGBA")
    draw = ImageDraw.Draw(tile)

    # Spreadsheet card.
    left, top, right, bottom = 170, 140, 790, 880
    draw.rounded_rectangle((left, top, right, bottom), radius=56, fill=WHITE)
    draw.rounded_rectangle((left, top, right, top + 190), radius=56, fill=PALE)
    draw.rectangle((left, top + 130, right, top + 190), fill=PALE)
    for y in range(top + 190, bottom - 80, 128):
        draw.line((left, y, right, y), fill=GRID, width=14)
    for x in (left + 200, left + 410):
        draw.line((x, top + 190, x, bottom), fill=GRID, width=14)

    # Bone on a round badge, lower right.
    badge = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    bd = ImageDraw.Draw(badge)
    cx, cy, r = 700, 720, 232
    bd.ellipse((cx - r - 22, cy - r - 22, cx + r + 22, cy + r + 22), fill=WHITE)
    bd.ellipse((cx - r, cy - r, cx + r, cy + r), fill=TEAL)

    bone = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    b = ImageDraw.Draw(bone)
    half, knob, offset = 118, 50, 42
    b.rounded_rectangle((cx - half, cy - 34, cx + half, cy + 34), radius=30, fill=WHITE)
    for end in (cx - half, cx + half):
        for side in (-offset, offset):
            b.ellipse((end - knob, cy + side - knob, end + knob, cy + side + knob), fill=WHITE)
    badge.alpha_composite(bone.rotate(45, resample=Image.Resampling.BICUBIC, center=(cx, cy)))
    tile.alpha_composite(badge)
    return tile


def rounded(tile, radius_ratio):
    mask = Image.new("L", tile.size, 0)
    ImageDraw.Draw(mask).rounded_rectangle(
        (0, 0, tile.width - 1, tile.height - 1), radius=int(tile.width * radius_ratio), fill=255
    )
    out = tile.copy()
    out.putalpha(mask)
    return out


def main():
    out = Path(__file__).resolve().parent.parent / "assets"
    out.mkdir(exist_ok=True)
    tile = artwork()

    # Supersample the corner mask for smooth edges.
    big = tile.resize((SIZE * 2, SIZE * 2), Image.Resampling.LANCZOS)
    flat = rounded(big, 0.18).resize((SIZE, SIZE), Image.Resampling.LANCZOS)

    flat.resize((256, 256), Image.Resampling.LANCZOS).save(out / "icon.png", optimize=True)
    flat.resize((256, 256), Image.Resampling.LANCZOS).save(
        out / "icon.ico",
        sizes=[(s, s) for s in (16, 24, 32, 48, 64, 128, 256)],
    )

    # macOS icons leave a transparent margin around an 824 px body.
    body = rounded(big, 0.2237).resize((824, 824), Image.Resampling.LANCZOS)
    mac = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    mac.alpha_composite(body, (100, 100))
    mac.save(out / "AppIcon.icns")


if __name__ == "__main__":
    main()
