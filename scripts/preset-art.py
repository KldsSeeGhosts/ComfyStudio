#!/usr/bin/env python3
"""Draw the bundled cover pictures for the built-in workflows.

Every picture is drawn here from shapes, gradients and noise, so the app ships no
third-party art. Each one hints at what its workflow makes: a cel-shaded anime scene for
Anima, a photographic landscape for H3 Image, before and after for Edit and Upscale.

    python3 scripts/preset-art.py   # writes crates/comfy-studio-rune/assets/presets/*.jpg

Needs Pillow and numpy.
"""
import math
import os
import random

import numpy as np
from PIL import Image, ImageChops, ImageDraw, ImageFilter, ImageFont

W, H = 640, 480
S = 2  # drawn at twice the size, then scaled down for smooth edges
OUT = os.path.join(os.path.dirname(__file__), "..", "crates", "comfy-studio-rune", "assets", "presets")
FONT = os.path.join(os.path.dirname(__file__), "..", "crates", "comfy-studio-rune", "assets", "fonts", "InterVariable.ttf")


def lerp(a, b, t):
    return tuple(int(a[i] + (b[i] - a[i]) * t) for i in range(3))


def vgradient(w, h, stops):
    """Vertical gradient through (position, colour) stops."""
    y = np.linspace(0, 1, h)[:, None]
    out = np.zeros((h, w, 3))
    for (p0, c0), (p1, c1) in zip(stops, stops[1:]):
        m = (y >= p0) & (y <= p1)
        t = np.clip((y - p0) / max(p1 - p0, 1e-6), 0, 1)
        for i in range(3):
            out[..., i] = np.where(m, c0[i] + (c1[i] - c0[i]) * t, out[..., i])
    return out


def to_img(a):
    return Image.fromarray(np.clip(a, 0, 255).astype(np.uint8), "RGB")


def ridge(w, h, base, amp, seed, rough=0.5, octaves=6):
    """A mountain line: y for each x, from summed sine noise."""
    rng = random.Random(seed)
    xs = np.arange(w)
    y = np.full(w, float(base))
    a, f = amp, 1.5 / w
    for _ in range(octaves):
        ph = rng.uniform(0, 2 * math.pi)
        y += a * np.sin(xs * f * 2 * math.pi + ph) * rng.uniform(0.6, 1.0)
        a *= rough
        f *= 2.1
    return y


def fill_below(arr, ys, colour, alpha=1.0):
    h = arr.shape[0]
    yy = np.arange(h)[:, None]
    m = (yy >= ys[None, :]).astype(float)[..., None] * alpha
    arr[:] = arr * (1 - m) + np.array(colour)[None, None, :] * m


def grain(img, amount=6, seed=1):
    rng = np.random.default_rng(seed)
    a = np.asarray(img).astype(float)
    a += rng.normal(0, amount, a.shape[:2])[..., None]
    return to_img(a)


def vignette(img, k=0.35):
    w, h = img.size
    y, x = np.ogrid[:h, :w]
    d = np.sqrt(((x - w / 2) / (w / 2)) ** 2 + ((y - h / 2) / (h / 2)) ** 2)
    m = 1 - k * np.clip(d - 0.4, 0, 1) ** 1.5
    return to_img(np.asarray(img).astype(float) * m[..., None])


# ---------------------------------------------------------------- photographic landscapes

