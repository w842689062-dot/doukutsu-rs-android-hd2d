# 构建说明

## 依赖

- Rust 1.87 或更新（见根目录 `Cargo.toml` 的 `rust-version`）
- Rust 安卓目标：`aarch64-linux-android`、`armv7-linux-androideabi`
- Android SDK Platform 35、Build Tools 35.0.1
- Android NDK `28.0.13004108`（`drsandroid/app/build.gradle.kts`）
- JDK 17
- `bash`、`python3`；重新生成字体时需要 Pillow 和 fontTools

`drsandroid/local.properties` 只应保存在本机，已被忽略：

```properties
sdk.dir=/path/to/Android/Sdk
```

## 游戏数据

本仓库不含《洞窟物语》数据。请使用你合法取得的简体中文免费版 v1.0.2，或原版免费版。

```bash
scripts/pack_game_bundle.sh /path/to/game-or-zip
```

输出默认为 `drsandroid/app/src/main/assets/game_bundle.zip`。可用环境变量 `OUT` 改输出路径。

脚本会：

- 在输入目录或 zip 中查找同时包含 `Doukutsu.exe` 和 `data/` 的目录
- 复制 `Doukutsu.exe` 与 `data/` 中的游戏文件
- 跳过手册、说明文本和无关的可执行文件
- 写入 `assets/fonts/zh_font.fnt` 与 `assets/fonts/zh_font_0.png`

不要提交生成的 zip，也不要把它放进公开发布的源码包。

## 纪念室彩蛋（可选）

`scripts/build_step3_memorial.py` 需要一个已解压、包含 `Doukutsu.exe` 和 `data/` 的简体中文版目录。它把打好补丁的副本写到 `--out`，该目录必须为空且不同于输入目录：

```bash
python3 scripts/build_step3_memorial.py /path/to/Doukutsu --out /path/to/Doukutsu-memorial --font assets/fonts/zh_font.fnt
scripts/pack_game_bundle.sh /path/to/Doukutsu-memorial
```

脚本会追加第 95 号关卡 `Memorial`、在 Pens1 加入入口、写入点唱机与 `<HDTxxxx` 切换脚本，并复制 `assets/easter-egg/NpcGuoguo.pbm`。生成后自动校验；`--font` 会额外检查纪念室文本是否缺字。也可以单独校验：

```bash
python3 scripts/build_step3_memorial.py --verify /path/to/Doukutsu-memorial --font assets/fonts/zh_font.fnt
```

输出目录含有原版游戏数据，请放在仓库之外。

## 编译

```bash
cd drsandroid
./gradlew assembleDebug
```

Debug 构建包含 `arm64-v8a` 与 `armeabi-v7a`。产物位于 `drsandroid/app/build/outputs/apk/`。

桌面端可用根目录的 `cargo check` 检查引擎代码能否通过编译。这不会生成 APK，也不能代替真机验证。

`STEP3_DATA_DIR=/path/to/Doukutsu-memorial cargo test --lib step3_tests` 可运行纪念室相关测试。

## 字体

预生成字体位于 `assets/fonts/`，以 Ark Pixel 12px Proportional zh_hans 为主，缺字由 Fusion Pixel 12px Proportional zh_hans 补齐，许可证均为 SIL OFL-1.1。

```bash
ARK_PIXEL_TTF=/path/to/ark-pixel-12px-proportional-zh_hans.ttf \
FUSION_PIXEL_TTF=/path/to/fusion-pixel-12px-proportional-zh_hans.ttf \
  python3 scripts/build_ark_pixel_bmfont.py
```

字体覆盖 ASCII、`zh.json` 文案，以及 GB2312 一级汉字。若本地已有资源包，脚本还会核对 TSC 文本和关卡名是否缺字。任何字形缺失、空白或为 .notdef 方框时，脚本会直接报错。
