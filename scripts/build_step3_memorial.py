#!/usr/bin/env python3
"""Build the Step 3 hidden Memorial Room (Stage 95) from a user-supplied Cave Story copy.

This script ships no Cave Story data. Point it at your own Simplified Chinese
freeware copy (a folder containing Doukutsu.exe and data/). It writes a patched
copy to --out and never modifies Doukutsu.exe.

What it does:
  * data/stage.sect        extracted from Doukutsu.exe + appended Stage 95 "Memorial"
  * data/Stage/Pens1.pxe   one extra interactable entrance entity at (18, 11)
  * data/Stage/Pens1.tsc   new events #8000-#8002 appended; existing events untouched
  * data/Stage/Memorial.*  new room map, entities and script
  * data/Npc/NpcGuoguo.pbm the original orange kitten sprite from assets/easter-egg/

Usage:
  python3 scripts/build_step3_memorial.py /path/to/Doukutsu --out /path/to/patched
  python3 scripts/build_step3_memorial.py --verify /path/to/patched [--font zh_font.fnt]
"""
import argparse
import os
import re
import shutil
import struct
import sys

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DEFAULT_SPRITE = os.path.join(REPO_ROOT, "assets", "easter-egg", "NpcGuoguo.pbm")

STAGE_ENTRY = 0xC8
VANILLA_STAGES = 95
MEMORIAL_ID = 95
FALLBACK_TABLE_OFFSET = 0x937B0
ENC = "gbk"

# (18, 12) in Pens1 is the solid floor block; (18, 11) is the walkable cell on top of it.
ENTRANCE = (18, 11)
FIRST_VISIT_FLAG = 6900

INTERACT = 0x2000
FACE_RIGHT = 0x1000

# Room layout (21x16, floor surface at y=11).
W, H = 21, 16
FLOOR_Y = 10
DOOR_X = 3
PLAQUE_X = 6
JUKEBOX_X = 9
FIRE_X = 12
CAT_X = 15
MIRROR_X = 18

# Track ids verified against doukutsu-rs EngineConstants::music_table.
TRACKS = [
    (9, "mura", "咪咪卡村落"),
    (8, "vivi", "最初的洞窟"),
    (14, "kodou", "Moonsong"),
    (5, "weed", "草丛区"),
    (13, "plant", "山下农场"),
    (25, "oside", "外壁"),
    (29, "lastcave", "最后的洞窟"),
    (1, "wanpaku", "主题曲"),
]
PAGES = [TRACKS[0:3], TRACKS[3:6], TRACKS[6:8]]

N130_FRAMES = [(48, 144), (64, 144), (80, 144), (48, 160), (64, 160), (80, 160)]


def die(msg):
    sys.exit("error: " + msg)


def read(path):
    with open(path, "rb") as f:
        return f.read()


def write(path, data):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as f:
        f.write(data)


# ---------------------------------------------------------------- TSC codec
def decrypt_tsc(buf):
    buf = bytearray(buf)
    half = len(buf) // 2
    key = buf[half] or 7
    for i in range(len(buf)):
        if i != half:
            buf[i] = (buf[i] - key) & 0xFF
    return bytes(buf)


def encrypt_tsc(buf):
    buf = bytearray(buf)
    half = len(buf) // 2
    key = buf[half] or 7
    for i in range(len(buf)):
        if i != half:
            buf[i] = (buf[i] + key) & 0xFF
    return bytes(buf)


def tsc_bytes(text):
    text = text.strip("\n").replace("\r\n", "\n").replace("\n", "\r\n") + "\r\n"
    return text.encode(ENC)


