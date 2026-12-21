"""Builds "Hind Figures": Hind's digits made tabular, for money.

Hind's digits are proportional and the font has no `tnum` feature, so amounts in a column don't
line up. For each weight this centres every digit on the widest digit's advance, keeps only the
characters amounts use, and renames the family. Hind is SIL OFL 1.1 with no Reserved Font Name.

    python3 make-figures.py    # from this directory; needs fontTools
"""

from fontTools import subset
from fontTools.ttLib import TTFont

AMOUNT_CHARS = "0123456789,.₹−- "

for weight in ("Regular", "Medium", "SemiBold"):
    font = TTFont(f"Hind-{weight}.ttf")
    cmap, glyf, hmtx = font.getBestCmap(), font["glyf"], font["hmtx"]
    digits = [cmap[ord(d)] for d in "0123456789"]
    width = max(hmtx[g][0] for g in digits)
    for g in digits:
        advance, lsb = hmtx[g]
        shift = (width - advance) // 2
        glyph = glyf[g]
        assert not glyph.isComposite(), f"{g} in {weight} is composite"
        glyph.coordinates.translate((shift, 0))
        glyph.recalcBounds(glyf)
        hmtx[g] = (width, lsb + shift)

    options = subset.Options()
    options.layout_features = []
    options.name_IDs = ["*"]
    subsetter = subset.Subsetter(options)
    subsetter.populate(unicodes=[ord(c) for c in AMOUNT_CHARS])
    subsetter.subset(font)

    for record in font["name"].names:
        if record.nameID in (1, 16):
            record.string = "Hind Figures"
        elif record.nameID in (4,):
            record.string = f"Hind Figures {weight}"
        elif record.nameID == 6:
            record.string = f"HindFigures-{weight}"
    font.save(f"HindFigures-{weight}.ttf")
    print(f"HindFigures-{weight}.ttf: digits {width} units wide")