def photo_lake(dusk=False):
    w, h = W * S, H * S
    if dusk:
        sky = [(0, (22, 30, 62)), (0.35, (78, 72, 120)), (0.55, (214, 128, 110)), (0.62, (240, 176, 120))]
    else:
        sky = [(0, (62, 104, 160)), (0.3, (126, 164, 204)), (0.52, (236, 206, 168)), (0.62, (250, 224, 180))]
    a = vgradient(w, h, sky + [(1, (0, 0, 0))])
    horizon = int(h * 0.62)
    # Sun glow.
    yy, xx = np.ogrid[:h, :w]
    sx, sy = w * 0.64, horizon - h * 0.05
    d = np.sqrt((xx - sx) ** 2 + (yy - sy) ** 2)
    glow = np.exp(-d / (w * (0.08 if dusk else 0.12)))[..., None]
    a += glow * np.array((255, 214, 160) if not dusk else (255, 170, 120)) * 0.8
    # Mountains, far to near, fading into the air.
    layers = [
        (horizon - h * 0.22, h * 0.10, (150, 150, 182) if not dusk else (110, 92, 132), 11),
        (horizon - h * 0.12, h * 0.08, (98, 108, 140) if not dusk else (74, 62, 98), 23),
        (horizon - h * 0.04, h * 0.05, (52, 66, 84) if not dusk else (40, 36, 58), 37),
    ]
    for base, amp, col, seed in layers:
        ys = np.minimum(ridge(w, h, base, amp, seed), horizon)
        fill_below(a, ys, col)
    # Treeline on the near shore.
    ys = horizon - 6 - np.abs(ridge(w, h, 0, h * 0.025, 51, rough=0.8, octaves=9))
    fill_below(a, ys, (22, 32, 30) if not dusk else (16, 16, 26))
    # Water: the sky reflected, darker, with ripples.
    top = a[:horizon][::-1]
    water_h = h - horizon
    refl = top[:water_h] * 0.62
    ripple = (np.sin(np.arange(water_h)[:, None] * 0.9 + np.arange(w)[None, :] * 0.012) * 0.5 + 0.5)
    refl *= (0.92 + 0.08 * ripple)[..., None]
    a[horizon:] = refl
    img = to_img(a).filter(ImageFilter.GaussianBlur(1.2))
    # Near reeds, out of focus.
    d = ImageDraw.Draw(img)
    rng = random.Random(4)
    for _ in range(70):
        x = rng.uniform(0, w * 0.3)
        top_y = h - rng.uniform(h * 0.1, h * 0.32)
        d.line([(x, h), (x + rng.uniform(-30, 30), top_y)], fill=(14, 20, 16), width=rng.randint(4, 9))
    img = img.resize((W, H), Image.LANCZOS)
    return vignette(grain(img, 5), 0.4)


