"""Flags off-system colours, text sizes and radii in the window's draw code.

Runs before the tests in platform/dev test and studio/build --test.
On its own, from the repository root: python3 -B blood/design_lint.py
Tokens live in paint.blood and controls.blood. Radii under 3px draw glyph geometry (dots, ticks) and a radius of half
the rectangle's height draws a pill or circle; neither is checked. Each entry in KEEP is a
deliberate exception with its reason.
"""
import glob, os, re, sys

ROOT = os.path.dirname(os.path.abspath(__file__))
SKIP_DIRS = ('exports/', 'imports/', 'studio/', 'agent/', 'phrases/', 'storage/', 'model/', 'device/', 'takes/', 'midi/', 'catalog/')
TOKEN_FILES = ('paint.blood', 'controls.blood', 'icons.blood')
KEEP = {
    ('grid_board.blood', '0x211915'): 'dark ink printed on the gold Grid module cards',
    ('grid_model.blood', '0xf6c773'): 'Grid module identity colour (gold), part of the instrument',
    ('grid_model.blood', '0x6bd5c5'): 'Grid module identity colour (jade), part of the instrument',
    ('roll_draw.blood', '0xd8d5ce'): 'ivory piano key face, a picture of a key rather than chrome',
    ('roll_draw.blood', '0xb9b6b1'): 'shaded piano key in the scale-only key view',
    ('roll_draw.blood', '0x2a2a30'): 'black piano key face',
}
SIZE_ARG = {'text': 4, 'text_pair': 6}
RADIUS_ARG = {'fill': 3, 'outline': 3, 'alpha_fill': 4}
NUMBER = re.compile(r'^-?\d+(\.\d+)?$')


def args_after(src, i):
    depth, start, out, quoted = 0, i, [], False
    while i < len(src):
        ch = src[i]
        if ch == '"' and src[i - 1] != '\\':
            quoted = not quoted
        elif not quoted:
            if ch in '([{':
                depth += 1
            elif ch in ')]}':
                if depth == 0:
                    out.append(src[start:i].strip())
                    return out
                depth -= 1
            elif ch == ',' and depth == 0:
                out.append(src[start:i].strip())
                start = i + 1
        i += 1
    return out


def round_ends(rect, radius):
    if not rect.startswith('r(') or not rect.endswith(')'):
        return False
    parts = args_after(rect, 2)
    return len(parts) == 4 and NUMBER.match(parts[3]) is not None and float(parts[3]) == radius * 2.0


def sources():
    for path in sorted(glob.glob(os.path.join(ROOT, '*.blood')) + glob.glob(os.path.join(ROOT, '*', '*.blood'))):
        name = os.path.relpath(path, ROOT)
        if '_tests' in name or name.startswith(SKIP_DIRS) or name in TOKEN_FILES:
            continue
        yield name, open(path).read()


def problems():
    found = []
    for name, src in sources():
        line = lambda at: src.count('\n', 0, at) + 1
        for m in re.finditer(r'(?<![\w])0x[0-9a-fA-F]{6}(?=u32\b|\b)', src):
            if (name, m.group(0).lower()) not in KEEP:
                found.append(f'{name}:{line(m.start())}: colour {m.group(0)} is not a paint token')
        for fn, idx in list(SIZE_ARG.items()) + list(RADIUS_ARG.items()):
            kind = 'text size' if fn in SIZE_ARG else 'radius'
            for m in re.finditer(r'(?<![\w.])' + fn + r'\(mut p,', src):
                args = args_after(src, m.end() - len('mut p,'))
                if len(args) > idx and NUMBER.match(args[idx]) and (kind == 'text size' or float(args[idx]) >= 3.0 and not round_ends(args[1], float(args[idx]))):
                    found.append(f'{name}:{line(m.start())}: {kind} {args[idx]} is not a token')
    return found


if __name__ == '__main__':
    found = problems()
    for p in found:
        print(p)
    print(f'design lint: {len(found)} problem(s)')
    sys.exit(1 if found else 0)
