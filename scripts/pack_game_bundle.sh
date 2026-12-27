#!/usr/bin/env bash
# pack_game_bundle.sh — build drsandroid/app/src/main/assets/game_bundle.zip
# from YOUR OWN legitimate copy of Cave Story (洞窟物语).
#
# This repository does not distribute any Cave Story game data. The Android
# app extracts game_bundle.zip on first launch, so the bundle must be created
# locally before running ./gradlew assembleDebug.
#
# Usage:
#   scripts/pack_game_bundle.sh <path-to-Cave-Story>
#
# <path-to-Cave-Story> may be either:
#   * a directory that contains Doukutsu.exe and a data/ folder
#     (Simplified Chinese freeware v1.0.2 recommended; the original
#     freeware / English translation also work), or
#   * a .zip archive of such a directory (for example dou_sc102.zip).
#
# Optional environment variables:
#   OUT=/path/to/game_bundle.zip   override the output location
#   PYTHON=python3                 python interpreter used for zip handling
#
# The script copies Doukutsu.exe and data/ into the bundle and adds the
# open-source Ark Pixel 12px Simplified Chinese bitmap font
# (assets/fonts/zh_font.fnt + zh_font_0.png, SIL OFL-1.1) as data/zh_font*.
set -euo pipefail

if [ "$#" -ne 1 ] || [ "$1" = "-h" ] || [ "$1" = "--help" ]; then
  sed -n '2,24p' "$0" | sed 's/^# \{0,1\}//'
  exit 2
fi

INPUT="$1"
REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="${OUT:-$REPO_ROOT/drsandroid/app/src/main/assets/game_bundle.zip}"
PYTHON="${PYTHON:-python3}"
FONT_DIR="$REPO_ROOT/assets/fonts"

if [ ! -e "$INPUT" ]; then
  echo "error: '$INPUT' does not exist" >&2
  exit 1
fi
for f in zh_font.fnt zh_font_0.png; do
  if [ ! -f "$FONT_DIR/$f" ]; then
    echo "error: missing $FONT_DIR/$f (run scripts/build_ark_pixel_bmfont.py to regenerate)" >&2
    exit 1
  fi
done

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

"$PYTHON" - "$INPUT" "$WORK" "$FONT_DIR" "$OUT" <<'PY'
import os, shutil, sys, zipfile

src, work, font_dir, out = sys.argv[1:5]
stage = os.path.join(work, "stage")
os.makedirs(stage)

def safe_extract(zf, dest):
    dest_real = os.path.realpath(dest)
    for info in zf.infolist():
        target = os.path.realpath(os.path.join(dest, info.filename))
        if not (target == dest_real or target.startswith(dest_real + os.sep)):
            sys.exit(f"error: unsafe path in archive: {info.filename}")
    zf.extractall(dest)

if os.path.isfile(src) and zipfile.is_zipfile(src):
    extracted = os.path.join(work, "extracted")
    os.makedirs(extracted)
    with zipfile.ZipFile(src) as zf:
        safe_extract(zf, extracted)
    root = extracted
elif os.path.isdir(src):
    root = src
else:
    sys.exit(f"error: '{src}' is neither a directory nor a zip archive")

# Find the folder that holds Doukutsu.exe (case-insensitive) and data/.
game_root = None
for cur, dirs, files in os.walk(root):
    lower = {f.lower(): f for f in files}
    if "doukutsu.exe" in lower and any(d.lower() == "data" for d in dirs):
        game_root = cur
        break
if game_root is None:
    sys.exit("error: could not find Doukutsu.exe next to a data/ folder in the input")

names = {n.lower(): n for n in os.listdir(game_root)}
exe_name = names["doukutsu.exe"]
data_name = next(d for d in os.listdir(game_root) if d.lower() == "data" and os.path.isdir(os.path.join(game_root, d)))

shutil.copy2(os.path.join(game_root, exe_name), os.path.join(stage, "Doukutsu.exe"))

SKIP_EXT = {".dll", ".exe", ".ini", ".txt", ".html", ".url", ".lnk", ".db"}
copied = 0
for cur, dirs, files in os.walk(os.path.join(game_root, data_name)):
    rel = os.path.relpath(cur, os.path.join(game_root, data_name))
    for d in list(dirs):
        if d.lower() in {"manual", "__macosx"}:
            dirs.remove(d)
    for f in files:
        if os.path.splitext(f)[1].lower() in SKIP_EXT or f.startswith("."):
            continue
        src_path = os.path.join(cur, f)
        dst_dir = os.path.join(stage, "data") if rel == "." else os.path.join(stage, "data", rel)
        os.makedirs(dst_dir, exist_ok=True)
        shutil.copy2(src_path, os.path.join(dst_dir, f))
        copied += 1

if not os.path.isfile(os.path.join(stage, "data", "Head.tsc")):
    # tolerate case differences from archives created on other systems
    data_dir = os.path.join(stage, "data")
    if not any(f.lower() == "head.tsc" for f in os.listdir(data_dir)):
        sys.exit("error: data/Head.tsc not found; this does not look like Cave Story data")

for f in sorted(os.listdir(font_dir)):
    if f.startswith("zh_font"):
        shutil.copy2(os.path.join(font_dir, f), os.path.join(stage, "data", f))

os.makedirs(os.path.dirname(os.path.abspath(out)), exist_ok=True)
tmp = out + ".tmp"
with zipfile.ZipFile(tmp, "w", compression=zipfile.ZIP_DEFLATED) as zf:
    for cur, dirs, files in os.walk(stage):
        dirs.sort()
        rel_dir = os.path.relpath(cur, stage)
        if rel_dir != ".":
            zf.write(cur, rel_dir.replace(os.sep, "/") + "/")
        for f in sorted(files):
            p = os.path.join(cur, f)
            arc = f if rel_dir == "." else rel_dir.replace(os.sep, "/") + "/" + f
            zf.write(p, arc)
os.replace(tmp, out)
print(f"game root : {game_root}")
print(f"data files: {copied}")
print(f"wrote     : {out} ({os.path.getsize(out)} bytes)")
PY

echo
echo "Next: cd drsandroid && ./gradlew assembleDebug"
echo "Do not commit $OUT — it contains copyrighted Cave Story data and is git-ignored."
