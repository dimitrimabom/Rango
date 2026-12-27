"""Refait la bannière, les images de présentation et celles de l'installateur, avec Edge : python brand/images.py"""
import subprocess, tempfile, pathlib, concurrent.futures as cf
ICI = pathlib.Path(__file__).resolve().parent
EDGE = r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"
TETE = f"""<!doctype html><meta charset=utf-8><base href="{ICI.as_uri()}/"><style>
{''.join(f"@font-face{{font-family:S;font-weight:{p};src:url(../ui/fonts/SchibstedGrotesk-{p}.ttf)}}" for p in (400,500,600,700,800))}
*{{box-sizing:border-box;margin:0}} body{{font-family:S;color:#14213D;overflow:hidden;position:relative;width:100vw;height:100vh}}
.f{{position:absolute;border-radius:12px;overflow:hidden;box-shadow:0 0 0 1px #14213D26,0 22px 50px #14213D38;background:#fff}} .f img{{display:block;width:100%}}
h1{{font-weight:800;letter-spacing:-.02em;line-height:1.08}} p{{line-height:1.42}}
.b{{position:absolute;bottom:0;border-radius:9px 9px 0 0}} .pl{{position:absolute;height:14px;border-radius:3px;background:#14213D}}
</style>"""

def boites(x, bas, haut, suite):
    out = ""
    for large, couleur in suite:
        out += f'<div class=b style="left:{x}px;bottom:{bas}px;width:{large}px;height:{haut}px;background:{couleur}"></div>'
        x += large + 6
    return out

O, J, B = "#F2672A", "#F5C52B", "#2F4B8F"
H = "repeating-linear-gradient(135deg,#B4C8DE 0 9px,#9FB4CC 9px 18px)"

banniere = f"""<body style="background:#BFD9F2">
<img src=rango.svg style="position:absolute;left:72px;top:62px;height:84px"><div style="position:absolute;left:172px;top:64px;font-weight:800;font-size:66px;line-height:84px;letter-spacing:-.02em">Rango</div>
<h1 style="position:absolute;left:72px;top:190px;width:560px;font-size:50px">Voyez ce qui<br>remplit votre PC.<br>Faites de la place.</h1>
<p style="position:absolute;left:72px;top:376px;width:500px;font-size:23px">Nettoyer, retirer les doublons, ranger.<br>Gratuit, pour Windows.</p>
<div style="position:absolute;left:492px;top:66px;width:160px;font-weight:500;font-size:19px;line-height:1.3">Développé par<img src=altplus-logo.svg style="display:block;width:160px;margin-top:9px"></div>
{boites(84, 44, 100, [(96,O),(132,J),(84,J),(150,B),(70,H)])}
<div class=pl style="left:72px;bottom:30px;width:580px"></div>
<div class=f style="left:700px;top:62px;width:860px"><img src=../docs/ecrans/vue.png></div>"""

def image(fond, titre, phrase, ecran):
    return f"""<body style="background:{fond}"><h1 style="position:absolute;left:80px;top:62px;font-size:58px">{titre}</h1>
<p style="position:absolute;left:80px;top:142px;width:1360px;font-size:27px">{phrase}</p>
<div class=f style="left:80px;top:220px;width:1440px"><img src=../docs/ecrans/{ecran}.png></div>"""

cote = f"""<body style="background:#BFD9F2"><img src=rango.svg style="position:absolute;left:32px;top:40px;height:66px">
<div style="position:absolute;left:30px;top:122px;font-weight:800;font-size:50px;letter-spacing:-.02em">Rango</div>
<div style="position:absolute;left:32px;top:216px;width:170px;font-weight:500;font-size:19px;line-height:1.3">Développé par<br>Developed by<img src=altplus-logo.svg style="display:block;width:170px;margin-top:9px"></div>
{boites(38, 50, 150, [(56,O),(84,J),(66,B),(34,H)])}<div class=pl style="left:28px;bottom:38px;width:272px;height:12px"></div>"""
logo = """<body style="display:grid;place-items:center;background:#fff"><img src=rango.svg style="height:86px">"""

import sys
FAIRE = [
    ("brand/banniere.png", 1600, 640, banniere),
    ("docs/images/nettoyer.png", 1600, 1050, image("#FFD9C8", "1. Nettoyez ce qui se recrée tout seul", "Caches, fichiers temporaires, restes d’installation. Vous voyez la place gagnée avant de valider.", "nettoyer")),
    ("docs/images/doublons.png", 1600, 1050, image("#FFE9A6", "2. Gardez un exemplaire, retirez les copies", "Les copies vont à la Corbeille. Un exemplaire reste toujours, et ceux de vos montages vidéo sont protégés.", "doublons")),
    ("docs/images/ranger.png", 1600, 1050, image("#BFD9F2", "3. Remettez les fichiers à leur place", "Musiques, images, documents : Rango propose, vous validez, et le rangement s’annule en un clic.", "ranger")),
    ("setup/images/cote.png", 328, 628, cote),
    ("setup/images/logo.png", 116, 116, logo),
]

def photo(t):
    nom, l, h, corps = t
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as d:
        page = pathlib.Path(d, "p.html"); page.write_text(TETE + corps, encoding="utf-8")
        sortie = ICI.parent / nom; sortie.parent.mkdir(parents=True, exist_ok=True)
        # Edge refuse les fenêtres très étroites : on photographie plus large, puis on coupe
        L, G = max(l, 600), max(h, 640)
        page.write_text((TETE + corps).replace("100vw", f"{l}px").replace("100vh", f"{h}px"), encoding="utf-8")
        subprocess.run([EDGE, "--headless=new", "--disable-gpu", "--hide-scrollbars", "--allow-file-access-from-files", f"--user-data-dir={d}\\e", f"--window-size={L},{G}", "--virtual-time-budget=3000", f"--screenshot={sortie}", page.as_uri()], check=True, capture_output=True, timeout=150)
        if (L, G) != (l, h):
            c = f"Add-Type -A System.Drawing;$i=[Drawing.Bitmap]::FromFile('{sortie}');$c=$i.Clone((New-Object Drawing.Rectangle 0,0,{l},{h}),$i.PixelFormat);$i.Dispose();$c.Save('{sortie}')"
            subprocess.run(["powershell", "-NoProfile", "-Command", c], check=True)
    return nom

FAIRE = [f for f in FAIRE if len(sys.argv) < 2 or any(a in f[0] for a in sys.argv[1:])]
with cf.ThreadPoolExecutor(2) as ex:
    for n in ex.map(photo, FAIRE): print(n)