# ---------------------------------------------------------------- stage table
def find_stage_table(exe):
    """Locate the freeware stage table the same way doukutsu-rs does."""
    try:
        pe = struct.unpack_from("<I", exe, 0x3C)[0]
        nsec = struct.unpack_from("<H", exe, pe + 6)[0]
        opt_size = struct.unpack_from("<H", exe, pe + 20)[0]
        image_base = struct.unpack_from("<I", exe, pe + 24 + 28)[0]
        sections = []
        off = pe + 24 + opt_size
        for i in range(nsec):
            s = off + i * 40
            name = exe[s:s + 8].rstrip(b"\0")
            vsize, va, rsize, rptr = struct.unpack_from("<IIII", exe, s + 8)
            sections.append((name, va, max(vsize, rsize), rptr, rsize))
        text = next(s for s in sections if s[0] == b".text")
        pat = bytes([0x83, 0xC4, 0x08, 0x8B, 0x45, 0x08, 0x69, 0xC0, 0xC8, 0, 0, 0, 0x05])
        idx = exe.find(pat, text[3], text[3] + text[4])
        if idx >= 0:
            rva = struct.unpack_from("<I", exe, idx + 13)[0] - image_base
            for _, va, size, rptr, _ in sections:
                if va <= rva < va + size:
                    return rptr + (rva - va)
    except (struct.error, StopIteration):
        pass
    return FALLBACK_TABLE_OFFSET


def cstr(b):
    return b.split(b"\0", 1)[0].decode(ENC)


def parse_stage(e):
    return {
        "tileset": cstr(e[0:32]),
        "map": cstr(e[32:64]),
        "bg_type": struct.unpack_from("<I", e, 64)[0],
        "bg": cstr(e[68:100]),
        "npc1": cstr(e[100:132]),
        "npc2": cstr(e[132:164]),
        "boss": e[164],
        "name": cstr(e[165:197]),
    }


def fixed(s, n=32):
    b = s.encode(ENC)
    if len(b) >= n:
        die("stage field too long: " + s)
    return b.ljust(n, b"\0")


def memorial_stage_entry():
    e = (fixed("Pens") + fixed("Memorial") + struct.pack("<I", 1) + fixed("bkBlue")
         + fixed("Guoguo") + fixed("0") + b"\0" + fixed("纪念室") + b"\0\0\0")
    assert len(e) == STAGE_ENTRY
    return e


def build_stage_table(exe):
    off = find_stage_table(exe)
    table = exe[off:off + VANILLA_STAGES * STAGE_ENTRY]
    if len(table) != VANILLA_STAGES * STAGE_ENTRY:
        die("could not read the stage table from Doukutsu.exe")
    pens = parse_stage(table[STAGE_ENTRY:2 * STAGE_ENTRY])
    if pens["map"] != "Pens1" or pens["tileset"] != "Pens":
        die("unexpected stage table layout (stage 1 is not Pens1)")
    return table + memorial_stage_entry()


# ---------------------------------------------------------------- PXM / PXE
def parse_pxm(b):
    if b[:4] != b"PXM\x10":
        die("bad PXM header")
    w, h = struct.unpack_from("<HH", b, 4)
    tiles = b[8:]
    if len(tiles) != w * h:
        die("bad PXM size")
    return w, h, tiles


def make_pxm(grid):
    return b"PXM\x10" + struct.pack("<HH", len(grid[0]), len(grid)) + bytes(t for row in grid for t in row)


def parse_pxe(b):
    if b[:4] != b"PXE\0":
        die("bad PXE header")
    n = struct.unpack_from("<I", b, 4)[0]
    if len(b) != 8 + n * 12:
        die("bad PXE size")
    return [struct.unpack_from("<hhHHHH", b, 8 + i * 12) for i in range(n)]


def make_pxe(entries):
    return b"PXE\0" + struct.pack("<I", len(entries)) + b"".join(struct.pack("<hhHHHH", *e) for e in entries)


