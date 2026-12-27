#!/usr/bin/env python3
"""Regenerate the Simplified Chinese BMFont from Ark Pixel 12px Proportional zh_hans.

Ark Pixel Font: https://github.com/TakWolf/ark-pixel-font (SIL Open Font License 1.1).
Download the 12px proportional TTF and point ARK_PIXEL_TTF at it, or place it at
assets/fonts/ark-pixel/ark-pixel-12px-proportional-zh_hans.ttf.

Ark Pixel lacks some common Simplified Chinese characters (窗, 摇, 然, 拖 ...).
FreeType would silently render the hollow .notdef box for those, so every glyph is
checked against the font cmap and missing ones are taken from Fusion Pixel 12px
(https://github.com/TakWolf/fusion-pixel-font, SIL OFL-1.1), which shares Ark Pixel's
metrics. Point FUSION_PIXEL_TTF at it, or place it at
assets/fonts/fusion-pixel/fusion-pixel-12px-proportional-zh_hans.ttf.
The build fails if any glyph would be missing, blank or a .notdef box.

Outputs assets/fonts/zh_font.fnt and assets/fonts/zh_font_0.png.
If a locally packed game_bundle.zip exists, it is updated and checked for missing glyphs.
The prebuilt font in assets/fonts already covers ASCII, zh.json and GB2312 level-1.
"""
import json
import os
import struct
import zipfile
from fontTools.ttLib import TTFont
from PIL import Image, ImageFont

# Paths are relative to the repository root so the script works from any checkout.
REPO_ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
FONT_PATH = os.environ.get(
    "ARK_PIXEL_TTF",
    os.path.join(REPO_ROOT, "assets", "fonts", "ark-pixel", "ark-pixel-12px-proportional-zh_hans.ttf"),
)
FALLBACK_FONT_PATH = os.environ.get(
    "FUSION_PIXEL_TTF",
    os.path.join(REPO_ROOT, "assets", "fonts", "fusion-pixel", "fusion-pixel-12px-proportional-zh_hans.ttf"),
)
# Optional: a locally packed bundle (or an extracted Cave Story folder is not supported here).
# When present, characters used by the TSC scripts and stage names are checked for missing glyphs.
BUNDLE_ZIP = os.environ.get(
    "GAME_BUNDLE",
    os.path.join(REPO_ROOT, "drsandroid", "app", "src", "main", "assets", "game_bundle.zip"),
)
ZH_JSON = os.path.join(REPO_ROOT, "src", "data", "builtin", "builtin_data", "locale", "zh.json")
OUT_DIR = os.path.join(REPO_ROOT, "assets", "fonts")

FONT_SIZE = 12
LINE_HEIGHT = 13
BASE = 10
ATLAS_SIZE = 1024
PAD = 1


def decrypt_tsc(data: bytes) -> bytes:
    if not data:
        return b""
    mid = len(data) // 2
    key = data[mid] or 7
    out = bytearray(len(data))
    for i, b in enumerate(data):
        out[i] = b if i == mid else (b - key) & 0xFF
    return bytes(out)


