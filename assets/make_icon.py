"""Icône de Suite, même famille D2 que les applis (C:\\Dev\\maquettes\\icones\\generer3.py).

Lancer : python -I assets/make_icon.py
Sort assets/icon.ico (16 → 256), assets/icon64.png et docs/img/icon-suite.png.
Symbole : une flèche qui descend dans un plateau (installer).
"""
import os
import sys

ICI = os.path.dirname(os.path.abspath(__file__))
MAQ = r"C:\Dev\maquettes\icones"
sys.path.insert(0, MAQ)
import generer as g  # noqa: E402
import generer3 as g3  # noqa: E402
import final as f  # noqa: E402

_glyphe = g.glyphe


def glyphe(nom, box, petit):
    if nom != "suite":
        return _glyphe(nom, box, petit)
    gg = g.G(box, petit)
    t = gg.t * 1.1
    gg.ligne([(0.5, 0.04), (0.5, 0.6)], ep=t)
    gg.ligne([(0.26, 0.38), (0.5, 0.62), (0.74, 0.38)], ep=t)
    gg.ligne([(0.06, 0.62), (0.06, 0.94), (0.94, 0.94), (0.94, 0.62)], ep=t)
    return gg.im


g.glyphe = glyphe
APP = ("Suite", 0x7FB2E5, None, "suite")

if __name__ == "__main__":
    imgs = {t: g.icone(g3.D2, APP, t) for t in set(f.TAILLES_ICO) | {128}}
    imgs[256].save(os.path.join(ICI, "icon.ico"), sizes=[(t, t) for t in f.TAILLES_ICO],
                   append_images=[imgs[t] for t in f.TAILLES_ICO if t != 256])
    imgs[64].save(os.path.join(ICI, "icon64.png"), optimize=True)
    imgs[128].save(os.path.join(ICI, "..", "docs", "img", "icon-suite.png"), optimize=True)
    print("ok")