def memorial_grid():
    g = [[0x24] * W for _ in range(H)]

    def put(x, y, t):
        g[y][x] = t

    def block(x, y, rows):
        for dy, row in enumerate(rows):
            for dx, t in enumerate(row):
                put(x + dx, y + dy, t)

    left, right, top, bottom = 1, 19, 5, 11
    # Shell
    for x in range(left, right + 1):
        put(x, top - 1, 0x34)
        put(x, top, 0x33)
        put(x, bottom, 0x31)
        put(x, bottom + 1, 0x34)
    for y in range(top, bottom + 1):
        put(left, y, 0x32)
        put(right, y, 0x30)
    for x, y in ((left, top), (right, top), (left, bottom), (right, bottom)):
        put(x, y, 0x34)

    # Back wall
    for x in range(left + 1, right):
        odd = (x - (left + 1)) % 2
        put(x, 6, 0x16)
        put(x, 7, 0x01 + odd)
        put(x, 8, 0x11 + odd)
        put(x, 9, 0x01 + odd)
        put(x, 10, 0x21 + odd)

    # Door frame
    put(DOOR_X, 9, 0x10)
    put(DOOR_X, 10, 0x20)
    # Bookshelf between the door and the plaque
    block(4, 9, [[0x0D, 0x0E], [0x1D, 0x1E]])
    # Fireplace
    block(FIRE_X - 1, 9, [[0x08, 0x09, 0x0A], [0x18, 0x19, 0x1A]])
    # Window where the kitten sits
    block(CAT_X, 9, [[0x0B, 0x0C], [0x1B, 0x1C]])
    block(CAT_X, 7, [[0x0B, 0x0C], [0x1B, 0x1C]])
    block(JUKEBOX_X - 1, 7, [[0x0B, 0x0C], [0x1B, 0x1C]])
    return g


def memorial_entities():
    y = FLOOR_Y
    return [
        (DOOR_X, y, 0, 100, 18, INTERACT),               # exit door
        (PLAQUE_X, y, 0, 200, 37, INTERACT),             # memorial plaque (sign)
        (JUKEBOX_X, y, 0, 300, 20, INTERACT | FACE_RIGHT),  # jukebox (computer)
        (FIRE_X, y, 0, 0, 38, 0),                        # decorative fireplace
        (CAT_X, y, 0, 400, 130, INTERACT),               # orange kitten
        (MIRROR_X, y, 0, 500, 85, INTERACT),             # HD-2D mirror / switch
        (2, y, 0, 0, 78, 0),                             # decorative pot
    ]


# ---------------------------------------------------------------- scripts
def pens1_addon():
    return f"""#8000
<KEY<FLJ{FIRST_VISIT_FLAG}:8001<MSG墙缝里好像有风……<NOD<CLR
要钻进去看看吗？<YNJ8002<CLO<FL+{FIRST_VISIT_FLAG}<PRI<FAO0004<TRA0095:0094:{DOOR_X:04d}:{FLOOR_Y:04d}
#8001
<MSG墙缝里透出一点暖光。<NOD<CLR
要再进去看看吗？<YNJ8002<CLO<PRI<FAO0004<TRA0095:0094:{DOOR_X:04d}:{FLOOR_Y:04d}
#8002
<END
"""


def jukebox_script():
    out = []
    page_ids = [300 + i * 10 for i in range(len(PAGES))]
    for pi, page in enumerate(PAGES):
        base = page_ids[pi]
        names = "、".join(t[2] for t in page)
        for ti, (cid, _, name) in enumerate(page):
            eid = base + ti
            nxt = eid + 1
            head = f"点唱机 第{pi + 1}/{len(PAGES)}页\n{names}\n" if ti == 0 else f"点唱机 第{pi + 1}/{len(PAGES)}页\n"
            out.append(f"#{eid:04d}\n<KEY<MSG{head}播放「{name}」？<YNJ{nxt:04d}<CLR"
                       f"<CMU{cid:04d}正在播放「{name}」。<NOD<END\n")
        nav = base + len(page)
        if pi + 1 < len(PAGES):
            out.append(f"#{nav:04d}\n<KEY<MSG翻到下一页？<YNJ0390<EVE{page_ids[pi + 1]:04d}\n")
        else:
            out.append(f"#{nav:04d}\n<KEY<MSG回到第一页？<YNJ0399<EVE{page_ids[0]:04d}\n")
    out.append("#0390\n<KEY<MSG退出点唱机？<YNJ0300<END\n")
    out.append("#0399\n<END\n")
    return "".join(out)


