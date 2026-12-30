# 洞窟物语 HD-2D 安卓同人版

基于 [doukutsu-rs](https://github.com/doukutsu-rs/doukutsu-rs) 的非官方安卓同人移植与画面增强分支。在保留原版玩法和像素画风的前提下，加入手机宽屏全屏、像素风虚拟按键、简体中文支持，以及一套面向 GLES 3.0 的 HD-2D 光影：背景与前景分层、地图块方向投影、平台受光边，以及克制的柔光与 Bloom，并附带一个可选的隐藏纪念室彩蛋。

本仓库**只包含引擎代码、着色器、开源字体、原创彩蛋像素图和构建脚本**，不包含任何《洞窟物语》原版游戏资源。构建前需要你自备一份合法取得的游戏数据。

## 功能

- **宽屏全屏与窄房间画框**：默认横向宽屏铺满手机屏幕，并处理刘海 / 挖孔安全区。本身只有 4:3 大小的房间，两侧不再拉伸或模糊边缘像素，而是使用按场景暗部色调匹配的深色哑光画框，地图边缘带细像素描边和向外渐隐的阴影。
- **HD-2D 光影与层次**：背景 / 远景与可碰撞的前景建筑块分开处理，远景加一层较浅的冷调空气遮罩往后推。前景墙体、平台和斜坡由 GPU 批处理向右下方背景投出方向阴影；暴露在空气中的平台顶边有 1 像素暖光受光边，悬空底边有暗倒角。光源使用不过曝的柔光混合，再叠加选择性 Bloom。暂停菜单可在「高 / 中 / 关」三档之间切换。文字和界面在独立叠加层绘制，保持锐利。
- **2D 光照图与 HD-2D 共存**：开启设置中的光照效果后，原引擎的 2D 光照图（`lights_2d`）可以和 HD-2D 同时工作。HD-2D 光源和主角周围的柔光会一并写入光照图，周边自然压暗，壁炉、存档盘等光源各自亮起。角色脚底接触阴影已移除。
- **像素风虚拟按键**：十字键和功能键使用带描边、倒角和按压反馈的像素造型，支持震动反馈。游戏内「触控布局自定义」可以调整位置、大小和透明度；默认透明度偏通透，暂停键放在右上功能区，避免挡住左上角血条。传送、物品栏和地图等界面打开时会屏蔽游戏按键，关闭界面的那次触碰不会再误触暂停键。
- **简体中文**：读取 GBK 编码的 TSC 脚本和关卡名，默认语言为简体中文（`zh.json`）。中文字体以方舟像素 12px 比例宽度简体字形为主，缺字由同尺寸的缝合像素 12px 补齐，生成 1 位 BMFont，边缘不做抗锯齿。
- **存档**：`Profile.dat` 采用原子写入，降低写入中断导致存档损坏的风险。

- **隐藏纪念室彩蛋**：用 `scripts/build_step3_memorial.py` 生成后，亚瑟之家（Pens1）下层会出现入口。屋内有纪念碑文、收录 8 首曲子的 Organya 点唱机、坐在窗边的原创橙色小猫「果果」，以及通过自定义 TSC 指令 `<HDTxxxx` 在 HD-2D 与原版像素之间切换的终端。

## 当前版本：1.1.0-step3.7

当前版本为 **1.1.0-step3.7**（Android `versionCode` 4），包含以下移动端触控改进：

- **传送界面修复**：快速点击关闭键也能正常关闭传送界面，不会误触暂停；关闭后不会再反复触发同一段传送对话。
- **自动连射**：暂停菜单 →「操作」中可分别开关「长按射击键连射」和「上滑锁定连射」，两者默认开启。按住射击键并向上滑动可锁定持续连发，再次点击射击键即可解除。
- **菜单操作**：设置菜单支持上下拖动滚动和点击上下箭头翻页；只有在同一项上按下并抬手才会触发。菜单项按下时有内凹反馈，返回上级菜单不会重复播放高亮效果。
- **虚拟按键手感与默认布局**：十字键按下方向时整面凹陷，类似游戏机十字键的翘板效果；其余虚拟按键统一为立体凹槽按压反馈，松手后回弹。默认布局调整为更适合双手操作的排布，在布局编辑器中重置即可恢复。

## 构建

### 环境

- Rust（`Cargo.toml` 要求 1.87 或更新），并安装安卓目标：
  ```bash
  rustup target add aarch64-linux-android armv7-linux-androideabi
  ```
- Android SDK：compile SDK 35、Build Tools 35.0.1
- Android NDK 28.0.13004108
- JDK 17（与当前 Android Gradle Plugin 匹配即可）
- 打包脚本需要 `bash` 和 `python3`；如需重新生成字体，另需 Pillow 和 fontTools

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

### 加入纪念室彩蛋（可选）

脚本读取你自备的简体中文版游戏目录，在 `--out` 指定的空目录中生成一份带纪念室的副本，不改动原目录。然后用这份副本打包：

```bash
python3 scripts/build_step3_memorial.py /path/to/Doukutsu --out /path/to/Doukutsu-memorial --font assets/fonts/zh_font.fnt
scripts/pack_game_bundle.sh /path/to/Doukutsu-memorial
```

输出目录同样含有原版游戏资源，请放在仓库之外。

### 编译 APK

```bash
cd drsandroid
./gradlew assembleDebug
```

调试包默认构建 `arm64-v8a` 和 `armeabi-v7a`，输出在 `drsandroid/app/build/outputs/apk/`。

### 重新生成中文字体（可选）

仓库已附带生成好的 `assets/fonts/zh_font.fnt` 与 `assets/fonts/zh_font_0.png`。若要重新生成：

1. 从 [TakWolf/ark-pixel-font](https://github.com/TakWolf/ark-pixel-font) 取得 `ark-pixel-12px-proportional-zh_hans.ttf`。
2. 从 [TakWolf/fusion-pixel-font](https://github.com/TakWolf/fusion-pixel-font) 取得 `fusion-pixel-12px-proportional-zh_hans.ttf`，用于补齐缺字。
3. 运行：
   ```bash
   ARK_PIXEL_TTF=/path/to/ark-pixel-12px-proportional-zh_hans.ttf \
   FUSION_PIXEL_TTF=/path/to/fusion-pixel-12px-proportional-zh_hans.ttf \
     python3 scripts/build_ark_pixel_bmfont.py
   ```

生成结果写回 `assets/fonts/`。如果本地已经有 `game_bundle.zip`，脚本会顺便更新其中的字体，并检查剧本文本是否缺字。

更完整的结构说明见 [docs/architecture.md](docs/architecture.md)，构建细节见 [docs/build.md](docs/build.md)。上游 doukutsu-rs 的原始说明保留在 [docs/upstream-README.md](docs/upstream-README.md)。

## 许可与致谢

- 引擎代码来自 [doukutsu-rs](https://github.com/doukutsu-rs/doukutsu-rs)，以 MIT 许可证发布，见 [LICENSE](LICENSE)。本分支的修改同样以 MIT 许可证提供。
- 中文像素字体来自 [Ark Pixel Font / 方舟像素字体](https://github.com/TakWolf/ark-pixel-font)，作者 TakWolf，许可证为 SIL Open Font License 1.1。许可证全文见 [assets/fonts/OFL-1.1.txt](assets/fonts/OFL-1.1.txt)。缺字补齐使用 [Fusion Pixel Font / 缝合像素字体](https://github.com/TakWolf/fusion-pixel-font)，相关许可证见 [assets/fonts/licenses/](assets/fonts/licenses/)。仓库中的 `zh_font.fnt` 与 `zh_font_0.png` 是由这两款字体栅格化得到的位图字体，继续遵循 OFL-1.1。
- `assets/easter-egg/NpcGuoguo.pbm` 是本项目原创的小猫「果果」像素图。
- **版权声明**：《洞窟物语》（Cave Story / 洞窟物語）及其原版图像、地图、脚本、音乐和可执行文件的版权属于天谷大輔（Daisuke "Pixel" Amaya）/ Studio Pixel。本仓库是非官方同人项目，与原作者及 doukutsu-rs 官方没有隶属关系，也不分发任何原版游戏资源。运行游戏需要你自行提供合法取得的游戏数据。

---

## English summary

Unofficial Android fan port and visual fork of [doukutsu-rs](https://github.com/doukutsu-rs/doukutsu-rs). It keeps the original gameplay and pixel art, and adds widescreen fullscreen with cutout-aware safe areas, pixel-art virtual touch controls with an in-game layout editor, Simplified Chinese (GBK) script and stage-name support, and a GLES 3.0 HD-2D lighting pass.

The lighting pass separates background layers from solid foreground tiles, casts GPU-batched directional shadows from map blocks and slopes, adds a 1px rim light on exposed ledges, and uses soft, non-clipping light blending plus selective Bloom. The engine's original 2D lightmap can run together with HD-2D and shares its light sources. Narrow 4:3 rooms use a matte side frame instead of stretched or blurred edges. The pause menu switches HD-2D between High, Medium, and Off. UI is drawn in a separate sharp overlay.

An optional hidden Memorial Room adds the original orange kitten "Guoguo", an 8-track Organya jukebox, and a `<HDTxxxx` TSC command that toggles HD-2D. Generate it from your own Simplified Chinese game folder with `python3 scripts/build_step3_memorial.py /path/to/Doukutsu --out /path/to/patched`, then pack the output folder.

**This repository does not contain Cave Story game assets.** To build, supply your own legitimate copy of Cave Story freeware (Simplified Chinese v1.0.2 recommended):

```bash
rustup target add aarch64-linux-android armv7-linux-androideabi
scripts/pack_game_bundle.sh /path/to/your/cave-story
cd drsandroid && ./gradlew assembleDebug
```

Requires Rust 1.87+, Android SDK 35, NDK 28.0.13004108, and a JDK suitable for the Android Gradle Plugin. `game_bundle.zip` is generated locally and git-ignored.

Licenses: doukutsu-rs is MIT ([LICENSE](LICENSE)). The Chinese pixel font is derived from [Ark Pixel Font](https://github.com/TakWolf/ark-pixel-font) by TakWolf with missing glyphs filled from [Fusion Pixel Font](https://github.com/TakWolf/fusion-pixel-font), both under the SIL Open Font License 1.1 ([assets/fonts/OFL-1.1.txt](assets/fonts/OFL-1.1.txt), [assets/fonts/licenses/](assets/fonts/licenses/)).

Copyright notice: Cave Story (洞窟物語) and its original assets belong to Daisuke "Pixel" Amaya / Studio Pixel. This is an unofficial fan project and does not distribute original game data.
