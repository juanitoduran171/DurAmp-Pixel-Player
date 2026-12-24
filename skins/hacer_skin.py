#!/usr/bin/env python3
"""Dibuja desde cero las skins "DurAmp" y "DurAmp AMOLED" (.wsz) con el logo y sus colores.
Uso: python3 hacer_skin.py [carpeta para revisar las hojas]   (necesita Pillow)"""
import io, os, random, sys, zipfile
from PIL import Image, ImageDraw

# Colores del logo
DARK, LIME, OLIVE, GRAY = (32, 44, 48), (229, 234, 49), (214, 214, 29), (154, 155, 151)
# Cada tema: fondos, bordes y tonos derivados. INK = texto sobre lima; BAR = barra de título
TEMAS = {
    'DurAmp': dict(
        BODY=(50, 66, 72), BODY_HI=(74, 94, 101), BODY_LO=(24, 33, 36), BAR=DARK, GRID=DARK, INK=DARK,
        SCREEN=(17, 24, 27), BTN=(38, 52, 57), BTN_HI=(88, 108, 114), DIM=(98, 106, 42), TXT=(201, 204, 196),
        NBG=(24, 33, 36), SEL=(75, 83, 32)),
}
# Los mismos marcos, con negro puro detrás del listado y de la letra (en pantallas AMOLED esos píxeles se apagan)
TEMAS['DurAmp AMOLED'] = dict(TEMAS['DurAmp'], NBG=(0, 0, 0))
KEY = (255, 0, 255)  # huecos sin uso

FONT = {k: v.split() for k, v in {
 'A': '.##. #..# #### #..# #..#', 'B': '###. #..# ###. #..# ###.', 'C': '.### #... #... #... .###',
 'D': '###. #..# #..# #..# ###.', 'E': '#### #... ###. #... ####', 'F': '#### #... ###. #... #...',
 'G': '.### #... #.## #..# .###', 'H': '#..# #..# #### #..# #..#', 'I': '### .#. .#. .#. ###',
 'J': '..## ...# ...# #..# .##.', 'K': '#..# #.#. ##.. #.#. #..#', 'L': '#... #... #... #... ####',
 'M': '#...# ##.## #.#.# #...# #...#', 'N': '#..# ##.# #.## #..# #..#', 'O': '.##. #..# #..# #..# .##.',
 'P': '###. #..# ###. #... #...', 'Q': '.##. #..# #..# #.#. .#.#', 'R': '###. #..# ###. #.#. #..#',
 'S': '.### #... .##. ...# ###.', 'T': '### .#. .#. .#. .#.', 'U': '#..# #..# #..# #..# .##.',
 'V': '#..# #..# #..# .##. .##.', 'W': '#...# #...# #.#.# ##.## #...#', '€': '### #.. ##. #.. ###', 'X': '#..# #..# .##. #..# #..#',
 'Y': '#.# #.# .#. .#. .#.', 'Z': '#### ...# .##. #... ####',
 '0': '.##. #..# #..# #..# .##.', '1': '.#. ##. .#. .#. ###', '2': '###. ...# .##. #... ####',
 '3': '###. ...# .##. ...# ###.', '4': '#..# #..# #### ...# ...#', '5': '#### #... ###. ...# ###.',
 '6': '.##. #... ###. #..# .##.', '7': '#### ...# ..#. .#.. .#..', '8': '.##. #..# .##. #..# .##.',
 '9': '.##. #..# .### ...# .##.', '"': '#.# #.# ... ... ...', '@': '.##. #.## #.## #... .###',
 '…': '.... .... .... .... #.#.', '.': '.. .. .. .. #.', ':': '.. #. .. #. ..', '(': '.# #. #. #. .#',
 ')': '#. .# .# .# #.', '-': '... ... ### ... ...', "'": '#. #. .. .. ..', '!': '#. #. #. .. #.',
 '_': '.... .... .... .... ####', '+': '... .#. ### .#. ...', '\\': '#... #... .#.. ..#. ..#.',
 '/': '..#. ..#. .#.. #... #...', '[': '## #. #. #. ##', ']': '## .# .# .# ##', '^': '.#. #.# ... ... ...',
 '&': '.#.. #.#. .#.. #.#. .#.#', '%': '#..# ..#. .#.. #..# ....', ',': '.. .. .. .# #.',
 '=': '... ### ... ### ...', '$': '.### ##.. .##. ..## ###.', '#': '.#.# #### .#.# #### .#.#',
 'Å': '.##. .... .##. #### #..#', 'Ö': '#..# .##. #..# #..# .##.', 'Ä': '#..# .##. #..# #### #..#',
 '?': '###. ...# .##. .... .#..', '*': '#.# .#. #.# ... ...', ' ': '.. .. .. .. ..',
}.items()}
FONT['Μ'] = '#..# #### #..# #..# #..#'.split()  # 'µ' y 'ω' en mayúscula
FONT['Ω'] = '#..# #..# #..# #### #..#'.split()