def photo_city():
    """Night street, out-of-focus lights: fast photoreal."""
    w, h = W * S, H * S
    a = vgradient(w, h, [(0, (12, 14, 28)), (0.6, (30, 26, 44)), (1, (18, 16, 24))])
    img = to_img(a)
    glow = Image.new("RGB", (w, h))
    d = ImageDraw.Draw(glow)
    rng = random.Random(9)
    palette = [(255, 170, 90), (255, 120, 140), (120, 180, 255), (255, 220, 150), (160, 130, 255)]
    for _ in range(90):
        r = rng.uniform(18, 70)
        x, y = rng.uniform(0, w), rng.uniform(h * 0.1, h * 0.75)
        c = rng.choice(palette)
        k = rng.uniform(0.25, 0.8)
        d.ellipse([x - r, y - r, x + r, y + r], fill=tuple(int(v * k) for v in c))
    glow = glow.filter(ImageFilter.GaussianBlur(6))
    img = ImageChops.add(img, glow)
    # Wet road with streaks.
    d = ImageDraw.Draw(img)
    for i in range(40):
        y = h * 0.78 + i * 6
        d.line([(0, y), (w, y)], fill=(40 - i // 2, 34 - i // 2, 50 - i // 2), width=6)
    streaks = Image.new("RGB", (w, h))
    sd = ImageDraw.Draw(streaks)
    for _ in range(14):
        x = rng.uniform(0, w)
        c = rng.choice(palette)
        sd.line([(x, h * 0.8), (x + rng.uniform(-20, 20), h)], fill=tuple(int(v * 0.5) for v in c), width=10)
    img = ImageChops.add(img, streaks.filter(ImageFilter.GaussianBlur(10)))
    img = img.resize((W, H), Image.LANCZOS)
    return vignette(grain(img, 6, 3), 0.45)


def photo_sign():
    """A lit sign on a brick wall: photoreal pictures with clean text."""
    w, h = W * S, H * S
    a = vgradient(w, h, [(0, (58, 40, 36)), (1, (30, 22, 22))])
    img = to_img(a)
    d = ImageDraw.Draw(img)
    rng = random.Random(5)
    bh, bw = 34, 92
    for row_i in range(h // bh + 1):
        off = (row_i % 2) * bw // 2
        for col_i in range(-1, w // bw + 2):
            x0, y0 = col_i * bw - off, row_i * bh
            k = rng.uniform(0.75, 1.15)
            d.rectangle([x0 + 3, y0 + 3, x0 + bw - 3, y0 + bh - 3], fill=(int(96 * k), int(52 * k), int(42 * k)))
    img = img.filter(ImageFilter.GaussianBlur(1.5))
    font = ImageFont.truetype(FONT, 210)
    try:
        font.set_variation_by_axes([700])
    except Exception:
        pass
    text = "Studio"
    box = d.textbbox((0, 0), text, font=font)
    tx, ty = (w - (box[2] - box[0])) / 2 - box[0], (h - (box[3] - box[1])) / 2 - box[1] - 20
    halo = Image.new("RGB", (w, h))
    ImageDraw.Draw(halo).text((tx, ty), text, font=font, fill=(255, 140, 70))
    img = ImageChops.add(img, halo.filter(ImageFilter.GaussianBlur(28)))
    img = ImageChops.add(img, halo.filter(ImageFilter.GaussianBlur(8)))
    ImageDraw.Draw(img).text((tx, ty), text, font=font, fill=(255, 236, 214))
    img = img.resize((W, H), Image.LANCZOS)
    return vignette(grain(img, 5, 8), 0.5)


# ---------------------------------------------------------------- anime, cel-shaded

def anime(seed=0, palette="day"):
    """A girl seen from behind on a hill under a big summer sky, in flat cel shading."""
    w, h = W * S, H * S
    if palette == "day":
        sky = [(0, (52, 120, 222)), (0.55, (128, 196, 248)), (1, (200, 236, 255))]
        cloud, cloud_shade = (255, 255, 255), (196, 214, 246)
        grass, grass_shade = (106, 190, 92), (66, 140, 78)
    else:
        sky = [(0, (54, 44, 120)), (0.5, (236, 126, 140)), (1, (255, 206, 150))]
        cloud, cloud_shade = (255, 226, 214), (226, 150, 170)
        grass, grass_shade = (70, 92, 120), (46, 60, 92)
    img = to_img(vgradient(w, h, sky))
    d = ImageDraw.Draw(img)
    rng = random.Random(seed + 3)
    # Towering cumulus: stacked circles, a flat shade on their lower side.
    for cx, cy, scale in [(w * 0.26, h * 0.42, 1.0), (w * 0.78, h * 0.34, 1.25)]:
        blobs = []
        for _ in range(16):
            r = rng.uniform(70, 150) * scale
            blobs.append((cx + rng.uniform(-190, 190) * scale, cy + rng.uniform(-170, 60) * scale, r))
        for x, y, r in blobs:
            d.ellipse([x - r, y - r + 26, x + r, y + r + 26], fill=cloud_shade)
        for x, y, r in blobs:
            d.ellipse([x - r * 0.94, y - r * 0.94, x + r * 0.94, y + r * 0.94], fill=cloud)
    # Hill, with a cel-shaded band.
    hill = [(0, h)]
    for i in range(0, w + 1, 20):
        hill.append((i, h * 0.72 + math.sin(i / w * math.pi * 1.2 + 0.4) * -40 + (i / w) * 60))
    hill.append((w, h))
    d.polygon(hill, fill=grass)
    shade = [(x, y + 70) for x, y in hill[1:-1]]
    d.polygon([(0, h)] + shade + [(w, h)], fill=grass_shade)
    # Grass blades along the crest.
    for x, y in hill[1:-1:2]:
        for k in range(3):
            bx = x + rng.uniform(-10, 10)
            d.polygon([(bx - 5, y + 6), (bx + rng.uniform(-14, 14), y - rng.uniform(16, 34)), (bx + 5, y + 6)], fill=grass_shade)
    # The girl, from behind: long dark hair over a sailor uniform.
    ink = (34, 30, 48)
    gx, gy = w * 0.56, h * 0.6
    u = 2.0
    def P(pts):
        return [(gx + x * u, gy + y * u) for x, y in pts]
    # Legs and socks.
    for side in (-1, 1):
        d.polygon(P([(side * 10, 150), (side * 30, 150), (side * 26, 270), (side * 12, 270)]), fill=(252, 228, 210), outline=ink, width=5)
        d.polygon(P([(side * 11, 225), (side * 27, 225), (side * 26, 270), (side * 12, 270)]), fill=(250, 250, 255), outline=ink, width=5)
    # Skirt, pleated.
    skirt = P([(-58, 92), (58, 92), (82, 170), (-82, 170)])
    d.polygon(skirt, fill=(46, 62, 120), outline=ink, width=6)
    for k in range(-3, 4):
        d.line(P([(k * 14, 96), (k * 22, 168)]), fill=(30, 42, 92), width=4)
    # Blouse and sailor collar.
    d.polygon(P([(-52, -20), (52, -20), (62, 96), (-62, 96)]), fill=(248, 250, 255), outline=ink, width=6)
    d.polygon(P([(-54, -18), (54, -18), (44, 40), (-44, 40)]), fill=(46, 62, 120), outline=ink, width=6)
    d.line(P([(-44, 30), (44, 30)]), fill=(250, 250, 255), width=6)
    # Arms.
    for side in (-1, 1):
        d.polygon(P([(side * 52, -14), (side * 70, -6), (side * 82, 92), (side * 64, 96)]), fill=(248, 250, 255), outline=ink, width=5)
        d.ellipse(P([(side * 74 - 11, 92), (side * 74 + 11, 114)]), fill=(252, 228, 210), outline=ink, width=4)
    # Head and long hair, with a highlight band.
    d.ellipse(P([(-46, -118), (46, -24)]), fill=(40, 34, 60), outline=ink, width=6)
    hair = P([(-50, -80), (50, -80), (64, 60), (40, 120), (10, 104), (-20, 124), (-58, 96), (-66, 30)])
    d.polygon(hair, fill=(40, 34, 60), outline=ink)
    d.arc(P([(-40, -110), (40, -50)]), 200, 340, fill=(110, 96, 160), width=10)
    # A bow tied at the back of the hair.
    for side in (-1, 1):
        d.polygon(P([(0, -66), (side * 30, -82), (side * 30, -50)]), fill=(220, 60, 80), outline=ink, width=4)
    d.ellipse(P([(-7, -73), (7, -59)]), fill=(196, 44, 66), outline=ink, width=3)
    # Petals drifting.
    for _ in range(18):
        x, y = rng.uniform(0, w), rng.uniform(h * 0.05, h * 0.9)
        r = rng.uniform(8, 14)
        d.ellipse([x - r, y - r / 2, x + r, y + r / 2], fill=(246, 150, 182), outline=(214, 110, 150), width=2)
    img = img.resize((W, H), Image.LANCZOS)
    return img


# ---------------------------------------------------------------- composites

def split(before, after, label_side=True):
    """Before on the left, after on the right, with a handle on the seam."""
    w, h = before.size
    out = before.copy()
    out.paste(after.crop((w // 2, 0, w, h)), (w // 2, 0))
    d = ImageDraw.Draw(out)
    d.line([(w // 2, 0), (w // 2, h)], fill=(255, 255, 255), width=3)
    r = 18
    d.ellipse([w // 2 - r, h // 2 - r, w // 2 + r, h // 2 + r], fill=(255, 255, 255))
    d.polygon([(w // 2 - 10, h // 2), (w // 2 - 3, h // 2 - 7), (w // 2 - 3, h // 2 + 7)], fill=(40, 40, 52))
    d.polygon([(w // 2 + 10, h // 2), (w // 2 + 3, h // 2 - 7), (w // 2 + 3, h // 2 + 7)], fill=(40, 40, 52))
    return out


def pixelate(img, k):
    w, h = img.size
    return img.resize((w // k, h // k), Image.BILINEAR).resize((w, h), Image.NEAREST)


def soft(img):
    w, h = img.size
    return img.resize((w // 4, h // 4), Image.BILINEAR).resize((w, h), Image.BICUBIC).filter(ImageFilter.GaussianBlur(2))


def vary():
    """Four takes of one scene in different light."""
    tiles = [photo_lake(False), anime(1, "day"), photo_lake(True), anime(2, "dusk")]
    out = Image.new("RGB", (W, H), (20, 20, 26))
    g = 8
    tw, th = (W - 3 * g) // 2, (H - 3 * g) // 2
    for i, t in enumerate(tiles):
        x, y = g + (i % 2) * (tw + g), g + (i // 2) * (th + g)
        out.paste(t.resize((tw, th), Image.LANCZOS), (x, y))
    return out


def clip():
    """A frame from a clip: the scene with motion streaks and film frames."""
    base = anime(4, "dusk")
    w, h = base.size
    streak = base.filter(ImageFilter.BoxBlur(0))
    a = np.asarray(streak).astype(float)
    for k in range(1, 6):
        a = a * 0.8 + np.roll(np.asarray(base).astype(float), k * 4, axis=1) * 0.2
    img = to_img(a)
    d = ImageDraw.Draw(img)
    for y0 in (0, h - 26):
        d.rectangle([0, y0, w, y0 + 26], fill=(12, 12, 16))
        for x in range(8, w, 28):
            d.rounded_rectangle([x, y0 + 7, x + 14, y0 + 19], radius=3, fill=(60, 60, 70))
    return img


def main():
    os.makedirs(OUT, exist_ok=True)
    lake = photo_lake(False)
    sign = photo_sign()
    art = {
        "photo-lake": lake,
        "photo-dusk": photo_lake(True),
        "photo-city": photo_city(),
        "photo-sign": sign,
        "anime": anime(0, "day"),
        "anime-dusk": anime(5, "dusk"),
        "edit": split(lake, photo_lake(True)),
        "upscale": split(pixelate(anime(0, "day"), 10), anime(0, "day")),
        "upscale-refine": split(soft(lake), lake),
        "upscale-photo": split(soft(sign), sign),
        "vary": vary(),
        "clip": clip(),
    }
    for name, img in art.items():
        img.save(os.path.join(OUT, f"{name}.jpg"), quality=82, optimize=True, progressive=True)
        print(name, os.path.getsize(os.path.join(OUT, f"{name}.jpg")))


if __name__ == "__main__":
    main()
