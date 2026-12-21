"""Render the frames the site's hero plays: the sample household after each key, as WebP.

Run from the repo root after `cargo build -p newo-desktop`; needs Pillow and cwebp.
The steps here and the beats in site/story.js must stay in step.
"""
import json, os, subprocess, tempfile
from PIL import Image, ImageDraw

def key(name, **mods): return dict(type="key", name=name, **mods)
def typed(text): return dict(type="type", text=text)

steps = [[], [key("j")], [key("j")], [key("t")], [key("Escape")], [key("2")], [key("j")],
         [key("k", cmd=True)], [typed("f")], [typed("u")], [typed("n")], [typed("d")],
         [key("Enter")], [key("6")]]
SCALE = 2

def lights(im):
    """macOS window buttons, where Rune's titlebar leaves room for them."""
    ss = 4
    layer = Image.new("RGBA", (im.width * ss, im.height * ss), (0, 0, 0, 0))
    d = ImageDraw.Draw(layer)
    for cx, fill, edge in ((23, (255, 95, 87), (224, 68, 62)), (46, (254, 188, 46), (222, 161, 35)),
                           (69, (40, 200, 64), (26, 171, 41))):
        x, y, r = cx * SCALE * ss, 22 * SCALE * ss, 6.5 * SCALE * ss
        d.ellipse((x - r, y - r, x + r, y + r), fill=edge)
        r -= 0.5 * SCALE * ss
        d.ellipse((x - r, y - r, x + r, y + r), fill=fill)
    return Image.alpha_composite(im.convert("RGBA"), layer.resize(im.size, Image.LANCZOS)).convert("RGB")

with tempfile.TemporaryDirectory() as tmp:
    events = []
    for i, step in enumerate(steps):
        for e in step:
            events.append(dict(e, t=round(0.1 + 0.25 * len(events), 2)))
        script = f"{tmp}/script.json"
        json.dump(events, open(script, "w"))
        for theme in ("dark", "light"):
            png = f"{tmp}/{theme}.png"
            subprocess.run(["./target/debug/newo-desktop", "--scene", "sample", "--script", script,
                            "--at", str(1.1 + 0.25 * len(events)), "--snap", png, "--size", "900x760",
                            "--scale", str(SCALE), "--theme", theme],
                           env=dict(os.environ, NEWO_DB=":memory:"), stdin=subprocess.DEVNULL,
                           capture_output=True, check=True)
            lights(Image.open(png)).save(png)
            subprocess.run(["cwebp", "-quiet", "-lossless", "-z", "9", png, "-o",
                            f"site/img/hero/{theme}-{i:02d}.webp"], check=True)
