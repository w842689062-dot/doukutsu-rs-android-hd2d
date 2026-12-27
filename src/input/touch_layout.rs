//! Shared v0.2 touch layout (touch-controls-spec.md) with Step 1.2
//! full-screen edge anchoring, per-button customization, atomic persistence,
//! and Android haptic feedback.

use crate::framework::context::Context;
use crate::framework::error::GameResult;
use crate::framework::filesystem;
use crate::game::shared_game_state::SharedGameState;

pub const ACTION_VISUAL_DP: f32 = 64.0;
#[allow(dead_code)]
pub const ACTION_HIT_DP: f32 = 76.8; // 64 * 1.20 ≈ 77
pub const ACTION_CENTER_DIST_DP: f32 = 70.0;
pub const WEAPON_VISUAL_DP: f32 = 46.0;
pub const AUX_VISUAL_DP: f32 = 48.0;
pub const DPAD_VISUAL_DP: f32 = 120.0;
pub const HIT_EXPAND: f32 = 1.20;
pub const SLIDE_OUT: f32 = 1.30;

pub const SAFE_LEFT_DP: f32 = 24.0;
pub const SAFE_RIGHT_DP: f32 = 24.0;
pub const SAFE_TOP_DP: f32 = 12.0;
/// Bottom 24dp is reserved for the system gesture area.
pub const SAFE_BOTTOM_DP: f32 = 24.0;

pub const CUSTOM_LAYOUT_PATH: &str = "/touch_layout_custom.json";
pub const MIN_SCALE: f32 = 0.65;
pub const MAX_SCALE: f32 = 1.50;
pub const MIN_OPACITY: f32 = 0.30;
pub const MAX_OPACITY: f32 = 1.40;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum TouchElementId {
    Dpad,
    Jump,
    Shoot,
    PrevWeapon,
    NextWeapon,
    Inventory,
    Map,
    Pause,
}

impl TouchElementId {
    pub const ALL: [TouchElementId; 8] = [
        TouchElementId::Dpad,
        TouchElementId::Jump,
        TouchElementId::Shoot,
        TouchElementId::PrevWeapon,
        TouchElementId::NextWeapon,
        TouchElementId::Inventory,
        TouchElementId::Map,
        TouchElementId::Pause,
    ];

