# 洞窟物语 HD-2D 安卓同人版

基于 [doukutsu-rs](https://github.com/doukutsu-rs/doukutsu-rs) 的非官方安卓同人移植与画面增强分支。在保留原版玩法和像素画风的前提下，加入手机宽屏全屏、像素风虚拟按键、简体中文支持，以及一套面向 GLES 3.0 的 HD-2D 光影：背景与前景分层、地图块方向投影、平台受光边、贴地角色阴影，以及克制的柔光与 Bloom。

本仓库**只包含引擎代码、着色器、开源字体和构建脚本**，不包含任何《洞窟物语》原版游戏资源。构建前需要你自备一份合法取得的游戏数据。

## 功能

- **宽屏全屏与窄房间画框**：默认横向宽屏铺满手机屏幕，并处理刘海 / 挖孔安全区。本身只有 4:3 大小的房间，两侧不再拉伸或模糊边缘像素，而是使用按场景暗部色调匹配的深色哑光画框，地图边缘带细像素描边和向外渐隐的阴影。
- **HD-2D 光影与层次**：背景 / 远景与可碰撞的前景建筑块分开处理，远景加一层较浅的冷调空气遮罩往后推。前景墙体、平台和斜坡由 GPU 批处理向右下方背景投出方向阴影；暴露在空气中的平台顶边有 1 像素暖光受光边，悬空底边有暗倒角。光源使用不过曝的柔光混合，再叠加选择性 Bloom。暂停菜单可在「高 / 中 / 关」三档之间切换。文字和界面在独立叠加层绘制，保持锐利。
- **贴地角色阴影**：主角和 NPC 的接触阴影向下检测地面（平地、单向平台和斜坡）。角色跳起或滞空时，阴影留在下方地面上，并随离地高度变小、变淡。
- **像素风虚拟按键**：十字键和功能键使用带描边、倒角和按压反馈的像素造型，支持震动反馈。游戏内「触控布局自定义」可以调整位置、大小和透明度；默认透明度偏通透，暂停键放在右上功能区，避免挡住左上角血条。
- **简体中文**：读取 GBK 编码的 TSC 脚本和关卡名，默认语言为简体中文（`zh.json`）。中文字体为方舟像素 12px 比例宽度简体字形生成的 1 位 BMFont，边缘不做抗锯齿。
- **存档**：`Profile.dat` 采用原子写入，降低写入中断导致存档损坏的风险。

第 3 步规划中的纪念彩蛋尚未包含在当前代码里。

## 构建

### 环境

- Rust（`Cargo.toml` 要求 1.87 或更新），并安装安卓目标：
  ```bash
  rustup target add aarch64-linux-android armv7-linux-androideabi
  ```
- Android SDK：compile SDK 35、Build Tools 35.0.1
- Android NDK 28.0.13004108
- JDK 17（与当前 Android Gradle Plugin 匹配即可）
- 打包脚本需要 `bash` 和 `python3`；如需重新生成字体，另需 Pillow

在 `drsandroid/local.properties` 写入本机 SDK 路径，例如：

```properties
sdk.dir=/path/to/Android/Sdk
```

### 放入你自己的游戏数据

准备一份合法取得的《洞窟物语》简体中文免费版 v1.0.2（推荐），或原版免费版。输入可以是解压后的目录（其中应有 `Doukutsu.exe` 和 `data/`），也可以是对应的 zip。

```bash
scripts/pack_game_bundle.sh /path/to/dou_sc102.zip
# 或
scripts/pack_game_bundle.sh /path/to/Doukutsu
```

脚本会生成 `drsandroid/app/src/main/assets/game_bundle.zip`，内容为你的 `Doukutsu.exe`、`data/`，以及本仓库提供的开源中文像素字体 `data/zh_font.fnt` 和 `data/zh_font_0.png`。这个 zip 含有原版游戏资源，已被 `.gitignore` 排除，请不要提交或再分发。

应用首次启动时会把该资源包解压到应用私有目录。

### 编译 APK

```bash
cd drsandroid
./gradlew assembleDebug
```

调试包默认构建 `arm64-v8a` 和 `armeabi-v7a`，输出在 `drsandroid/app/build/outputs/apk/`。

### 重新生成中文字体（可选）

仓库已附带生成好的 `assets/fonts/zh_font.fnt` 与 `assets/fonts/zh_font_0.png`。若要重新生成：

1. 从 [TakWolf/ark-pixel-font](https://github.com/TakWolf/ark-pixel-font) 取得 `ark-pixel-12px-proportional-zh_hans.ttf`。
2. 运行：
   ```bash
   ARK_PIXEL_TTF=/path/to/ark-pixel-12px-proportional-zh_hans.ttf python3 scripts/build_ark_pixel_bmfont.py
   ```

生成结果写回 `assets/fonts/`。如果本地已经有 `game_bundle.zip`，脚本会顺便更新其中的字体，并检查剧本文本是否缺字。

更完整的结构说明见 [docs/architecture.md](docs/architecture.md)，构建细节见 [docs/build.md](docs/build.md)。上游 doukutsu-rs 的原始说明保留在 [docs/upstream-README.md](docs/upstream-README.md)。

## 许可与致谢

- 引擎代码来自 [doukutsu-rs](https://github.com/doukutsu-rs/doukutsu-rs)，以 MIT 许可证发布，见 [LICENSE](LICENSE)。本分支的修改同样以 MIT 许可证提供。
- 中文像素字体来自 [Ark Pixel Font / 方舟像素字体](https://github.com/TakWolf/ark-pixel-font)，作者 TakWolf，许可证为 SIL Open Font License 1.1。许可证全文见 [assets/fonts/OFL-1.1.txt](assets/fonts/OFL-1.1.txt)。仓库中的 `zh_font.fnt` 与 `zh_font_0.png` 是由该字体栅格化得到的位图字体，继续遵循 OFL-1.1。
- **版权声明**：《洞窟物语》（Cave Story / 洞窟物語）及其原版图像、地图、脚本、音乐和可执行文件的版权属于天谷大輔（Daisuke "Pixel" Amaya）/ Studio Pixel。本仓库是非官方同人项目，与原作者及 doukutsu-rs 官方没有隶属关系，也不分发任何原版游戏资源。运行游戏需要你自行提供合法取得的游戏数据。

---

## English summary

Unofficial Android fan port and visual fork of [doukutsu-rs](https://github.com/doukutsu-rs/doukutsu-rs). It keeps the original gameplay and pixel art, and adds widescreen fullscreen with cutout-aware safe areas, pixel-art virtual touch controls with an in-game layout editor, Simplified Chinese (GBK) script and stage-name support, and a GLES 3.0 HD-2D lighting pass.

The lighting pass separates background layers from solid foreground tiles, casts GPU-batched directional shadows from map blocks and slopes, adds a 1px rim light on exposed ledges, keeps character and NPC contact shadows on the ground while jumping, and uses soft, non-clipping light blending plus selective Bloom. Narrow 4:3 rooms use a matte side frame instead of stretched or blurred edges. The pause menu switches HD-2D between High, Medium, and Off. UI is drawn in a separate sharp overlay.

**This repository does not contain Cave Story game assets.** To build, supply your own legitimate copy of Cave Story freeware (Simplified Chinese v1.0.2 recommended):

```bash
rustup target add aarch64-linux-android armv7-linux-androideabi
scripts/pack_game_bundle.sh /path/to/your/cave-story
cd drsandroid && ./gradlew assembleDebug
```

Requires Rust 1.87+, Android SDK 35, NDK 28.0.13004108, and a JDK suitable for the Android Gradle Plugin. `game_bundle.zip` is generated locally and git-ignored.

Licenses: doukutsu-rs is MIT ([LICENSE](LICENSE)). The Chinese pixel font is derived from [Ark Pixel Font](https://github.com/TakWolf/ark-pixel-font) by TakWolf under the SIL Open Font License 1.1 ([assets/fonts/OFL-1.1.txt](assets/fonts/OFL-1.1.txt)).

Copyright notice: Cave Story (洞窟物語) and its original assets belong to Daisuke "Pixel" Amaya / Studio Pixel. This is an unofficial fan project and does not distribute original game data.
