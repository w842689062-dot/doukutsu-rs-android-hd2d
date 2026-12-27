# 构建说明

## 依赖

- Rust 1.87 或更新（见根目录 `Cargo.toml` 的 `rust-version`）
- Rust 安卓目标：`aarch64-linux-android`、`armv7-linux-androideabi`
- Android SDK Platform 35、Build Tools 35.0.1
- Android NDK `28.0.13004108`（`drsandroid/app/build.gradle.kts`）
- JDK 17
- `bash`、`python3`；重新生成字体时需要 Pillow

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

## 编译

```bash
cd drsandroid
./gradlew assembleDebug
```

Debug 构建包含 `arm64-v8a` 与 `armeabi-v7a`。产物位于 `drsandroid/app/build/outputs/apk/`。

桌面端可用根目录的 `cargo check` 检查引擎代码能否通过编译。这不会生成 APK，也不能代替真机验证。

## 字体

预生成字体位于 `assets/fonts/`，来源是 Ark Pixel 12px Proportional zh_hans，许可证为 SIL OFL-1.1。

```bash
ARK_PIXEL_TTF=/path/to/ark-pixel-12px-proportional-zh_hans.ttf \
  python3 scripts/build_ark_pixel_bmfont.py
```

字体覆盖 ASCII、`zh.json` 文案，以及 GB2312 一级汉字。若本地已有资源包，脚本还会核对 TSC 文本和关卡名是否缺字。