    pub fn label_zh(self) -> &'static str {
        match self {
            TouchElementId::Dpad => "方向",
            TouchElementId::Jump => "跳跃",
            TouchElementId::Shoot => "射击",
            TouchElementId::PrevWeapon => "上武",
            TouchElementId::NextWeapon => "下武",
            TouchElementId::Inventory => "背包",
            TouchElementId::Map => "地图",
            TouchElementId::Pause => "暂停",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ButtonOverride {
    #[serde(default)]
    pub offset_x_dp: f32,
    #[serde(default)]
    pub offset_y_dp: f32,
    #[serde(default = "default_scale")]
    pub scale: f32,
}

fn default_scale() -> f32 {
    1.0
}

fn default_opacity() -> f32 {
    0.72
}

fn default_true() -> bool {
    true
}

fn default_version() -> u32 {
    1
}

impl Default for ButtonOverride {
    fn default() -> Self {
        Self { offset_x_dp: 0.0, offset_y_dp: 0.0, scale: 1.0 }
    }
}

impl ButtonOverride {
    pub fn clamp(&mut self) {
        if !self.offset_x_dp.is_finite() {
            self.offset_x_dp = 0.0;
        }
        if !self.offset_y_dp.is_finite() {
            self.offset_y_dp = 0.0;
        }
        if !self.scale.is_finite() {
            self.scale = 1.0;
        }
        self.offset_x_dp = self.offset_x_dp.clamp(-600.0, 600.0);
        self.offset_y_dp = self.offset_y_dp.clamp(-400.0, 400.0);
        self.scale = self.scale.clamp(MIN_SCALE, MAX_SCALE);
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TouchLayoutCustom {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default = "default_opacity")]
    pub opacity: f32,
    #[serde(default = "default_true")]
    pub haptic_enabled: bool,
    #[serde(default)]
    pub dpad: ButtonOverride,
    #[serde(default)]
    pub jump: ButtonOverride,
    #[serde(default)]
    pub shoot: ButtonOverride,
    #[serde(default)]
    pub prev_weapon: ButtonOverride,
    #[serde(default)]
    pub next_weapon: ButtonOverride,
    #[serde(default)]
    pub inventory: ButtonOverride,
    #[serde(default)]
    pub map: ButtonOverride,
    #[serde(default)]
    pub pause: ButtonOverride,
}

impl Default for TouchLayoutCustom {
    fn default() -> Self {
        Self {
            version: 2,
            opacity: 0.72,
            haptic_enabled: true,
            dpad: ButtonOverride::default(),
            jump: ButtonOverride::default(),
            shoot: ButtonOverride::default(),
            prev_weapon: ButtonOverride::default(),
            next_weapon: ButtonOverride::default(),
            inventory: ButtonOverride::default(),
            map: ButtonOverride::default(),
            pause: ButtonOverride::default(),
        }
    }
}

impl TouchLayoutCustom {

    /// Step 2.8: older saved layouts that still use the previous defaults pick up
    /// the cleaner default arrangement and the slightly lower resting opacity.
    /// Explicit per-button customizations are kept.
    fn migrate_to_v2(&mut self) {
        if self.version >= 2 {
            return;
        }
        let unmodified = self.dpad == ButtonOverride::default()
            && self.jump == ButtonOverride::default()
            && self.shoot == ButtonOverride::default()
            && self.prev_weapon == ButtonOverride::default()
            && self.next_weapon == ButtonOverride::default()
            && self.inventory == ButtonOverride::default()
            && self.map == ButtonOverride::default()
            && self.pause == ButtonOverride::default();
        if unmodified && (self.opacity - 1.0).abs() < 0.001 {
            self.opacity = 0.72;
        } else if (self.opacity - 1.0).abs() < 0.001 {
            self.opacity = 0.72;
        }
        let _ = unmodified;
        self.version = 2;
    }

    pub fn clamp_all(&mut self) {
        if !self.opacity.is_finite() {
            self.opacity = 1.0;
        }
        self.opacity = self.opacity.clamp(MIN_OPACITY, MAX_OPACITY);
        self.dpad.clamp();
        self.jump.clamp();
        self.shoot.clamp();
        self.prev_weapon.clamp();
        self.next_weapon.clamp();
        self.inventory.clamp();
        self.map.clamp();
        self.pause.clamp();
    }

    pub fn get(&self, id: TouchElementId) -> &ButtonOverride {
        match id {
            TouchElementId::Dpad => &self.dpad,
            TouchElementId::Jump => &self.jump,
            TouchElementId::Shoot => &self.shoot,
            TouchElementId::PrevWeapon => &self.prev_weapon,
            TouchElementId::NextWeapon => &self.next_weapon,
            TouchElementId::Inventory => &self.inventory,
            TouchElementId::Map => &self.map,
            TouchElementId::Pause => &self.pause,
        }
    }

    pub fn get_mut(&mut self, id: TouchElementId) -> &mut ButtonOverride {
        match id {
            TouchElementId::Dpad => &mut self.dpad,
            TouchElementId::Jump => &mut self.jump,
            TouchElementId::Shoot => &mut self.shoot,
            TouchElementId::PrevWeapon => &mut self.prev_weapon,
            TouchElementId::NextWeapon => &mut self.next_weapon,
            TouchElementId::Inventory => &mut self.inventory,
            TouchElementId::Map => &mut self.map,
            TouchElementId::Pause => &mut self.pause,
        }
    }

    pub fn load(ctx: &Context) -> Self {
        if let Ok(file) = filesystem::user_open(ctx, CUSTOM_LAYOUT_PATH) {
            match serde_json::from_reader::<_, TouchLayoutCustom>(file) {
                Ok(mut custom) => {
                    custom.migrate_to_v2();
                    custom.clamp_all();
                    return custom;
                }
                Err(e) => {
                    log::warn!("Failed to parse {}: {}; using defaults.", CUSTOM_LAYOUT_PATH, e);
                }
            }
        }
        Self::default()
    }

    pub fn save(&self, ctx: &Context) -> GameResult {
        let mut copy = self.clone();
        copy.clamp_all();
        let bytes = serde_json::to_vec_pretty(&copy)
            .map_err(|e| crate::framework::error::GameError::ParseError(e.to_string()))?;

        if let Some(physical) = filesystem::user_physical_path(ctx, CUSTOM_LAYOUT_PATH) {
            if let Err(e) = write_file_atomically(&physical, &bytes) {
                log::warn!("Atomic write failed for {:?}: {}; falling back to direct write.", physical, e);
                let mut file = filesystem::user_create(ctx, CUSTOM_LAYOUT_PATH)?;
                use std::io::Write;
                file.write_all(&bytes)?;
                file.flush()?;
            }
        } else {
            let mut file = filesystem::user_create(ctx, CUSTOM_LAYOUT_PATH)?;
            use std::io::Write;
            file.write_all(&bytes)?;
            file.flush()?;
        }
        Ok(())
    }
}

fn write_file_atomically(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;

    let tmp = {
        let mut tmp = path.as_os_str().to_os_string();
        tmp.push(".tmp");
        std::path::PathBuf::from(tmp)
    };
    {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.flush()?;
        file.sync_all()?;
    }
    std::fs::rename(&tmp, path)?;
    if let Some(parent) = path.parent() {
        if let Ok(dir) = std::fs::File::open(parent) {
            let _ = dir.sync_all();
        }
    }
    Ok(())
}

/// Trigger a subtle Android haptic tick when a touch button is pressed.
/// Never panics or crashes if vibrator hardware/permission is unavailable.
#[cfg(target_os = "android")]
pub fn trigger_touch_haptic(duration_ms: i32) {
    let _ = (|| -> GameResult<()> {
        unsafe {
            use jni::objects::{JObject, JValue};
            use jni::JavaVM;

            let vm_ptr = ndk_context::android_context().vm().cast();
            let vm = JavaVM::from_raw(vm_ptr)?;
            let vm_env = vm.attach_current_thread()?;
            let activity = vm_env.new_global_ref(JObject::from_raw(
                ndk_context::android_context().context().cast(),
            ))?;
            let _ = vm_env.call_method(
                activity.as_obj(),
                "triggerHaptic",
                "(I)V",
                &[JValue::Int(duration_ms)],
            );
            // Clear any unexpected Java exception so JNI stays clean.
            if vm_env.exception_check().unwrap_or(false) {
                let _ = vm_env.exception_clear();
            }
            Ok(())
        }
    })();
}

#[cfg(not(target_os = "android"))]
pub fn trigger_touch_haptic(_duration_ms: i32) {}

#[derive(Clone, Copy, Debug)]
pub struct CircleButton {
    pub cx: f32,
    pub cy: f32,
    pub visual_r: f32,
    pub hit_r: f32,
}

impl CircleButton {
    pub fn contains(&self, x: f32, y: f32, radius: f32) -> bool {
        let dx = x - self.cx;
        let dy = y - self.cy;
        dx * dx + dy * dy <= radius * radius
    }

    pub fn dist2(&self, x: f32, y: f32) -> f32 {
        let dx = x - self.cx;
        let dy = y - self.cy;
        dx * dx + dy * dy
    }
}

#[derive(Clone, Copy, Debug)]
pub struct TouchLayout {
    pub dpad: CircleButton,
    pub jump: CircleButton,
    pub shoot: CircleButton,
    pub prev_weapon: CircleButton,
    pub next_weapon: CircleButton,
    pub inventory: CircleButton,
    pub map: CircleButton,
    pub pause: CircleButton,
    pub fast_forward: CircleButton,
    pub lx_per_dp: f32,
    pub ly_per_dp: f32,
}

impl TouchLayout {
    pub fn button_by_id(&self, id: TouchElementId) -> CircleButton {
        match id {
            TouchElementId::Dpad => self.dpad,
            TouchElementId::Jump => self.jump,
            TouchElementId::Shoot => self.shoot,
            TouchElementId::PrevWeapon => self.prev_weapon,
            TouchElementId::NextWeapon => self.next_weapon,
            TouchElementId::Inventory => self.inventory,
            TouchElementId::Map => self.map,
            TouchElementId::Pause => self.pause,
        }
    }
}

fn button(cx: f32, cy: f32, visual_dp: f32, lx: f32, ly: f32) -> CircleButton {
    let visual_r = visual_dp * 0.5 * ((lx + ly) * 0.5);
    let hit_r = visual_r * HIT_EXPAND;
    CircleButton { cx, cy, visual_r, hit_r }
}

fn apply_override(
    mut btn: CircleButton,
    ov: &ButtonOverride,
    lx: f32,
    ly: f32,
    canvas: (f32, f32),
    safe: (f32, f32, f32, f32),
) -> CircleButton {
    let scale = ov.scale.clamp(MIN_SCALE, MAX_SCALE);
    btn.visual_r *= scale;
    btn.hit_r = btn.visual_r * HIT_EXPAND;
    btn.cx += ov.offset_x_dp * lx;
    btn.cy += ov.offset_y_dp * ly;

    // Keep the visual circle within screen + cutout bounds so a user can never lose a button off-screen.
    let min_x = (safe.0 * 0.5).max(btn.visual_r);
    let max_x = (canvas.0 - (safe.2 * 0.5).max(btn.visual_r)).max(min_x);
    let min_y = (safe.1 * 0.5).max(btn.visual_r);
    let max_y = (canvas.1 - (safe.3 * 0.5).max(btn.visual_r)).max(min_y);
    btn.cx = btn.cx.clamp(min_x, max_x);
    btn.cy = btn.cy.clamp(min_y, max_y);
    btn
}

/// Canvas-logical units per dp, using physical viewport pixels and Android density.
pub fn logical_per_dp(ctx: &Context, canvas: (f32, f32)) -> (f32, f32) {
    let vp = ctx.viewport.viewport_rect;
    let vw = vp.right.saturating_sub(vp.left).max(1) as f32;
    let vh = vp.bottom.saturating_sub(vp.top).max(1) as f32;
    let mut density = ctx.viewport.display_density;
    if !(density > 0.1) {
        // Fallback: assume a landscape short side of about 360dp.
        density = (ctx.viewport.window_size.1.max(1) as f32 / 360.0).max(1.0);
    }
    (density * canvas.0 / vw, density * canvas.1 / vh)
}

pub fn compute_base(state: &SharedGameState, ctx: &Context) -> (TouchLayout, (f32, f32, f32, f32)) {
    let canvas = state.canvas_size;
    let (lx, ly) = logical_per_dp(ctx, canvas);
    let insets = ctx.viewport.effective_insets;
    let vp = ctx.viewport.viewport_rect;
    let vw = vp.right.saturating_sub(vp.left).max(1) as f32;
    let vh = vp.bottom.saturating_sub(vp.top).max(1) as f32;
    let inset_l = insets.0 * canvas.0 / vw;
    let inset_t = insets.1 * canvas.1 / vh;
    let inset_r = insets.2 * canvas.0 / vw;
    let inset_b = insets.3 * canvas.1 / vh;

    let safe_l = inset_l.max(SAFE_LEFT_DP * lx);
    let safe_r = inset_r.max(SAFE_RIGHT_DP * lx);
    let safe_t = inset_t.max(SAFE_TOP_DP * ly);
    let safe_b = inset_b.max(SAFE_BOTTOM_DP * ly);

    let w = canvas.0;
    let h = canvas.1;

    // Anchor D-Pad cleanly to the left/bottom safe edge of the full widescreen canvas.
    let dpad_cx = safe_l + (DPAD_VISUAL_DP * 0.5 + 6.0) * lx;
    let dpad_cy = (h - safe_b) - (DPAD_VISUAL_DP * 0.5 + 6.0) * ly;
    let mut dpad = button(dpad_cx, dpad_cy, DPAD_VISUAL_DP, lx, ly);
    let dpad_capture = dpad.visual_r * 1.2;
    if dpad.cx - dpad_capture < safe_l {
        dpad.cx = safe_l + dpad_capture;
    }
    if dpad.cy + dpad_capture > h - safe_b {
        dpad.cy = h - safe_b - dpad_capture;
    }

    // Anchor Jump cleanly to the right/bottom safe edge of the full widescreen canvas.
    let jump_cx = (w - safe_r) - (ACTION_VISUAL_DP * 0.5 + 14.0) * lx;
    let jump_cy = (h - safe_b) - (ACTION_VISUAL_DP * 0.5 + 12.0) * ly;
    let mut jump = button(jump_cx, jump_cy, ACTION_VISUAL_DP, lx, ly);
    if jump.cx + jump.hit_r > w - safe_r {
        jump.cx = w - safe_r - jump.hit_r;
    }
    if jump.cy + jump.hit_r > h - safe_b {
        jump.cy = h - safe_b - jump.hit_r;
    }

    // Shoot: 70dp from jump, 150° (left and 30° up).
    let dx = ACTION_CENTER_DIST_DP * 30f32.to_radians().cos() * lx;
    let dy = ACTION_CENTER_DIST_DP * 30f32.to_radians().sin() * ly;
    let shoot = button(jump.cx - dx, jump.cy - dy, ACTION_VISUAL_DP, lx, ly);

    // Compact weapon pair, side by side above the Shoot/Jump thumb arc.
    let weapon_y = shoot.cy.min(jump.cy) - 78.0 * ly;
    let pair_cx = (shoot.cx + jump.cx) * 0.5;
    let prev_weapon = button(pair_cx - 28.0 * lx, weapon_y, WEAPON_VISUAL_DP, lx, ly);
    let mut next_weapon = button(pair_cx + 28.0 * lx, weapon_y, WEAPON_VISUAL_DP, lx, ly);

    let inv_r_visual = AUX_VISUAL_DP * 0.5 * ((lx + ly) * 0.5);
    let inv_hit = inv_r_visual * HIT_EXPAND;
    // Top-right utility row, left to right: Map, Inventory, Pause. Top-left HUD stays clear.
    let pause = button(w - safe_r - inv_hit, safe_t + inv_hit, AUX_VISUAL_DP, lx, ly);
    let util_gap = (AUX_VISUAL_DP * HIT_EXPAND + 8.0) * lx;
    let inventory = button(pause.cx - util_gap, pause.cy, AUX_VISUAL_DP, lx, ly);
    let map = button(inventory.cx - util_gap, inventory.cy, AUX_VISUAL_DP, lx, ly);

    let fast_forward = button(inventory.cx, inventory.cy, AUX_VISUAL_DP, lx, ly);

    let top_row_bottom = inventory.cy + inventory.hit_r;
    if next_weapon.cy - next_weapon.hit_r < top_row_bottom + 2.0 * ly {
        let min_cy = shoot.cy - 72.0 * ly;
        next_weapon.cy = (top_row_bottom + 2.0 * ly + next_weapon.hit_r).min(min_cy.max(next_weapon.cy));
    }

    let layout = TouchLayout {
        dpad,
        jump,
        shoot,
        prev_weapon,
        next_weapon,
        inventory,
        map,
        pause,
        fast_forward,
        lx_per_dp: lx,
        ly_per_dp: ly,
    };
    (layout, (safe_l, safe_t, safe_r, safe_b))
}

pub fn compute_with_custom(
    state: &SharedGameState,
    ctx: &Context,
    custom: &TouchLayoutCustom,
) -> TouchLayout {
    let (mut layout, safe) = compute_base(state, ctx);
    let canvas = state.canvas_size;
    let lx = layout.lx_per_dp;
    let ly = layout.ly_per_dp;

    layout.dpad = apply_override(layout.dpad, &custom.dpad, lx, ly, canvas, safe);
    layout.jump = apply_override(layout.jump, &custom.jump, lx, ly, canvas, safe);
    layout.shoot = apply_override(layout.shoot, &custom.shoot, lx, ly, canvas, safe);
    layout.prev_weapon = apply_override(layout.prev_weapon, &custom.prev_weapon, lx, ly, canvas, safe);
    layout.next_weapon = apply_override(layout.next_weapon, &custom.next_weapon, lx, ly, canvas, safe);
    layout.inventory = apply_override(layout.inventory, &custom.inventory, lx, ly, canvas, safe);
    layout.map = apply_override(layout.map, &custom.map, lx, ly, canvas, safe);
    layout.pause = apply_override(layout.pause, &custom.pause, lx, ly, canvas, safe);
    layout.fast_forward = layout.inventory;

    layout
}

pub fn compute(state: &SharedGameState, ctx: &Context) -> TouchLayout {
    compute_with_custom(state, ctx, &state.touch_custom)
}
