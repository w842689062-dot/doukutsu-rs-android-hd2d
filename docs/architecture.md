# 架构说明

本分支基于 doukutsu-rs 提交 `3a0f571`，面向安卓的改动集中在 Step 1 到 Step 2.8。

## 目录

| 路径 | 作用 |
| --- | --- |
| `src/` | 引擎主体（Rust） |
| `src/framework/render/hd2d_gl.rs` | GLES 3.0 HD-2D 着色器与多 Pass 合成 |
| `src/graphics/hd2d.rs` | 场景光照预设、光源、背景分层、地图块投影、受光边、贴地阴影 |
| `src/scene/game_scene.rs` | 在游戏场景中接入 HD-2D 绘制顺序 |
| `src/input/touch_controls.rs`、`src/input/touch_layout.rs` | 像素风虚拟按键与布局数据 |
| `src/menu/touch_customizer.rs` | 游戏内「触控布局自定义」 |
| `src/menu/pause_menu.rs` | 暂停菜单中的 HD-2D 高 / 中 / 关切换 |
| `src/data/builtin/builtin_data/locale/zh.json` | 简体中文界面文案，字体指向 `zh_font.fnt` |
| `src/data/builtin/builtin_data/hd2d/` | 分场景光照预设与发光体配置 |
| `drsandroid/` | Android 工程。`MainActivity` 负责解压本地打包的 `game_bundle.zip` |
| `assets/fonts/` | 方舟像素生成的中文 BMFont 与 OFL-1.1 许可证 |
| `scripts/` | 资源打包与字体生成脚本 |

## 安卓启动与资源

上游安卓版会在缺少数据时引导下载。本分支改为离线资源包：

1. 构建前用 `scripts/pack_game_bundle.sh` 把使用者自己的 `Doukutsu.exe` 和 `data/` 打成 `drsandroid/app/src/main/assets/game_bundle.zip`，并放入开源中文字体。
2. `MainActivity` 首次启动时将资源包解压到应用私有目录，然后进入 `GameActivity`。
3. 默认语言为 `zh`。`zh.json` 将脚本编码和关卡名编码设为 `gbk`，字体设为 `zh_font.fnt`。

`game_bundle.zip` 不进入版本库。

## 显示与触控

- 默认宽屏全屏。`GameActivity` 处理沉浸式系统栏、刘海短边布局和四边安全区，并把显示密度传给触控布局。
- 虚拟按键按 dp 布局，支持边缘锚定、按下反馈和震动。布局、大小、透明度可在游戏内自定义并保存。
- `Profile.dat` 写入改为先写临时文件再替换，避免中途失败留下半份存档。

## HD-2D 绘制

当前保留的是 Step 2.8 的效果，不包含早期试验过的丁达尔光束和移轴景深。

1. 场景先按原版像素绘制。背景层随后加上较浅的冷调遮罩，使远景退后，前景实体块保持接近原版的亮度。
2. 可见的实体地图块和斜坡合并为少量顶点，写入阴影遮罩，再由 GPU 按方向偏移合成投影。这样避免在 CPU 上逐像素拆矩形。
3. 暴露在空气中的平台和斜坡顶边绘制 1 像素受光边，悬空底边绘制暗倒角。
4. 主角和 NPC 的接触阴影从脚底向下射线寻找地面，跳跃时阴影留在地面，并随高度缩小、变淡。
5. `hd2d_gl.rs` 使用 GLES 3.00 程序完成光照与雾、Bloom 提取、Kawase 降采样 / 升采样和最终合成。光源采用不易过曝的柔光混合。
6. 窄于屏幕的房间在两侧绘制哑光画框，而不是拉伸场景边缘。
7. 界面与文字在场景合成之后单独叠加，避免被光照和 Bloom 糊掉。

暂停菜单可循环切换 HD-2D 高、中、关。中档减少投影层数和部分效果开销，关档回到不做这套后处理的画面。
