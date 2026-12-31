#!/usr/bin/env python3
"""Draws the art of `sprite_dig_demo` (assets/sprites/*.png).

Every picture is drawn here from shapes, so it is under the repository's
licence. The sheet sizes and cell positions are the ones `slice_spec` in
`sprite_dig_demo.rs` cuts. Run: `python tools/make_sprites.py` (needs pillow).
"""

import math
import random
from pathlib import Path

from PIL import Image, ImageDraw

OUT = Path(__file__).resolve().parent.parent / "assets" / "sprites"
INK = (34, 28, 40, 255)


def canvas(width, height):
    image = Image.new("RGBA", (width, height), (0, 0, 0, 0))
    return image, ImageDraw.Draw(image)


def save(image, name):
    path = OUT / f"{name}.png"
    path.parent.mkdir(parents=True, exist_ok=True)
    image.save(path)


def strip(name, cell_w, cell_h, count, draw_frame):
    sheet, _ = canvas(cell_w * count, cell_h)
    for frame in range(count):
        cell, pen = canvas(cell_w, cell_h)
        draw_frame(pen, frame / count, cell_w // 2, cell_h - 2)
        sheet.paste(cell, (frame * cell_w, 0))
    save(sheet, name)


def box(pen, x0, y0, x1, y1, fill):
    pen.rectangle([x0, y0, x1, y1], fill=fill, outline=INK)


def hero(pen, x, feet, stride=0.0, lift=0, sword=None, lean=0):
    swing = round(math.sin(stride * math.tau) * 8) if stride else 0
    hip = feet - 16 - lift
    for side, colour in ((-1, (52, 62, 110, 255)), (1, (70, 84, 140, 255))):
        foot = x + side * 4 + side * swing
        pen.line([(x + side * 3, hip), (foot, feet - lift)], fill=colour, width=6)
    box(pen, x - 8 + lean, hip - 20, x + 8 + lean, hip + 1, (196, 74, 60, 255))
    box(pen, x - 7 + lean * 2, hip - 34, x + 7 + lean * 2, hip - 21, (236, 190, 150, 255))
    box(pen, x - 8 + lean * 2, hip - 38, x + 8 + lean * 2, hip - 31, (96, 60, 40, 255))
    pen.rectangle([x + 2 + lean * 2, hip - 28, x + 3 + lean * 2, hip - 26], fill=INK)
    hand = (x + 9 + lean - swing // 2, hip - 10)
    if sword is not None:
        angle = math.radians(-110 + sword * 190)
        tip = (hand[0] + math.cos(angle) * 24, hand[1] + math.sin(angle) * 24)
        pen.line([hand, tip], fill=(214, 222, 232, 255), width=4)
    pen.line([(x + lean, hip - 16), hand], fill=(236, 190, 150, 255), width=4)


def player():
    strip("Character/Idle/Idle-Sheet", 64, 80, 4, lambda p, t, x, f: hero(p, x, f, lift=int(t * 4) % 2))
    strip("Character/Run/Run-Sheet", 80, 80, 8, lambda p, t, x, f: hero(p, x, f, stride=t or 1e-6, lean=1))
    strip("Character/Attack-01/Attack-01-Sheet", 96, 80, 8, lambda p, t, x, f: hero(p, x, f, sword=t))
    strip("Character/Jumlp-All/Jump-All-Sheet", 64, 64, 15,
          lambda p, t, x, f: hero(p, x, f, lift=round(math.sin(t * math.pi) * 10)))
    strip("Character/Jump-Start/Jump-Start-Sheet", 64, 64, 4, lambda p, t, x, f: hero(p, x, f, lift=round(t * 10)))
    strip("Character/Jump-End/Jump-End-Sheet", 64, 64, 3, lambda p, t, x, f: hero(p, x, f, lift=round((1 - t) * 8)))

    def dead(p, t, x, f):
        fall = min(1.0, t * 1.3)
        angle = fall * math.pi / 2
        head = (x + math.sin(angle) * 30, f - 6 - math.cos(angle) * 30)
        p.line([(x, f - 6), head], fill=(196, 74, 60, 255), width=12)
        p.ellipse([head[0] - 7, head[1] - 7, head[0] + 7, head[1] + 7], fill=(236, 190, 150, 255), outline=INK)

    strip("Character/Dead/Dead-Sheet", 80, 64, 8, dead)


def boar(speed, tint=None):
    def draw(p, t, x, f):
        swing = round(math.sin(t * math.tau) * speed)
        body = tint if tint and int(t * 4) % 2 == 0 else (128, 90, 66, 255)
        for leg, offset in ((-12, swing), (-5, -swing), (5, swing), (11, -swing)):
            p.line([(x + leg, f - 9), (x + leg + offset, f)], fill=INK, width=3)
        p.ellipse([x - 17, f - 23, x + 11, f - 6], fill=body, outline=INK)
        p.ellipse([x + 4, f - 20, x + 20, f - 7], fill=body, outline=INK)
        p.polygon([(x + 8, f - 19), (x + 10, f - 25), (x + 14, f - 19)], fill=body, outline=INK)
        p.rectangle([x + 13, f - 16, x + 14, f - 15], fill=INK)
        p.line([(x + 18, f - 10), (x + 22, f - 14)], fill=(240, 232, 208, 255), width=2)

    return draw


def bee(sting=False, hurt=False):
    def draw(p, t, x, f):
        y = f - 30 + round(math.sin(t * math.tau) * 3)
        flap = 12 if int(t * 4) % 2 == 0 else 5
        for wing in (-8, 2):
            p.ellipse([x + wing, y - 8 - flap, x + wing + 9, y - 4], fill=(208, 232, 255, 200), outline=INK)
        body = (232, 92, 72, 255) if hurt else (244, 190, 48, 255)
        p.ellipse([x - 13, y - 8, x + 9, y + 9], fill=body, outline=INK)
        for stripe in (-6, 1):
            p.line([(x + stripe, y - 7), (x + stripe, y + 8)], fill=INK, width=3)
        p.ellipse([x + 5, y - 5, x + 17, y + 6], fill=(70, 52, 48, 255), outline=INK)
        p.rectangle([x + 12, y - 2, x + 13, y - 1], fill=(255, 255, 255, 255))
        reach = 6 + round(math.sin(t * math.pi) * 8) if sting else 4
        p.polygon([(x - 13, y - 2), (x - 13 - reach, y + 2), (x - 13, y + 4)], fill=INK)

    return draw


def snail(mode):
    def draw(p, t, x, f):
        out = 1.0
        if mode == "hide":
            out = max(0.0, 1 - t * 1.4)
        stretch = round(math.sin(t * math.tau) * 2) if mode == "walk" else 0
        skin = (170, 190, 112, 255)
        if mode != "dead":
            head = x + 4 + round(12 * out) + stretch
            p.rounded_rectangle([x - 14 - stretch, f - 6, head, f], radius=3, fill=skin, outline=INK)
            if out > 0.3:
                for eye in (head - 5, head - 1):
                    p.line([(eye, f - 6), (eye + 2, f - 13)], fill=INK, width=1)
                    p.rectangle([eye + 1, f - 15, eye + 3, f - 13], fill=skin, outline=INK)
        sink = round(t * 8) if mode == "dead" else 0
        p.ellipse([x - 12, f - 21 + sink, x + 7, f - 3], fill=(178, 100, 64, 255), outline=INK)
        p.arc([x - 8, f - 17 + sink, x + 3, f - 7], 0, 300, fill=INK, width=2)

    return draw


def mobs():
    strip("Mob/Boar/Idle/Idle-Sheet", 48, 32, 4, boar(0.6))
    strip("Mob/Boar/Run/Run-Sheet", 48, 32, 6, boar(5))
    strip("Mob/Boar/Walk/Walk-Base-Sheet", 48, 32, 6, boar(3))
    strip("Mob/Boar/Hit-Vanish/Hit-Sheet", 48, 32, 4, boar(1, (236, 236, 236, 255)))
    strip("Mob/Small Bee/Attack/Attack-Sheet", 64, 64, 4, bee(sting=True))
    strip("Mob/Small Bee/Fly/Fly-Sheet", 64, 64, 4, bee())
    strip("Mob/Small Bee/Hit/Hit-Sheet", 64, 64, 4, bee(hurt=True))
    strip("Mob/Snail/walk-Sheet", 48, 32, 8, snail("walk"))
    strip("Mob/Snail/Hide-Sheet", 48, 32, 8, snail("hide"))
    strip("Mob/Snail/Dead-Sheet", 48, 32, 8, snail("dead"))


def speckle(pen, rng, x0, y0, x1, y1, colours, count, size=1):
    for _ in range(count):
        x, y = rng.randrange(x0, x1), rng.randrange(y0, y1)
        pen.rectangle([x, y, x + size - 1, y + size - 1], fill=rng.choice(colours))


def tiles():
    rng = random.Random(1)
    sheet, pen = canvas(400, 400)
    # (row, column) of the tiles the demo takes: grass, dirt, stone, water.
    # The demo tints stone from the third colour, so keep it as it is.
    for (row, column), base, flecks in (
        ((1, 1), (70, 83, 5), [(84, 100, 10), (56, 68, 4)]),
        ((3, 1), (28, 31, 10), [(36, 39, 14), (22, 24, 8)]),
        ((6, 1), (63, 54, 34), [(76, 66, 44), (52, 44, 28)]),
        ((17, 3), (49, 138, 175), [(72, 164, 200), (40, 118, 156)]),
    ):
        x, y = column * 16, row * 16
        pen.rectangle([x, y, x + 15, y + 15], fill=base + (255,))
        speckle(pen, rng, x, y, x + 15, y + 15, [c + (255,) for c in flecks], 26, 2)
    save(sheet, "Assets/Tiles")


def bushes():
    rng = random.Random(2)
    sheet, pen = canvas(336, 400)
    greens = [(52, 104, 46, 255), (70, 128, 52, 255), (90, 150, 60, 255)]
    for index in range(4):
        top = 5 + index * 96
        for _ in range(26):
            r = rng.randrange(12, 24)
            x = rng.randrange(210 + r, 334 - r)
            y = rng.randrange(top + 30, top + 86 - r // 2)
            pen.ellipse([x - r, y - r, x + r, min(y + r, top + 85)], fill=rng.choice(greens))
    save(sheet, "Assets/Tree-Assets")


def pine(pen, rng, left, top, width, height, leaf, layer):
    """One depth layer of a pine; layer 0 is drawn behind the others."""
    centre = left + width // 2
    if layer == 0:
        pen.rectangle([centre - 7, top + height // 4, centre + 7, top + height - 1], fill=(72, 50, 36, 255))
    shade = 0.6 + 0.2 * layer
    colour = tuple(int(c * shade) for c in leaf) + (255,)
    tiers = 9
    for tier in range(tiers):
        if tier % 3 != layer:
            continue
        y = top + 4 + tier * (height - 70) // tiers
        half = 14 + (width // 2 - 16) * (tier + 1) // tiers
        points = [(centre, y)]
        points += [(centre + half, y + 56)]
        for tooth in range(8, -9, -2):
            points.append((centre + half * tooth // 9, y + 56 + rng.randrange(-2, 12)))
        points.append((centre - half, y + 56))
        pen.polygon(points, fill=colour)


def trees():
    for name, leaf in (
        ("Green", (78, 150, 76)),
        ("Red", (190, 76, 58)),
        ("Dark", (50, 88, 78)),
        ("Golden", (222, 170, 58)),
        ("Yellow", (204, 200, 74)),
    ):
        sheet, pen = canvas(1344, 1200)
        for layer in range(3):
            pine(pen, random.Random(layer), layer * 112, 0, 107, 368, leaf, layer)
            pine(pen, random.Random(layer + 3), layer * 112, 391, 107, 313, leaf, layer)
        save(sheet, f"Trees/{name}-Tree")


def cabin():
    sheet, pen = canvas(408, 201)
    box(pen, 0, 170, 407, 200, (110, 104, 100, 255))
    for x in range(0, 408, 34):
        pen.line([(x, 170), (x, 200)], fill=INK, width=2)
    box(pen, 30, 70, 377, 170, (128, 82, 48, 255))
    for y in range(84, 170, 16):
        pen.line([(30, y), (377, y)], fill=(92, 58, 36, 255), width=3)
    pen.polygon([(8, 76), (60, 0), (347, 0), (400, 76)], fill=(150, 70, 52, 255), outline=INK)
    for y in range(14, 76, 14):
        pen.line([(60 - y * 52 // 76, y), (347 + y * 53 // 76, y)], fill=(110, 48, 38, 255), width=3)
    for x in (70, 150, 290):
        box(pen, x, 100, x + 40, 140, (255, 196, 92, 255))
        pen.line([(x + 20, 100), (x + 20, 140)], fill=INK, width=3)
        pen.line([(x, 120), (x + 40, 120)], fill=INK, width=3)
    box(pen, 216, 104, 254, 170, (80, 50, 32, 255))
    save(sheet, "cabin")


def backgrounds():
    rng = random.Random(4)
    strip_image, pen = canvas(896, 256)
    for x in range(8, 890, 22):
        height = rng.randrange(90, 230)
        pen.polygon([(x, 256 - height), (x - 26, 255), (x + 26, 255)], fill=(34, 62, 66, 255))
    pen.rectangle([0, 232, 895, 255], fill=(34, 62, 66, 255))
    save(strip_image, "Trees/Background")

    sky, pen = canvas(480, 272)
    for y in range(272):
        t = y / 271
        pen.line([(0, y), (479, y)], fill=(int(86 + 120 * t), int(150 + 80 * t), int(214 + 20 * t), 255))
    for _ in range(9):
        x, y = rng.randrange(20, 440), rng.randrange(20, 140)
        for part in range(4):
            r = rng.randrange(8, 18)
            pen.ellipse([x + part * 12 - r, y - r, x + part * 12 + r, y + r], fill=(236, 244, 250, 255))
    save(sky, "Background/Background")


if __name__ == "__main__":
    player()
    mobs()
    tiles()
    bushes()
    trees()
    cabin()
    backgrounds()