def memorial_script():
    ex, ey = ENTRANCE
    return f"""#0090
<MNA<MYD0002<FAI0004<END
#0094
<MNA<MYD0002<FAI0004<END

#0100
<PRI<SOU0011<DNP0100<MYD0000<FAO0004<TRA0001:0094:{ex:04d}:{ey:04d}

#0200
<KEY<MSG碑上刻着几行字：<NOD<CLR
洞窟物语 HD-2D 安卓同人版<NOD<CLR
这间小屋，连同新的光影，
是用 7 天一点点搭起来的。<NOD<CLR
谢谢你一路走到这里，
在窗边歇一会儿吧。<NOD<CLR
啪啦仔 & 果果 · 2026<NOD<END

{jukebox_script()}
#0400
<KEY<MSG（一只橙色的小猫坐在窗边，
尾巴慢慢地摇了一下。）<NOD<CLR
（小猫抬起头看了看你，
又眯起眼睛，像是早就认识你一样。）<NOD<CLR
（它轻轻叫了一声，往旁边挪了挪，
给你留出一块晒得到光的地方。）<NOD<END

#0500
<KEY<SOU0018<HDT0501<MSG镜面亮了起来。
画面已切换为 HD-2D。<NOD<END
#0501
<KEY<MSG镜面暗了下来。
画面已切换为原版像素。<NOD<END
"""


# ---------------------------------------------------------------- build
def locate_root(path):
    path = os.path.abspath(path)
    if os.path.isfile(os.path.join(path, "Doukutsu.exe")) and os.path.isdir(os.path.join(path, "data")):
        return path
    if os.path.basename(path) == "data" and os.path.isfile(os.path.join(os.path.dirname(path), "Doukutsu.exe")):
        return os.path.dirname(path)
    die(f"{path} must contain Doukutsu.exe and data/")


def build(src, out, sprite):
    src = locate_root(src)
    out = os.path.abspath(out)
    if out == src:
        die("--out must be a different folder; the vanilla copy is left untouched")
    if os.path.exists(out) and os.listdir(out):
        die(f"--out {out} is not empty")
    os.makedirs(out, exist_ok=True)
    shutil.copy2(os.path.join(src, "Doukutsu.exe"), os.path.join(out, "Doukutsu.exe"))
    shutil.copytree(os.path.join(src, "data"), os.path.join(out, "data"))
    data = os.path.join(out, "data")
    stage = os.path.join(data, "Stage")

    write(os.path.join(data, "stage.sect"), build_stage_table(read(os.path.join(out, "Doukutsu.exe"))))

    pxe_path = os.path.join(stage, "Pens1.pxe")
    ents = parse_pxe(read(pxe_path))
    if any(e[3] == 8000 for e in ents):
        die("Pens1.pxe already contains the Step 3 entrance")
    ents.append((ENTRANCE[0], ENTRANCE[1], 0, 8000, 70, INTERACT))
    write(pxe_path, make_pxe(ents))

    tsc_path = os.path.join(stage, "Pens1.tsc")
    orig = decrypt_tsc(read(tsc_path))
    if re.search(rb"(?m)^#800[0-2]", orig):
        die("Pens1.tsc already uses event #8000-#8002")
    sep = b"" if orig.endswith(b"\r\n\r\n") else b"\r\n"
    write(tsc_path, encrypt_tsc(orig + sep + tsc_bytes(pens1_addon())))

    write(os.path.join(stage, "Memorial.pxm"), make_pxm(memorial_grid()))
    write(os.path.join(stage, "Memorial.pxe"), make_pxe(memorial_entities()))
    write(os.path.join(stage, "Memorial.tsc"), encrypt_tsc(tsc_bytes(memorial_script())))
    check_sprite(read(sprite))
    shutil.copy2(sprite, os.path.join(data, "Npc", "NpcGuoguo.pbm"))
    print(f"Step 3 Memorial data written to {out}")