def sheet(w, h, c=None): return Image.new('RGB', (w, h), c or BODY)


def box(im, x, y, w, h, fill, edge=None, hi=None):
    d = ImageDraw.Draw(im)
    d.rectangle((x, y, x + w - 1, y + h - 1), fill=fill, outline=edge)
    if hi: d.line((x + 1, y, x + w - 2, y), fill=hi)


def text_w(s): return sum(len(FONT[c][0]) + 1 for c in s.upper()) - 1


def text(im, s, x, y, col):
    for ch in s.upper():
        g = FONT[ch]
        for j, row in enumerate(g):
            for i, p in enumerate(row):
                if p == '#': im.putpixel((x + i, y + j), col)
        x += len(g[0]) + 1


def ctext(im, s, x, y, w, col): text(im, s, x + (w - text_w(s)) // 2, y, col)


def icon(im, rows, x, y, col):
    for j, r in enumerate(rows):
        for i, p in enumerate(r):
            if p == '#': im.putpixel((x + i, y + j), col)


# El logo: triángulos en las coordenadas del original (27..234 x 25..283)
# Logo © Juanito Durán, todos los derechos reservados: no está cubierto por la licencia MIT (ver README)
LOGO = [(LIME, 27, 25, 96, 68, 27, 111), (DARK, 96, 68, 96, 154, 27, 111), (LIME, 96, 68, 165, 111, 96, 154),
        (LIME, 27, 111, 96, 154, 27, 197), (OLIVE, 27, 197, 96, 154, 96, 240), (OLIVE, 96, 154, 165, 197, 96, 240),
        (DARK, 165, 111, 165, 197, 96, 154), (GRAY, 165, 111, 234, 154, 165, 197), (DARK, 27, 197, 96, 240, 27, 283)]


def logo(im, x, y, h):
    k = 16
    w = round(h * 207 / 258)
    big = im.crop((x, y, x + w, y + h)).resize((w * k, h * k), 0)
    d = ImageDraw.Draw(big)
    f = h * k / 258
    for c, *p in LOGO:
        d.polygon([((p[i] - 27) * f, (p[i + 1] - 25) * f) for i in (0, 2, 4)], fill=c)
    im.paste(big.resize((w, h), Image.LANCZOS), (x, y))


def facets(im, x0, y0, w, h, seed, side=26):
    """Fondo de triángulos como los del logo, en tonos apenas distintos."""
    rnd = random.Random(seed)
    big = Image.new('RGB', (w, h), BODY)
    d = ImageDraw.Draw(big)
    cw = round(side * 69 / 86)
    for i in range(-1, w // cw + 2):
        for j in range(-2, h // side + 3):
            x, y = i * cw, j * side + (side // 2 if i % 2 else 0)
            for tri in ([(x, y), (x + cw, y + side // 2), (x, y + side)],
                        [(x + cw, y - side // 2), (x + cw, y + side // 2), (x, y)]):
                k = rnd.choice((-7, -4, -2, 0, 2, 5))
                d.polygon(tri, fill=tuple(c + k for c in BODY))
    im.paste(big, (x0, y0))


def button(im, x, y, w, h, down=False, on=False):
    fill = LIME if down else (OLIVE if on else BTN)
    box(im, x, y, w, h, fill, BODY_LO, None if down else ((240, 243, 130) if on else BTN_HI))
    return INK if down or on else LIME


def chevrons(im, x0, x1, y, col, phase=0):
    """Fila de triangulitos ▸▸▸ cada 5 px (como la punta del logo)."""
    for x in range(x0, x1):
        k = (x - phase) % 5
        if k < 3:
            for j in range(k, 5 - k): im.putpixel((x, y + j), col)


def win_buttons(im, x, y, kind, down):
    box(im, x, y, 9, 9, LIME if down else BAR)
    c = INK if down else (GRAY if kind != 'logo' else LIME)
    icon(im, {'close': ['#...#', '.#.#.', '..#..', '.#.#.', '#...#'], 'min': ['', '', '', '', '#####'],
              'shade': ['#####', '#...#', '#####', '', ''],
              'logo': ['#....', '###..', '#####', '###..', '#....']}[kind], x + 2, y + 2, c)


def titlebar(im, x, y, w, title, active=True, buttons=('min', 'shade', 'close'), lg=True):
    box(im, x, y, w, 14, BAR)
    ImageDraw.Draw(im).line((x, y + 13, x + w - 1, y + 13), fill=LIME if active else DIM)
    tw = text_w(title)
    tx = x + (w - tw) // 2
    end = x + w - {3: 35, 1: 15}[len(buttons)]
    chevrons(im, x + 20, tx - 6, y + 4, DIM)
    chevrons(im, tx + tw + 6, end, y + 4, DIM, 0)
    text(im, title, tx, y + 4, LIME if active else GRAY)
    if lg: win_buttons(im, x + 6, y + 3, 'logo', False)
    for i, b in enumerate(reversed(buttons)): win_buttons(im, x + w - 11 - i * 10, y + 3, b, False)


def screen(im, x, y, w, h):
    box(im, x, y, w, h, SCREEN, BODY_LO)
    ImageDraw.Draw(im).line((x, y + h, x + w - 1, y + h), fill=BODY_HI)


def border(im, x, y, w, h):
    ImageDraw.Draw(im).rectangle((x, y, x + w - 1, y + h - 1), outline=BODY_LO)


def hacer(nombre):
    """Dibuja todas las hojas con el tema y escribe el .wsz."""
    globals().update(TEMAS[nombre])
    S = {}

    # ---------------------------------------------------------------- ventana principal
    m = S['main'] = sheet(275, 116)
    facets(m, 0, 0, 275, 116, 7)
    border(m, 0, 0, 275, 116)
    screen(m, 9, 21, 95, 44)
    screen(m, 108, 23, 160, 14)
    screen(m, 108, 40, 20, 11)
    screen(m, 153, 40, 15, 11)
    text(m, 'kbps', 131, 43, TXT)
    text(m, 'khz', 171, 43, TXT)
    for y in (30, 34): box(m, 72, y, 2, 2, LIME)
    logo(m, 246, 85, 27)

    t = S['titlebar'] = sheet(344, 87, KEY)
    for i, k in enumerate(('logo', 'min', 'close')):
        win_buttons(t, i * 9, 0, k, False)
        win_buttons(t, i * 9, 9, k, True)
    win_buttons(t, 0, 18, 'shade', False)
    win_buttons(t, 9, 18, 'shade', True)
    for y, a in ((0, True), (15, False), (29, True), (42, False), (57, True), (72, False)):
        titlebar(t, 27, y, 275, 'DurAmp', a)
    for x, y in ((304, 0), (312, 0)) + tuple((304 + 8 * i, 44) for i in range(5)):
        box(t, x, y, 8, 43, SCREEN)
        d = ImageDraw.Draw(t)
        for j in range(5):  # columna de triangulitos en lugar de O A I D U
            yy = y + 4 + j * 8
            for k in range(3): d.line((x + 2 + k, yy + k, x + 2 + k, yy + 4 - k), fill=DIM)

    c = S['cbuttons'] = sheet(136, 36, KEY)
    ICONS = {
        0: ['#....#', '#...##', '#..###', '#.####', '#..###', '#...##', '#....#'],
        1: ['#.....', '###...', '#####.', '######', '#####.', '###...', '#.....'],
        2: ['##..##'] * 7, 3: ['######'] * 6,
        4: ['#....#', '##...#', '###..#', '####.#', '###..#', '##...#', '#....#'],
        5: ['...##...', '..####..', '.######.', '########', '........', '########']}
    for i, (x, w, h) in enumerate(((0, 23, 18), (23, 23, 18), (46, 23, 18), (69, 23, 18), (92, 22, 18), (114, 22, 16))):
        for down in (0, 1):
            col = button(c, x, down * h, w, h, bool(down))
            ic = ICONS[i]
            icon(c, ic, x + (w - len(ic[0])) // 2, down * h + (h - len(ic)) // 2, col)

    n = S['numbers'] = sheet(99, 13, SCREEN)
    SEG = ['abcdef', 'bc', 'abged', 'abgcd', 'fgbc', 'afgcd', 'afgedc', 'abc', 'abcdefg', 'abcdfg', '']
    R = {'a': (2, 0, 6, 1), 'b': (7, 1, 8, 5), 'c': (7, 7, 8, 11), 'd': (2, 11, 6, 12), 'e': (0, 7, 1, 11),
         'f': (0, 1, 1, 5), 'g': (2, 6, 6, 6)}
    d = ImageDraw.Draw(n)
    for i, segs in enumerate(SEG):
        for s in segs:
            a = R[s]
            d.rectangle((i * 9 + a[0], a[1], i * 9 + a[2], a[3]), fill=LIME)

    p = S['playpaus'] = sheet(42, 9, SCREEN)
    icon(p, ['#....', '###..', '#####', '#####', '#####', '###..', '#....'], 2, 1, LIME)
    icon(p, ['##.##'] * 7, 11, 1, GRAY)
    icon(p, ['#####'] * 5, 20, 2, GRAY)

    s = S['monoster'] = sheet(58, 24)
    for y, col, bg in ((0, INK, LIME), (12, BODY_HI, BTN)):
        for x, w, tx in ((0, 29, 'st€r€o'), (29, 27, 'mono')):
            box(s, x + 1, y + 1, w - 1, 9, bg)
            ctext(s, tx, x + 1, y + 3, w - 1, col)

    s = S['shufrep'] = sheet(92, 85, KEY)
    for i, (on, down) in enumerate(((0, 0), (0, 1), (1, 0), (1, 1))):
        y = i * 15
        col = button(s, 28, y, 47, 15, down, on)
        ctext(s, 'shuffle', 28, y + 5, 47, col)
        col = button(s, 0, y, 28, 15, down, on)
        icon(s, ['..#......', '.########', '..#.....#', '#.......#', '#.....#..', '########.', '......#..'], 9, y + 4, col)
    for on in (0, 1):
        for down in (0, 1):
            for k, tx in enumerate(('EQ', 'PL')):
                x, y = k * 23 + down * 46, 61 + on * 12
                ctext(s, tx, x, y + 4, 23, button(s, x, y, 23, 12, down, on))


    def thumb(im, x, y, w, h, down):
        box(im, x, y, w, h, OLIVE if down else LIME, BODY_LO)
        d = ImageDraw.Draw(im)
        if w > h:
            for k in range(-1, 2): d.line((x + w // 2 + k * 2, y + 3, x + w // 2 + k * 2, y + h - 4), fill=INK)
        else:
            for k in range(-1, 2): d.line((x + 3, y + h // 2 + k * 2, x + w - 4, y + h // 2 + k * 2), fill=INK)


    s = S['posbar'] = sheet(307, 10)
    box(s, 0, 2, 248, 6, SCREEN, BODY_LO)
    thumb(s, 248, 0, 29, 10, False)
    thumb(s, 278, 0, 29, 10, True)

    mix = lambda a, b, f: tuple(round(a[i] + (b[i] - a[i]) * f) for i in range(3))
    for name in ('volume', 'balance'):
        s = S[name] = sheet(68, 433)
        for i in range(28):
            y = i * 15
            x0, w = (0, 68) if name == 'volume' else (9, 38)
            box(s, x0, y + 4, w, 6, SCREEN, BODY_LO)
            if name == 'volume':
                if i: box(s, 1, y + 5, 7 + i * 2, 4, mix(DIM, LIME, i / 27))
            else:
                box(s, x0 + 1, y + 5, w - 2, 4, mix(SCREEN, LIME, i / 27))
                box(s, x0 + w // 2 - 1, y + 5, 2, 4, GRAY)
        thumb(s, 0, 422, 14, 11, True)
        thumb(s, 15, 422, 14, 11, False)

    s = S['text'] = sheet(155, 18, SCREEN)
    for row, chars in enumerate(('ABCDEFGHIJKLMNOPQRSTUVWXYZ"@', "0123456789….:()-'!_+\\/[]^&%,=$#", 'ÅÖÄ?*')):
        for i, ch in enumerate(chars):  # celdas de 5 px: M y W más angostas
            text(s, {'M': 'µ', 'W': 'ω'}.get(ch, ch), i * 5, row * 6, LIME)

    # ---------------------------------------------------------------- ecualizador
    e = S['eqmain'] = sheet(275, 315, KEY)
    facets(e, 0, 0, 275, 116, 11)
    border(e, 0, 0, 275, 116)
    screen(e, 85, 16, 115, 21)
    for y, tx in ((43, '+12'), (67, '0'), (91, '-12')):
        text(e, tx, 66 - text_w(tx), y - 2, GRAY)
        d = ImageDraw.Draw(e)
        d.line((36, y, 41, y), fill=GRAY)
        for i in range(11): d.line((72 + i * 18, y, 75 + i * 18, y), fill=BODY_HI)
    ctext(e, 'pre', 21, 106, 14, TXT)
    for i, tx in enumerate('60 170 310 600 1K 3K 6K 12K 14K 16K'.split()): ctext(e, tx, 77 + i * 18, 106, 16, TXT)
    win_buttons(e, 0, 116, 'close', False)
    win_buttons(e, 0, 125, 'close', True)
    for x, tx, on, down in ((10, 'on', 0, 0), (36, 'auto', 0, 0), (69, 'on', 1, 0), (95, 'auto', 1, 0),
                            (128, 'on', 0, 1), (154, 'auto', 0, 1), (187, 'on', 1, 1), (213, 'auto', 1, 1)):
        w = 26 if tx == 'on' else 32
        ctext(e, tx, x, 123, w, button(e, x, 119, w, 12, down, on))
    titlebar(e, 0, 134, 275, 'Equalizer', True, ('close',))
    titlebar(e, 0, 149, 275, 'Equalizer', False, ('close',))
    thumb(e, 0, 164, 11, 11, False)
    thumb(e, 0, 176, 11, 11, True)
    for y, down in ((164, 0), (176, 1)): ctext(e, 'presets', 224, y + 4, 44, button(e, 224, y, 44, 12, down))
    for i in range(28):  # barra desde el centro hasta el tirador
        x, y = 13 + (i % 14) * 15, 164 + (i // 14) * 65
        box(e, x, y, 14, 63, BODY)
        box(e, x + 4, y, 6, 63, SCREEN, BODY_LO)
        ty = round((1 - i / 27) * 52 + 5.5)
        a, b = min(31, ty), max(31, ty)
        box(e, x + 5, y + a, 4, b - a + 1, LIME if i > 13 else GRAY)
    box(e, 0, 294, 113, 19, SCREEN)
    ImageDraw.Draw(e).line((0, 303, 112, 303), fill=GRID)
    for i in range(1, 9): ImageDraw.Draw(e).line((round(i * 112 / 9), 294, round(i * 112 / 9), 312), fill=GRID)
    ImageDraw.Draw(e).line((0, 314, 112, 314), fill=GRAY)
    for y in range(19): e.putpixel((115, 294 + y), mix(LIME, GRAY, max(0, (y - 9) / 9)))


    # ---------------------------------------------------------------- marcos (lista y carátula)
    def top_piece(im, x, y, w, active=True, chev=None, h=20, tx=None, phase=0):
        """Trozo del borde de arriba: barra de título (14) y cuerpo hasta los 20 px."""
        box(im, x, y, w, 14, BAR)
        ImageDraw.Draw(im).line((x, y + 13, x + w - 1, y + 13), fill=LIME if active else DIM)
        box(im, x, y + 14, w, h - 14, BODY)
        ImageDraw.Draw(im).line((x, y + h - 1, x + w - 1, y + h - 1), fill=BODY_LO)
        if chev: chevrons(im, x + chev[0], x + chev[1], y + 4, DIM, x + phase)
        if tx: ctext(im, tx, x, y + 4, w, LIME if active else GRAY)


    def left_edge(im, x, y, h):
        for yy in range(y, y + h):
            im.putpixel((x, yy), BODY_LO)


    pl = S['pledit'] = sheet(280, 186, KEY)
    for y, a in ((0, True), (21, False)):
        top_piece(pl, 0, y, 25, a, (20, 25))
        win_buttons(pl, 6, y + 3, 'logo', False)
        top_piece(pl, 26, y, 100, a, tx='Playlist')
        tw = text_w('Playlist')
        tx0 = (100 - tw) // 2
        chevrons(pl, 26, 26 + tx0 - 6, y + 4, DIM, 26)
        chevrons(pl, 26 + tx0 + tw + 6, 126, y + 4, DIM, 26)
        top_piece(pl, 127, y, 25, a, (0, 25))
        top_piece(pl, 153, y, 25, a, (0, 3))
        win_buttons(pl, 157, y + 3, 'shade', False)
        win_buttons(pl, 167, y + 3, 'close', False)
        left_edge(pl, 0, y, 20)
        for yy in range(y, y + 20): pl.putpixel((177, yy), BODY_LO)
    box(pl, 0, 42, 12, 29, BODY)
    left_edge(pl, 0, 42, 29)
    left_edge(pl, 11, 42, 29)
    box(pl, 31, 42, 20, 29, BODY)
    left_edge(pl, 31, 42, 29)
    left_edge(pl, 50, 42, 29)
    box(pl, 35, 42, 10, 29, SCREEN)
    win_buttons(pl, 52, 42, 'close', True)
    win_buttons(pl, 62, 42, 'shade', True)
    thumb(pl, 52, 53, 8, 18, False)
    thumb(pl, 61, 53, 8, 18, True)
    box(pl, 179, 0, 25, 38, BODY)
    box(pl, 205, 0, 75, 38, BODY)
    d = ImageDraw.Draw(pl)
    for x, w in ((179, 25), (205, 75)):
        d.line((x, 0, x + w - 1, 0), fill=BODY_LO)
        d.line((x, 37, x + w - 1, 37), fill=BODY_LO)
    box(pl, 0, 72, 125, 38, BODY)
    box(pl, 126, 72, 150, 38, BODY)
    for x, w in ((0, 125), (126, 150)):
        d.line((x, 72, x + w - 1, 72), fill=BODY_LO)
        d.line((x, 109, x + w - 1, 109), fill=BODY_LO)
    left_edge(pl, 0, 72, 38)
    left_edge(pl, 275, 72, 38)
    for x, tx in ((11, 'add'), (40, 'rem'), (69, 'sel'), (98, 'misc')):
        ctext(pl, tx, x, 88, 25, button(pl, x, 81, 25, 18))
    col = button(pl, 126 + 102, 81, 25, 18)
    ctext(pl, 'list', 228, 84, 25, col)
    ctext(pl, 'opts', 228, 91, 25, col)
    screen(pl, 126 + 5, 72 + 8, 94, 10)
    screen(pl, 126 + 64, 72 + 21, 35, 10)
    MINI = (['#...#', '#..##', '#.###', '#..##', '#...#'], ['#....', '###..', '#####', '###..', '#....'], ['##.##'] * 5,
            ['#####'] * 5, ['#...#', '##..#', '###.#', '##..#', '#...#'], ['..#..', '.###.', '#####', '.....', '#####'])
    for i, ic in enumerate(MINI): icon(pl, ic, 126 + 7 + round(i * 9.5), 72 + 24, LIME)
    for y, ic in ((76, ['..#..', '.###.', '#####']), (81, ['#####', '.###.', '..#..'])): icon(pl, ic, 126 + 137, y, LIME)
    logo(pl, 126 + 134, 72 + 18, 16)

    g = S['gen'] = sheet(194, 109, KEY)
    for y, a in ((0, True), (21, False)):
        top_piece(g, 0, y, 25, a, (20, 25))
        win_buttons(g, 6, y + 3, 'logo', False)
        top_piece(g, 26, y, 25, a, (0, 20))
        top_piece(g, 52, y, 25, a)
        top_piece(g, 78, y, 25, a, (5, 25))
        top_piece(g, 104, y, 25, a, (0, 25))
        top_piece(g, 130, y, 25, a, (0, 10))
        win_buttons(g, 144, y + 3, 'close', False)
        left_edge(g, 0, y, 20)
        left_edge(g, 154, y, 20)
    for x, w, h in ((127, 11, 29), (139, 8, 29), (158, 11, 24), (170, 8, 24)):
        box(g, x, 42, w, h, BODY)
        left_edge(g, x if w == 11 else x + w - 1, 42, h)
        left_edge(g, x + w - 1 if w == 11 else x, 42, h)
    win_buttons(g, 148, 42, 'close', True)
    d = ImageDraw.Draw(g)
    for x, y, w in ((0, 42, 125), (0, 57, 125), (127, 72, 25)):
        box(g, x, y, w, 14, BODY)
        d.line((x + (11 if (x, y) == (0, 42) else 0), y, x + w - 1 - (8 if y == 57 else 0), y), fill=BODY_LO)
        d.line((x, y + 13, x + w - 1, y + 13), fill=BODY_LO)
    left_edge(g, 0, 42, 14)
    left_edge(g, 124, 57, 14)
    for y0, colr in ((88, LIME), (96, GRAY)):  # alfabeto del título
        x = 1
        for ch in 'ABCDEFGHIJKLMNOPQRSTUVWXYZ':
            w = len(FONT[ch][0])
            box(g, x, y0, w + 2, 7, BAR)
            text(g, ch, x + 1, y0 + 1, colr)
            x += w + 3

    x = S['genex'] = sheet(130, 75, KEY)
    #        fondo    texto    ventana  borde/hi
    for px, col in ((48, NBG), (50, TXT), (52, BODY), (54, TXT), (56, LIME), (58, BODY_LO), (60, BODY_LO), (62, BODY_HI),
                    (64, SCREEN), (66, TXT), (68, INK), (70, BTN), (72, LIME), (74, BTN), (76, LIME), (78, INK),
                    (80, LIME), (82, OLIVE), (84, LIME), (86, DIM), (88, GRAY), (90, DIM)):
        x.putpixel((px, 0), col)

    PLEDIT = '[Text]\r\nNormal=#%02X%02X%02X\r\nCurrent=#%02X%02X%02X\r\nNormalBG=#%02X%02X%02X\r\nSelectedBG=#%02X%02X%02X\r\nFont=Arial\r\n' % (*TXT, *LIME, *NBG, *SEL)
    vis = [SCREEN, (30, 41, 45)] + [mix(LIME, (92, 104, 62), i / 15) for i in range(16)] + \
          [LIME, OLIVE, mix(OLIVE, GRAY, .5), GRAY, DIM] + [GRAY]
    VIS = ''.join('%d,%d,%d,\r\n' % v for v in vis)

    out = os.path.join(os.path.dirname(os.path.abspath(__file__)), '../app/src/main/assets/skins', nombre + '.wsz')  # viene en el APK
    with zipfile.ZipFile(out, 'w', zipfile.ZIP_DEFLATED) as z:
        def put(name, data):
            z.writestr(zipfile.ZipInfo(name, (2026, 12, 24, 0, 0, 0)), data, zipfile.ZIP_DEFLATED)
        for k, im in S.items():
            b = io.BytesIO()
            im.save(b, 'BMP')
            put(k.upper() + '.BMP', b.getvalue())
        put('PLEDIT.TXT', PLEDIT)
        put('VISCOLOR.TXT', VIS)
    print(out, os.path.getsize(out), 'bytes')

    if len(sys.argv) > 1:  # hojas juntas, para revisar
        o = Image.new('RGB', (640, 560), KEY)
        for k, a, b in (('main', 0, 0), ('titlebar', 0, 120), ('shufrep', 0, 212), ('cbuttons', 100, 212), ('playpaus', 100, 255),
                        ('monoster', 150, 255), ('text', 180, 285), ('posbar', 0, 305), ('eqmain', 350, 0), ('pledit', 0, 320),
                        ('gen', 290, 320), ('numbers', 490, 320), ('volume', 570, 120)): o.paste(S[k], (a, b))
        o.resize((1920, 1680), 0).save(os.path.join(sys.argv[1], nombre + '.png'))


for tema in TEMAS: hacer(tema)
