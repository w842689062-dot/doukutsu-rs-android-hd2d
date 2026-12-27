# 架构说明

本分支基于 doukutsu-rs 提交 `3a0f571`，面向安卓的改动覆盖 Step 1 到 Step 3.2。

## 目录

| 路径 | 作用 |
| --- | --- |
| `src/` | 引擎主体（Rust） |
| `src/framework/render/hd2d_gl.rs` | GLES 3.0 HD-2D 着色器与多 Pass 合成 |
| `src/graphics/hd2d.rs` | 场景光照预设、光源、背景分层、地图块投影、受光边 |
| `src/components/lights_2d.rs` | 2D 光照图，HD-2D 开启时共享其光源 |
| `src/scene/game_scene.rs` | 在游戏场景中接入 HD-2D 绘制顺序 |
| `src/input/touch_controls.rs`、`src/input/touch_layout.rs`、`src/input/touch_player_controller.rs` | 像素风虚拟按键、布局数据与触控输入隔离 |
| `src/game/scripting/tsc/` | 自定义 TSC 指令 `<HDTxxxx` |
| `src/step3_tests.rs` | 纪念室、点唱机、小猫素材与字体的单元测试 |
| `src/menu/touch_customizer.rs` | 游戏内「触控布局自定义」 |
| `src/menu/pause_menu.rs` | 暂停菜单中的 HD-2D 高 / 中 / 关切换 |
| `src/data/builtin/builtin_data/locale/zh.json` | 简体中文界面文案，字体指向 `zh_font.fnt` |
| `src/data/builtin/builtin_data/hd2d/` | 分场景光照预设与发光体配置 |
| `drsandroid/` | Android 工程。`MainActivity` 负责解压本地打包的 `game_bundle.zip` |
| `assets/fonts/` | 方舟像素 + 缝合像素生成的中文 BMFont 与许可证 |
| `assets/easter-egg/NpcGuoguo.pbm` | 原创小猫「果果」像素图 |
| `scripts/` | 资源打包、纪念室生成与字体生成脚本 |

## 安卓启动与资源

上游安卓版会在缺少数据时引导下载。本分支改为离线资源包：

1. 构建前用 `scripts/pack_game_bundle.sh` 把使用者自己的 `Doukutsu.exe` 和 `data/` 打成 `drsandroid/app/src/main/assets/game_bundle.zip`，并放入开源中文字体。
2. `MainActivity` 首次启动时将资源包解压到应用私有目录，然后进入 `GameActivity`。
3. 默认语言为 `zh`。`zh.json` 将脚本编码和关卡名编码设为 `gbk`，字体设为 `zh_font.fnt`。字体以 Ark Pixel 12px 为主，缺失字形由 Fusion Pixel 12px 补齐，生成时会拒绝空字形和 .notdef 方框。

`game_bundle.zip` 不进入版本库。

## 显示与触控

- 默认宽屏全屏。`GameActivity` 处理沉浸式系统栏、刘海短边布局和四边安全区，并把显示密度传给触控布局。
- 虚拟按键按 dp 布局，支持边缘锚定、按下反馈和震动。布局、大小、透明度可在游戏内自定义并保存。
- 传送、物品栏、地图和暂停菜单打开时，游戏触控按键被禁用；在这些界面中按下的手指在抬起前不会触发游戏按键，因此点 X 关闭界面不会连带打开暂停菜单。对话结束后仍按着的手指也不会触发暂停、物品栏或地图键。
- `Profile.dat` 写入改为先写临时文件再替换，避免中途失败留下半份存档。

## HD-2D 绘制

当前效果不包含早期试验过的丁达尔光束、移轴景深和角色脚底接触阴影。

1. 场景先按原版像素绘制。背景层随后加上较浅的冷调遮罩，使远景退后，前景实体块保持接近原版的亮度。
2. 可见的实体地图块和斜坡合并为少量顶点，写入阴影遮罩，再由 GPU 按方向偏移合成投影。这样避免在 CPU 上逐像素拆矩形。
3. 暴露在空气中的平台和斜坡顶边绘制 1 像素受光边，悬空底边绘制暗倒角。
4. 若开启光照效果，`lights_2d` 会在 HD-2D 后处理之前合成 2D 光照图。HD-2D 开启时，两者共用同一组光源，并略微抬高环境底色，避免叠加后过暗。
5. `hd2d_gl.rs` 使用 GLES 3.00 程序完成光照与雾、Bloom 提取、Kawase 降采样 / 升采样和最终合成。光源采用不易过曝的柔光混合。
6. 窄于屏幕的房间在两侧绘制哑光画框，而不是拉伸场景边缘。
7. 界面与文字在场景合成之后单独叠加，避免被光照和 Bloom 糊掉。

暂停菜单可循环切换 HD-2D 高、中、关。中档减少投影层数和部分效果开销，关档回到不做这套后处理的画面。

## 隐藏纪念室

纪念室是追加的第 95 号关卡，入口在亚瑟之家（Pens1）的 `(18, 11)`。屋内有纪念碑文、8 首曲目的 Organya 点唱机、小猫「果果」和 HD-2D 切换终端。

- `scripts/build_step3_memorial.py` 基于使用者自备的游戏数据生成 `stage.sect`、Pens1 入口补丁和 `Memorial.*`，并复制 `NpcGuoguo.pbm`。
- `src/data/vanilla.rs` 在已有 `stage.sect` 但缺少 `Org/` 时仍会解出音乐和位图，并保留这份 `stage.sect`。
- `<HDTxxxx` 切换 HD-2D 与原版像素：切换后为 HD-2D 则继续执行，为原版则跳转到事件 `xxxx`。