def collect_required_chars():
    tsc_chars = set()
    stage_chars = set()
    json_chars = set()
    tsc_count = 0
    stage_count = 0

    if os.path.isfile(BUNDLE_ZIP):
        with zipfile.ZipFile(BUNDLE_ZIP, "r") as zf:
            for name in zf.namelist():
                if name.lower().endswith(".tsc"):
                    tsc_count += 1
                    raw = zf.read(name)
                    dec = decrypt_tsc(raw)
                    text = dec.decode("gbk", errors="strict")
                    for ch in text:
                        if ord(ch) >= 0x20:
                            tsc_chars.add(ch)
                elif name == "data/stage.sect" or (name == "Doukutsu.exe" and "data/stage.sect" not in zf.namelist()):
                    stride = 0xC8
                    table = zf.read(name)
                    if name == "Doukutsu.exe":
                        table = table[0x937B0 : 0x937B0 + 95 * stride]
                    for i in range(len(table) // stride):
                        entry = table[i * stride : (i + 1) * stride]
                        raw_name = entry[0xA5:0xC5].split(b"\x00", 1)[0]
                        title = raw_name.decode("gbk", errors="strict")
                        stage_count += 1
                        for ch in title:
                            if ord(ch) >= 0x20:
                                stage_chars.add(ch)

    else:
        print(f"note: {BUNDLE_ZIP} not found; skipping TSC/stage-name glyph coverage check")

    with open(ZH_JSON, "r", encoding="utf-8") as f:
        zh_data = json.load(f)

    def walk(v):
        if isinstance(v, str):
            for ch in v:
                if ord(ch) >= 0x20:
                    json_chars.add(ch)
        elif isinstance(v, dict):
            for val in v.values():
                walk(val)
        elif isinstance(v, list):
            for val in v:
                walk(val)

    walk(zh_data)
    # Hard-coded touch UI labels (src/input/touch_layout.rs, src/menu/touch_customizer.rs).
    walk("方向跳跃射击上武下武背包地图暂停震动：开关重置取消保存拖动按键调整位置已选大小透明")

    # Extra coverage: ASCII + common punctuation + GB2312 level-1 (3755 chars)
    extra = set(chr(c) for c in range(0x20, 0x7F))
    for ch in "，。！？、；：“”‘’（）《》【】—…·～￥×÷＋－＝＜＞％℃°★☆●○■□▲△▼▽◆◇→←↑↓":
        extra.add(ch)
    for row in range(0xB0, 0xD8):
        for col in range(0xA1, 0xFF):
            if row == 0xD7 and col >= 0xFA:
                continue
            try:
                ch = bytes([row, col]).decode("gb2312")
                extra.add(ch)
            except Exception:
                pass

    all_chars = sorted(tsc_chars | stage_chars | json_chars | extra, key=ord)
    return {
        "tsc_count": tsc_count,
        "stage_count": stage_count,
        "tsc_chars": tsc_chars,
        "stage_chars": stage_chars,
        "json_chars": json_chars,
        "all_chars": all_chars,
    }


class FontSource:
    def __init__(self, path):
        if not os.path.isfile(path):
            raise SystemExit(f"error: font not found: {path}")
        self.font = ImageFont.truetype(path, FONT_SIZE)
        self.cmap = TTFont(path).getBestCmap()
        nd = self.font.getmask(chr(0x10FFFF), mode="1")
        self.notdef = (nd.size, bytes(nd))

    def has(self, ch):
        return ord(ch) in self.cmap


def render_bmfont(all_chars):
    sources = [FontSource(FONT_PATH), FontSource(FALLBACK_FONT_PATH)]
    fallback_used = []
    pages = []
    cur_img = Image.new("RGBA", (ATLAS_SIZE, ATLAS_SIZE), (255, 255, 255, 0))
    cur_x = PAD
    cur_y = PAD
    row_h = 0
    page_idx = 0

    glyph_records = []
    skipped = []

    for ch in all_chars:
        code = ord(ch)
        source = next((s for s in sources if s.has(ch)), None)
        if source is None:
            raise SystemExit(f"error: no source font contains {ch!r} (U+{code:04X})")
        if source is not sources[0]:
            fallback_used.append(ch)
        font = source.font
        # Advance width from font
        adv = int(round(font.getlength(ch)))
        if ch == " ":
            glyph_records.append((code, 0, 0, 0, 0, 0, 0, max(adv, 4), 0, 15))
            continue

        # Render 1-bit crisp mask (NO anti-aliasing!)
        mask = font.getmask(ch, mode="1")
        bbox = font.getbbox(ch)
        if bbox is None or mask.size[0] == 0 or mask.size[1] == 0:
            if ch in ("\u3000",):
                glyph_records.append((code, 0, 0, 0, 0, 0, 0, FONT_SIZE, 0, 15))
                continue
            skipped.append(ch)
            continue

        if (mask.size, bytes(mask)) == source.notdef:
            raise SystemExit(f"error: {ch!r} (U+{code:04X}) rendered as the .notdef box")
        if not any(bytes(mask)):
            raise SystemExit(f"error: {ch!r} (U+{code:04X}) rendered blank")

        left, top, right, bottom = bbox
        gw, gh = mask.size

        if cur_x + gw + PAD > ATLAS_SIZE:
            cur_x = PAD
            cur_y += row_h + PAD
            row_h = 0
        if cur_y + gh + PAD > ATLAS_SIZE:
            pages.append(cur_img)
            cur_img = Image.new("RGBA", (ATLAS_SIZE, ATLAS_SIZE), (255, 255, 255, 0))
            page_idx += 1
            cur_x = PAD
            cur_y = PAD
            row_h = 0

        # Blit crisp 1-bit white glyph (alpha 0 or 255)
        glyph_img = Image.new("RGBA", (gw, gh), (255, 255, 255, 0))
        px = glyph_img.load()
        for gy in range(gh):
            for gx in range(gw):
                if mask.getpixel((gx, gy)):
                    px[gx, gy] = (255, 255, 255, 255)
        cur_img.paste(glyph_img, (cur_x, cur_y))

        x_off = int(left)
        y_off = max(0, int(top) - 2)
        x_adv = max(adv, gw + max(x_off, 0))
        if adv > 0:
            x_adv = adv

        glyph_records.append((code, cur_x, cur_y, gw, gh, x_off, y_off, x_adv, page_idx, 15))
        cur_x += gw + PAD
        if gh > row_h:
            row_h = gh

    pages.append(cur_img)
    print(f"Fallback glyphs from Fusion Pixel 12px: {len(fallback_used)} {''.join(fallback_used)}")
    return pages, glyph_records, skipped


def write_bmf_v3(fnt_path, pages, glyph_records):
    page_names = [f"zh_font_{i}.png" for i in range(len(pages))]
    for i, img in enumerate(pages):
        img.save(os.path.join(OUT_DIR, page_names[i]), optimize=True)

    # Remove stale pages if fewer pages now
    for i in range(len(pages), 8):
        stale = os.path.join(OUT_DIR, f"zh_font_{i}.png")
        if os.path.exists(stale):
            os.remove(stale)

    # Block 1: Info
    font_name = b"ArkFusionPixel12ZhHans\x00"
    info_body = struct.pack("<hBBBBHBBBBBB", FONT_SIZE, 0, 0, 100, 0, 0, 0, 0, 0, 0, 0, 0) + font_name
    # Wait: BMFont v3 info block is 14 bytes + fontName
    info_body = struct.pack("<hBBHBBBBBBBB", FONT_SIZE, 0, 0, 100, 0, 0, 0, 0, 0, 0, 0, 0) + font_name

    # Block 2: Common (15 bytes)
    common_body = struct.pack("<HHHHHBBBBB", LINE_HEIGHT, BASE, ATLAS_SIZE, ATLAS_SIZE, len(pages), 0, 0, 0, 0, 0)

    # Block 3: Pages (null-terminated names of equal length)
    max_len = max(len(p) for p in page_names) + 1
    pages_body = b"".join(p.encode("ascii").ljust(max_len, b"\x00") for p in page_names)

    # Block 4: Chars (20 bytes each)
    chars_body = b"".join(
        struct.pack("<IHHHHhhhBB", code, x, y, w, h, xo, yo, xa, pg, chn)
        for (code, x, y, w, h, xo, yo, xa, pg, chn) in glyph_records
    )

    with open(fnt_path, "wb") as f:
        f.write(b"BMF\x03")
        for btype, body in ((1, info_body), (2, common_body), (3, pages_body), (4, chars_body)):
            f.write(struct.pack("<BI", btype, len(body)))
            f.write(body)

    return page_names


def update_bundle_zip(page_names):
    if not os.path.isfile(BUNDLE_ZIP):
        return False
    tmp_zip = BUNDLE_ZIP + ".tmp"
    with zipfile.ZipFile(BUNDLE_ZIP, "r") as zin, zipfile.ZipFile(tmp_zip, "w", compression=zipfile.ZIP_DEFLATED) as zout:
        for item in zin.infolist():
            if item.filename.startswith("data/zh_font"):
                continue
            zout.writestr(item, zin.read(item.filename))
        zout.write(os.path.join(OUT_DIR, "zh_font.fnt"), "data/zh_font.fnt")
        for pname in page_names:
            zout.write(os.path.join(OUT_DIR, pname), f"data/{pname}")
    os.replace(tmp_zip, BUNDLE_ZIP)
    return True


def main():
    info = collect_required_chars()
    pages, glyph_records, skipped = render_bmfont(info["all_chars"])
    fnt_path = os.path.join(OUT_DIR, "zh_font.fnt")
    page_names = write_bmf_v3(fnt_path, pages, glyph_records)
    bundled = update_bundle_zip(page_names)
    print("Updated local game bundle:" , "yes" if bundled else "no (bundle not present; generated font left in assets/fonts)")

    present = {r[0] for r in glyph_records}
    miss_tsc = [c for c in info["tsc_chars"] if ord(c) not in present]
    miss_stage = [c for c in info["stage_chars"] if ord(c) not in present]
    miss_json = [c for c in info["json_chars"] if ord(c) not in present]

    print(f"Font: Ark Pixel 12px Proportional zh_hans (v2026.11.10, 1-bit crisp, size={FONT_SIZE}, line_height={LINE_HEIGHT})")
    print(f"Pages: {page_names} ({len(pages)} x {ATLAS_SIZE}x{ATLAS_SIZE})")
    print(f"Total glyphs written: {len(glyph_records)} (skipped non-printable/empty: {len(skipped)})")
    print(f"TSC files checked: {info['tsc_count']}, unique chars: {len(info['tsc_chars'])}, missing: {len(miss_tsc)} {miss_tsc[:10]}")
    print(f"Stage names checked: {info['stage_count']}, unique chars: {len(info['stage_chars'])}, missing: {len(miss_stage)} {miss_stage[:10]}")
    print(f"zh.json unique chars: {len(info['json_chars'])}, missing: {len(miss_json)} {miss_json[:10]}")

    if miss_tsc or miss_stage or miss_json:
        raise SystemExit("error: required glyphs are missing")

    # Verify pixel alpha is strictly 0 or 255 (1-bit crisp)
    alphas = set()
    for img in pages:
        a = img.getchannel("A")
        alphas.update(a.get_flattened_data())
    print(f"Alpha values in atlas (must be {{0, 255}}): {sorted(alphas)}")


if __name__ == "__main__":
    main()