# ---------------------------------------------------------------- verify
def check_sprite(b):
    if b[:2] != b"BM":
        die("sprite is not a BMP")
    pix = struct.unpack_from("<I", b, 10)[0]
    hdr, w, h, _, bpp = struct.unpack_from("<IiiHH", b, 14)
    if (w, abs(h), bpp) != (320, 240, 4):
        die(f"sprite must be 320x240 4-bit, got {w}x{h} {bpp}-bit")
    if not b.endswith(b"(C)Pixel"):
        die("sprite lacks (C)Pixel footer")
    pal = [tuple(b[14 + hdr + i * 4:14 + hdr + i * 4 + 3]) for i in range(16)]
    stride = ((w * 4 + 31) // 32) * 4

    def rgb(x, y):
        row = (h - 1 - y) if h > 0 else y
        v = b[pix + row * stride + x // 2]
        return pal[(v >> 4) if x % 2 == 0 else (v & 15)]

    counts = []
    for fx, fy in N130_FRAMES:
        n = sum(rgb(fx + i, fy + j) != (0, 0, 0) for j in range(16) for i in range(16))
        if n < 40:
            die(f"n130 frame at ({fx},{fy}) is empty")
        counts.append(n)
    stray = 0
    for y in range(240):
        for x in range(320):
            if 48 <= x < 96 and 144 <= y < 176:
                continue
            if rgb(x, y) != (0, 0, 0):
                stray += 1
    if stray:
        die(f"sprite has {stray} non-black pixels outside the n130 frames")
    return counts


def font_glyphs(path):
    b = read(path)
    if b[:4] != b"BMF\x03":
        die("font is not BMFont v3")
    i, glyphs = 4, {}
    while i < len(b):
        t, n = struct.unpack_from("<BI", b, i)
        body = b[i + 5:i + 5 + n]
        if t == 4:
            for k in range(0, n, 20):
                rec = struct.unpack_from("<IHHHHhhhBB", body, k)
                glyphs[rec[0]] = rec
        i += 5 + n
    return glyphs


def bad_glyph_bitmaps(path, glyphs, chars):
    """Return chars whose atlas bitmap is blank or the hollow Ark Pixel .notdef box."""
    try:
        from PIL import Image
    except ImportError:
        return None
    stem = os.path.splitext(path)[0]
    pages, bad = {}, []
    for c in sorted(chars):
        if c in (" ", "\u3000"):
            continue
        _, x, y, w, h, _, _, _, page, _ = glyphs[ord(c)]
        if page not in pages:
            pages[page] = Image.open(f"{stem}_{page}.png").convert("RGBA").getchannel("A")
        if w == 0 or h == 0:
            bad.append(c)
            continue
        px = pages[page].crop((x, y, x + w, y + h)).tobytes()
        on = [v > 0 for v in px]
        box = (w, h) == (12, 12) and all(
            on[r * w + q] == (r in (0, h - 1) or q in (0, w - 1)) for r in range(h) for q in range(w))
        if not any(on) or (box and c != "\u25a1"):
            bad.append(c)
    return bad


def verify(root, font=None):
    root = locate_root(root)
    data = os.path.join(root, "data")
    stage = os.path.join(data, "Stage")
    exe = read(os.path.join(root, "Doukutsu.exe"))
    sect = read(os.path.join(data, "stage.sect"))
    if sect != build_stage_table(exe):
        die("stage.sect mismatch")
    m = parse_stage(sect[MEMORIAL_ID * STAGE_ENTRY:])
    assert (m["map"], m["tileset"], m["npc1"], m["npc2"], m["name"]) == ("Memorial", "Pens", "Guoguo", "0", "纪念室")

    pxa = read(os.path.join(stage, "Pens.pxa"))

    def walkable(name, x, y):
        w, h, t = parse_pxm(read(os.path.join(stage, name + ".pxm")))
        here, below = pxa[t[y * w + x]], pxa[t[(y + 1) * w + x]]
        if here not in (0x00, 0x01) or below != 0x41:
            die(f"{name} ({x},{y}) is not walkable ({here:#x} over {below:#x})")

    walkable("Pens1", *ENTRANCE)
    pens_ents = parse_pxe(read(os.path.join(stage, "Pens1.pxe")))
    ent = [e for e in pens_ents if e[3] == 8000]
    assert len(ent) == 1 and ent[0][:3] == (*ENTRANCE, 0) and ent[0][5] == INTERACT

    mem_ents = parse_pxe(read(os.path.join(stage, "Memorial.pxe")))
    for e in mem_ents:
        walkable("Memorial", e[0], e[1])
        if e[4] == 16:
            die("save point found in Memorial")
    w, h, t = parse_pxm(read(os.path.join(stage, "Memorial.pxm")))
    for tile in set(t):
        if tile >= 64 or pxa[tile] not in (0x00, 0x01, 0x41):
            die(f"unexpected Memorial tile {tile:#x}")

    texts = {}
    for name in ("Pens1", "Memorial"):
        raw = read(os.path.join(stage, name + ".tsc"))
        dec = decrypt_tsc(raw)
        if encrypt_tsc(dec) != raw:
            die(f"{name}.tsc encryption round-trip failed")
        texts[name] = dec.decode(ENC)
    pens_new = texts["Pens1"][texts["Pens1"].index("#8000"):]
    mem = texts["Memorial"]
    for label, body in (("Pens1", pens_new), ("Memorial", mem)):
        ids = set(re.findall(r"(?m)^#(\d{4})", body))
        for tgt in re.findall(r"<(?:YNJ|EVE|HDT)(\d{4})", body) + re.findall(r"<FLJ\d{4}:(\d{4})", body):
            if tgt not in ids:
                die(f"{label}: jump to missing event #{tgt}")
        for fl in re.findall(r"<FL[+\-J](\d{4})", body):
            if int(fl) != FIRST_VISIT_FLAG:
                die(f"{label}: unexpected flag {fl}")
        if re.search(r"<(IT[+-]|AM[+-]|ML\+|EQ[+-]|SVP|LI\+|AE\+|MP\+|PS\+)", body):
            die(f"{label}: forbidden state-changing opcode")
        for st, ev, x, y in re.findall(r"<TRA(\d{4}):(\d{4}):(\d{4}):(\d{4})", body):
            walkable({"0001": "Pens1", "0095": "Memorial"}[st], int(x), int(y))
    for e in mem_ents:
        if e[5] & INTERACT and f"#{e[3]:04d}" not in mem:
            die(f"Memorial entity event {e[3]} missing")
    cmu = {int(c) for c in re.findall(r"<CMU(\d{4})", mem)}
    if cmu != {t[0] for t in TRACKS}:
        die("jukebox track list mismatch")

    counts = check_sprite(read(os.path.join(data, "Npc", "NpcGuoguo.pbm")))

    font = font or os.path.join(data, "zh_font.fnt")
    if not os.path.isfile(font):
        font = os.path.join(REPO_ROOT, "assets", "fonts", "zh_font.fnt")
    msg = "font not found, glyph check skipped"
    if os.path.isfile(font):
        glyphs = font_glyphs(font)
        names = "".join(parse_stage(sect[i:i + STAGE_ENTRY])["name"] for i in range(0, len(sect), STAGE_ENTRY))
        chars = {c for c in texts["Pens1"] + mem + names if ord(c) >= 0x20}
        missing = sorted(c for c in chars if ord(c) not in glyphs)
        if missing:
            die("missing glyphs: " + "".join(missing))
        bad = bad_glyph_bitmaps(font, glyphs, chars)
        if bad:
            die("blank or .notdef-box glyphs: " + "".join(bad))
        bitmap_note = "bitmap check skipped (no Pillow)" if bad is None else "0 blank/box glyphs"
        msg = f"{len(chars)} unique chars, 0 missing glyphs, {bitmap_note}"
    print(f"verify OK: stage.sect 96 entries, walkable spawn/exit, TSC round-trip, "
          f"n130 frames {counts}, {msg}")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("source", nargs="?", help="vanilla Cave Story folder (Doukutsu.exe + data/)")
    ap.add_argument("--out", help="output folder for the patched copy")
    ap.add_argument("--sprite", default=DEFAULT_SPRITE)
    ap.add_argument("--verify", metavar="DIR", help="only verify an already built folder")
    ap.add_argument("--font", help="BMFont file used for the glyph coverage check")
    a = ap.parse_args()
    if a.verify:
        verify(a.verify, a.font)
        return
    if not a.source or not a.out:
        ap.error("source and --out are required")
    build(a.source, a.out, a.sprite)
    verify(a.out, a.font)


if __name__ == "__main__":
    main()
