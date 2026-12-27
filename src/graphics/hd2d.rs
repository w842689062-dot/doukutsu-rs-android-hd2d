use std::collections::HashMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::common::{Color, Rect, interpolate_fix9_scale};
use crate::components::draw_common::Alignment;
use crate::framework::context::Context;
use crate::framework::error::GameResult;
use crate::framework::graphics::{self, BlendMode};
use crate::game::caret::CaretType;
use crate::game::frame::Frame;
use crate::game::npc::list::{NPCAccessToken, NPCList};
use crate::game::player::Player;
use crate::game::shared_game_state::SharedGameState;
use crate::game::stage::Stage;
use crate::game::weapon::bullet::BulletManager;

pub const HD2D_MAX_LIGHTS: usize = 32;
pub const HD2D_MAX_SHADOWS: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Hd2dQuality {
    High,
    Medium,
    Off,
}

impl Default for Hd2dQuality {
    fn default() -> Self {
        Hd2dQuality::High
    }
}

impl Hd2dQuality {
    pub fn cycle(self) -> Self {
        match self {
            Hd2dQuality::High => Hd2dQuality::Medium,
            Hd2dQuality::Medium => Hd2dQuality::Off,
            Hd2dQuality::Off => Hd2dQuality::High,
        }
    }

    pub fn is_enabled(self) -> bool {
        self != Hd2dQuality::Off
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Hd2dBiomePreset {
    #[serde(default)]
    pub label: String,
    pub ambient_rgb: [f32; 3],
    pub min_light_floor: f32,
    pub fog_rgb: [f32; 3],
    pub fog_density: f32,
    pub fog_top: f32,
    pub fog_bottom: f32,
    pub particle_type: String,
    pub particle_rgb: [f32; 3],
    pub particle_count: usize,
    pub bloom_threshold: f32,
    pub bloom_intensity: f32,
    pub shadow_tint: [f32; 3],
    pub highlight_tint: [f32; 3],
    pub split_strength: f32,
    pub tilt_top: f32,
    pub tilt_bottom: f32,
    pub vignette: f32,
}

impl Default for Hd2dBiomePreset {
    fn default() -> Self {
        Self {
            label: "default_cave".to_owned(),
            ambient_rgb: [1.00, 1.00, 0.98],
            min_light_floor: 0.96,
            fog_rgb: [0.14, 0.20, 0.30],
            fog_density: 0.20,
            fog_top: 0.55,
            fog_bottom: 0.88,
            particle_type: "dust_cool".to_owned(),
            particle_rgb: [0.72, 0.84, 0.96],
            particle_count: 24,
            bloom_threshold: 0.72,
            bloom_intensity: 0.45,
            shadow_tint: [0.90, 0.95, 1.06],
            highlight_tint: [1.08, 1.02, 0.92],
            split_strength: 0.26,
            tilt_top: 0.36,
            tilt_bottom: 0.30,
            vignette: 0.22,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
struct StagePresetEntry {
    stage_id: usize,
    preset: String,
}

#[derive(Debug, Clone, Deserialize)]
struct StagePresetsFile {
    presets: HashMap<String, Hd2dBiomePreset>,
    stages: Vec<StagePresetEntry>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PlayerFollowLightSpec {
    pub color_rgb: [f32; 3],
    pub radius_px: f32,
    pub intensity: f32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NpcLightSpec {
    pub npc_id: u16,
    pub color_rgb: [f32; 3],
    pub radius_px: f32,
    pub intensity: f32,
    #[serde(default)]
    pub flicker_amp: f32,
    #[serde(default)]
    pub flicker_hz: f32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct WeaponBulletLightSpec {
    pub weapon_type: String,
    pub color_rgb: [f32; 3],
    pub radius_px: f32,
    pub intensity: f32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CaretLightSpec {
    pub caret_type: String,
    pub color_rgb: [f32; 3],
    pub radius_px: f32,
    pub intensity: f32,
}

#[derive(Debug, Clone, Deserialize)]
struct LightEmittersFile {
    player_follow_light: PlayerFollowLightSpec,
    npc_lights: Vec<NpcLightSpec>,
    weapon_bullet_lights: Vec<WeaponBulletLightSpec>,
    caret_lights: Vec<CaretLightSpec>,
}

pub struct Hd2dConfigDb {
    presets: HashMap<String, Hd2dBiomePreset>,
    stage_to_preset: HashMap<usize, String>,
    default_preset: Hd2dBiomePreset,
    player_follow_light: PlayerFollowLightSpec,
    npc_lights: HashMap<u16, NpcLightSpec>,
    bullet_lights: HashMap<String, WeaponBulletLightSpec>,
    caret_lights: HashMap<String, CaretLightSpec>,
}

impl Hd2dConfigDb {
    fn load() -> Self {
        const STAGE_PRESETS_JSON: &str =
            include_str!("../data/builtin/builtin_data/hd2d/hd2d-stage-presets.json");
        const LIGHT_EMITTERS_JSON: &str =
            include_str!("../data/builtin/builtin_data/hd2d/hd2d-light-emitters.json");

        let mut presets = HashMap::new();
        let mut stage_to_preset = HashMap::new();
        match serde_json::from_str::<StagePresetsFile>(STAGE_PRESETS_JSON) {
            Ok(file) => {
                presets = file.presets;
                for entry in file.stages {
                    stage_to_preset.insert(entry.stage_id, entry.preset);
                }
            }
            Err(err) => {
                log::warn!("HD-2D: failed to parse hd2d-stage-presets.json, using fallback defaults: {err}");
            }
        }

        let default_preset = presets.get("first_cave").cloned().unwrap_or_default();

        let mut player_follow_light = PlayerFollowLightSpec {
            color_rgb: [1.0, 0.92, 0.78],
            radius_px: 56.0,
            intensity: 0.42,
        };
        let mut npc_lights = HashMap::new();
        let mut bullet_lights = HashMap::new();
        let mut caret_lights = HashMap::new();

        match serde_json::from_str::<LightEmittersFile>(LIGHT_EMITTERS_JSON) {
            Ok(file) => {
                player_follow_light = file.player_follow_light;
                for item in file.npc_lights {
                    npc_lights.insert(item.npc_id, item);
                }
                for item in file.weapon_bullet_lights {
                    bullet_lights.insert(item.weapon_type.clone(), item);
                }
                for item in file.caret_lights {
                    caret_lights.insert(item.caret_type.clone(), item);
                }
            }
            Err(err) => {
                log::warn!("HD-2D: failed to parse hd2d-light-emitters.json, using fallback defaults: {err}");
            }
        }

        Self {
            presets,
            stage_to_preset,
            default_preset,
            player_follow_light,
            npc_lights,
            bullet_lights,
            caret_lights,
        }
    }

    pub fn preset_for_stage(&self, stage_id: usize) -> &Hd2dBiomePreset {
        self.stage_to_preset
            .get(&stage_id)
            .and_then(|name| self.presets.get(name))
            .unwrap_or(&self.default_preset)
    }
}

static HD2D_DB: OnceLock<Hd2dConfigDb> = OnceLock::new();

pub fn db() -> &'static Hd2dConfigDb {
    HD2D_DB.get_or_init(Hd2dConfigDb::load)
}

#[derive(Debug, Clone, Copy)]
pub struct Hd2dPointLight {
    /// GL UV coordinates (0..1, 0..1), where y=1 is top of screen, y=0 is bottom.
    pub uv: [f32; 2],
    /// Radius normalized to logical canvas height (aspect-corrected in shader).
    pub radius_uv_y: f32,
    pub color: [f32; 3],
    pub intensity: f32,
    pub priority: f32,
}

#[derive(Debug, Clone)]
pub struct Hd2dFrameParams {
    pub active: bool,
    pub quality: Hd2dQuality,
    pub time_sec: f32,
    pub preset: Hd2dBiomePreset,
    /// Player GL UV (0..1, 0..1) where y=1 is top, y=0 is bottom.
    pub player_uv: [f32; 2],
    /// Playable stage bounds in GL UV space: (left_uv, bottom_uv, right_uv, top_uv).
    pub stage_uv_rect: [f32; 4],
    /// Deep matte biome frame RGB for narrow-stage margins.
    pub frame_rgb: [f32; 3],
    /// Soft ground contact shadows: (uv_x, uv_y, radius_uv_y, strength).
    pub shadows: Vec<[f32; 4]>,
    pub lights: Vec<Hd2dPointLight>,
}

impl Default for Hd2dFrameParams {
    fn default() -> Self {
        Self {
            active: false,
            quality: Hd2dQuality::Off,
            time_sec: 0.0,
            preset: Hd2dBiomePreset::default(),
            player_uv: [0.5, 0.5],
            stage_uv_rect: [0.0, 0.0, 1.0, 1.0],
            frame_rgb: [0.045, 0.050, 0.062],
            shadows: Vec::new(),
            lights: Vec::new(),
        }
    }
}

/// Deep matte biome-tinted slate for narrow-stage architectural frames.
pub fn stage_frame_matte(stage_id: usize) -> [f32; 3] {
    let p = db().preset_for_stage(stage_id);
    [
        (0.030 + p.shadow_tint[2] * 0.018).clamp(0.028, 0.070),
        (0.034 + p.shadow_tint[1] * 0.016).clamp(0.030, 0.074),
        (0.042 + p.shadow_tint[0] * 0.020).clamp(0.036, 0.088),
    ]
}

fn weapon_name_for_bullet(btype: u16) -> Option<&'static str> {
    match btype {
        4..=6 => Some("PolarStar"),
        7..=9 => Some("Fireball"),
        10..=12 => Some("MachineGun"),
        13..=18 => Some("MissileLauncher"),
        19..=24 => Some("Bubbler"),
        28..=33 => Some("SuperMissileLauncher"),
        34..=36 => Some("Nemesis"),
        37..=42 => Some("Spur"),
        _ => None,
    }
}

fn caret_name(ctype: CaretType) -> Option<&'static str> {
    match ctype {
        CaretType::Shoot => Some("Shoot"),
        CaretType::ProjectileDissipation | CaretType::SmallProjectileDissipation => Some("ProjectileDissipation"),
        CaretType::Explosion => Some("Explosion"),
        _ => None,
    }
}


fn tile_attr_xy(stage: &Stage, tx: i32, ty: i32) -> u8 {
    if tx < 0 || ty < 0 || tx >= stage.map.width as i32 || ty >= stage.map.height as i32 {
        return 0;
    }
    let idx = ty as usize * stage.map.width as usize + tx as usize;
    match stage.map.tiles.get(idx) {
        Some(t) => stage.map.attrib.get(*t as usize).copied().unwrap_or(0),
        None => 0,
    }
}

fn is_full_ground(attr: u8) -> bool {
    matches!(attr, 0x03 | 0x05 | 0x41 | 0x43 | 0x44 | 0x46 | 0x61 | 0x64)
}

fn is_platform_ground(attr: u8) -> bool {
    attr == 0x4a
}

/// Floor-slope surface height in tile-local Y (0 top .. 1 bottom) at local X.
fn floor_slope_surface_local_y(attr: u8, lx: f32) -> Option<f32> {
    let x = lx.clamp(0.0, 1.0);
    match attr {
        0x5c | 0x7c => Some(x),
        0x5d | 0x7d => Some(1.0 - x),
        0x54 | 0x74 => Some(0.5 * x),
        0x55 | 0x75 => Some(0.5 + 0.5 * x),
        0x56 | 0x76 => Some(1.0 - 0.5 * x),
        0x57 | 0x77 => Some(0.5 * (1.0 - x)),
        _ => None,
    }
}

fn is_ceiling_slope(attr: u8) -> bool {
    matches!(attr, 0x50..=0x53 | 0x5a | 0x5b | 0x70..=0x73 | 0x7a | 0x7b)
}

/// Downward ray from the entity feet. Returns ground surface Y in world pixels.
fn raycast_ground_y(stage: &Stage, world_x: f32, feet_y: f32, max_dist: f32) -> Option<f32> {
    let tile = stage.map.tile_size.as_float().max(1.0);
    let half = tile * 0.5;
    let tx = ((world_x + half) / tile).floor() as i32;
    let start_ty = ((feet_y + half) / tile).floor() as i32 - 1;
    let end_ty = ((feet_y + max_dist + half) / tile).floor() as i32 + 1;
    let tile_left = tx as f32 * tile - half;
    let lx = ((world_x - tile_left) / tile).clamp(0.0, 1.0);

    let mut best: Option<f32> = None;
    for ty in start_ty..=end_ty {
        let attr = tile_attr_xy(stage, tx, ty);
        let top = ty as f32 * tile - half;
        let surface = if is_full_ground(attr) || is_platform_ground(attr) || is_ceiling_slope(attr) {
            Some(top)
        } else if let Some(local_y) = floor_slope_surface_local_y(attr, lx) {
            Some(top + local_y * tile)
        } else {
            None
        };
        if let Some(sy) = surface {
            // Accept a surface at the feet (standing) or below, within range.
            if sy >= feet_y - 3.0 && sy <= feet_y + max_dist {
                best = Some(match best {
                    Some(prev) if prev <= sy => prev,
                    _ => sy,
                });
            }
        }
    }
    best
}

fn grounded_contact_shadow(
    stage: &Stage,
    frame_x: f32,
    frame_y: f32,
    cw: f32,
    ch: f32,
    world_x: f32,
    feet_y: f32,
    base_radius_px: f32,
    base_strength: f32,
) -> Option<[f32; 4]> {
    let ground_y = raycast_ground_y(stage, world_x, feet_y, 96.0)?;
    let dz = (ground_y - feet_y).max(0.0);
    if dz > 84.0 {
        return None;
    }
    let t = (dz / 88.0).clamp(0.0, 1.0);
    let radius_scale = 1.0 + (0.35 - 1.0) * t;
    let fade = (1.0 - (dz / 84.0).clamp(0.0, 1.0)).powf(1.3);
    let screen_x = world_x - frame_x;
    let screen_y = ground_y - frame_y;
    Some([
        (screen_x / cw).clamp(0.0, 1.0),
        (1.0 - screen_y / ch).clamp(0.0, 1.0),
        ((base_radius_px * radius_scale) / ch).clamp(0.006, 0.10),
        (base_strength * fade).clamp(0.0, 1.0),
    ])
}

/// Collect live screen-space HD-2D frame parameters (stage biome preset, player UV, dynamic lights).
pub fn collect_frame_params(
    state: &SharedGameState,
    stage_id: usize,
    stage: &Stage,
    frame: &Frame,
    player1: &Player,
    npc_list: &NPCList,
    npc_token: &NPCAccessToken,
    bullet_manager: &BulletManager,
    time_sec: f32,
) -> Hd2dFrameParams {
    if !state.is_hd2d_active() {
        return Hd2dFrameParams::default();
    }

    let config = db();
    let preset = config.preset_for_stage(stage_id).clone();

    let cw = state.canvas_size.0.max(1.0);
    let ch = state.canvas_size.1.max(1.0);

    let px = interpolate_fix9_scale(player1.prev_x - frame.prev_x, player1.x - frame.x, state.frame_time);
    let py = interpolate_fix9_scale(player1.prev_y - frame.prev_y, player1.y - frame.y, state.frame_time);

    let player_uv = [
        (px / cw).clamp(0.05, 0.95),
        (1.0 - py / ch).clamp(0.08, 0.92),
    ];

    // Exact playable stage bounds in GL UV space (matches GameScene::draw_black_bars)
    let (fx, fy) = frame.xy_interpolated(state.frame_time);
    let tile_f = stage.map.tile_size.as_float();
    let half_block = tile_f * 0.5;
    let level_w = (stage.map.width as f32) * tile_f;
    let level_h = (stage.map.height as f32) * tile_f;
    let left_px = -fx - half_block;
    let right_px = left_px + level_w;
    let top_px = -fy - half_block;
    let bottom_px = top_px + level_h;

    let stage_left_uv = (left_px / cw).clamp(0.0, 0.49);
    let stage_right_uv = (right_px / cw).clamp(0.51, 1.0);
    // In GL UV: y=1 is top of screen, y=0 is bottom of screen
    let stage_top_uv = (1.0 - top_px / ch).clamp(0.51, 1.0);
    let stage_bottom_uv = (1.0 - bottom_px / ch).clamp(0.0, 0.49);
    let stage_uv_rect = [stage_left_uv, stage_bottom_uv, stage_right_uv, stage_top_uv];

    let frame_rgb = stage_frame_matte(stage_id);

    // Grounded contact shadows: raycast down to the floor so a jump leaves the shadow on the ground.
    let (frame_x, frame_y) = (fx, fy);
    let mut shadows: Vec<[f32; 4]> = Vec::with_capacity(HD2D_MAX_SHADOWS);
    if player1.cond.alive() && !player1.cond.hidden() {
        let world_x = player1.x as f32 / 512.0;
        let feet_y = (player1.y + player1.hit_bounds.bottom as i32) as f32 / 512.0;
        if let Some(sh) = grounded_contact_shadow(
            stage, frame_x, frame_y, cw, ch, world_x, feet_y, 11.0, 0.46,
        ) {
            shadows.push(sh);
        }
    }
    for npc_cell in npc_list.iter() {
        if shadows.len() >= HD2D_MAX_SHADOWS {
            break;
        }
        let npc = npc_cell.borrow(npc_token);
        if !npc.cond.alive() || npc.cond.hidden() {
            continue;
        }
        // Skip tiny pickups/projectiles; focus on grounded character-sized NPCs
        let h_px = (npc.display_bounds.bottom as f32) / 512.0;
        if h_px < 6.0 || h_px > 48.0 {
            continue;
        }
        let nx = interpolate_fix9_scale(npc.prev_x - frame.prev_x, npc.x - frame.x, state.frame_time);
        let ny = interpolate_fix9_scale(npc.prev_y - frame.prev_y, npc.y - frame.y, state.frame_time);
        if nx < -16.0 || nx > cw + 16.0 || ny < -16.0 || ny > ch + 16.0 {
            continue;
        }
        let rad = ((npc.display_bounds.left.max(npc.display_bounds.right) as f32) / 512.0)
            .clamp(8.0, 22.0);
        let world_x = npc.x as f32 / 512.0;
        let feet_y = (npc.y + npc.display_bounds.bottom as i32) as f32 / 512.0;
        if let Some(sh) = grounded_contact_shadow(
            stage, frame_x, frame_y, cw, ch, world_x, feet_y, rad, 0.38,
        ) {
            shadows.push(sh);
        }
    }

    let mut lights: Vec<Hd2dPointLight> = Vec::with_capacity(HD2D_MAX_LIGHTS + 8);

    // 1. Player follow light (always highest priority when player is visible)
    if player1.cond.alive() && !player1.cond.hidden() {
        let pf = &config.player_follow_light;
        lights.push(Hd2dPointLight {
            uv: [px / cw, 1.0 - py / ch],
            radius_uv_y: (pf.radius_px * 0.68) / ch,
            color: pf.color_rgb,
            intensity: {
                let deep = matches!(preset.particle_type.as_str(), "dust_cool" | "spore_cyan" | "mist_droplet" | "ember_red");
                if deep { 0.14 } else { 0.09 }
            },
            priority: 1000.0,
        });
    }

    // Helper to push a world-space light if it intersects the visible canvas
    let mut push_world_light = |wx_prev: i32,
                                wy_prev: i32,
                                wx: i32,
                                wy: i32,
                                color: [f32; 3],
                                radius_px: f32,
                                intensity: f32,
                                base_prio: f32| {
        let sx = interpolate_fix9_scale(wx_prev - frame.prev_x, wx - frame.x, state.frame_time);
        let sy = interpolate_fix9_scale(wy_prev - frame.prev_y, wy - frame.y, state.frame_time);
        if sx < -radius_px || sx > cw + radius_px || sy < -radius_px || sy > ch + radius_px {
            return;
        }
        let dx = sx - px;
        let dy = sy - py;
        let dist_penalty = (dx * dx + dy * dy).sqrt() / (cw + ch);
        lights.push(Hd2dPointLight {
            uv: [sx / cw, 1.0 - sy / ch],
            radius_uv_y: radius_px / ch,
            color,
            intensity,
            priority: base_prio + intensity * 2.0 - dist_penalty,
        });
    };

    // 2. Visible NPC light emitters (with smooth sine flicker)
    for npc_cell in npc_list.iter() {
        let npc = npc_cell.borrow(npc_token);
        if !npc.cond.alive() || npc.cond.hidden() {
            continue;
        }
        if let Some(spec) = config.npc_lights.get(&npc.npc_type) {
            let phase = (npc.id as f32) * 1.73205;
            let flicker = if spec.flicker_amp > 0.0 && spec.flicker_hz > 0.0 {
                1.0 + (time_sec * std::f32::consts::TAU * spec.flicker_hz + phase).sin() * spec.flicker_amp
            } else {
                1.0
            };
            push_world_light(
                npc.prev_x,
                npc.prev_y,
                npc.x,
                npc.y,
                spec.color_rgb,
                spec.radius_px,
                (spec.intensity * flicker).max(0.05),
                20.0,
            );
        }
    }

    // 3. Active weapon bullets
    for bullet in &bullet_manager.bullets {
        if !bullet.cond.alive() {
            continue;
        }
        if let Some(wname) = weapon_name_for_bullet(bullet.btype) {
            if let Some(spec) = config.bullet_lights.get(wname) {
                push_world_light(
                    bullet.prev_x,
                    bullet.prev_y,
                    bullet.x,
                    bullet.y,
                    spec.color_rgb,
                    spec.radius_px,
                    spec.intensity,
                    15.0,
                );
            }
        }
    }

    // 4. Active carets (muzzle flash, explosions, dissipations)
    for caret in &state.carets {
        if !caret.cond.alive() {
            continue;
        }
        if let Some(cname) = caret_name(caret.ctype) {
            if let Some(spec) = config.caret_lights.get(cname) {
                push_world_light(
                    caret.prev_x,
                    caret.prev_y,
                    caret.x,
                    caret.y,
                    spec.color_rgb,
                    spec.radius_px,
                    spec.intensity,
                    18.0,
                );
            }
        }
    }

    // Sort descending by priority and cap cleanly to HD2D_MAX_LIGHTS
    if lights.len() > HD2D_MAX_LIGHTS {
        lights.sort_by(|a, b| b.priority.partial_cmp(&a.priority).unwrap_or(std::cmp::Ordering::Equal));
        lights.truncate(HD2D_MAX_LIGHTS);
    }

    Hd2dFrameParams {
        active: true,
        quality: state.settings.hd2d_quality,
        time_sec,
        preset,
        player_uv,
        stage_uv_rect,
        frame_rgb,
        shadows,
        lights,
    }
}

/// Deterministic hash in [0, 1)
#[inline]
fn hash01(seed: u32) -> f32 {
    let mut x = seed.wrapping_mul(747796405).wrapping_add(2891336453);
    x = ((x >> ((x >> 28).wrapping_add(4))) ^ x).wrapping_mul(277803737);
    x = (x >> 22) ^ x;
    (x as f32) / (u32::MAX as f32)
}

/// Draw subtle biome-driven ambient environmental particles in scene space (before post-processing)
/// so bright embers/fireflies/gold dust naturally pick up Warm Bloom and Tilt-Shift DOF.
pub fn draw_ambient_particles(
    state: &SharedGameState,
    ctx: &mut Context,
    stage_id: usize,
    frame: &Frame,
    time_sec: f32,
) -> GameResult {
    if !state.is_hd2d_active() {
        return Ok(());
    }

    let preset = db().preset_for_stage(stage_id);
    if preset.particle_count == 0 {
        return Ok(());
    }

    let count = match state.settings.hd2d_quality {
        Hd2dQuality::High => preset.particle_count.min(48),
        Hd2dQuality::Medium => (preset.particle_count / 2).clamp(6, 24),
        Hd2dQuality::Off => return Ok(()),
    };

    let cw = state.canvas_size.0.max(1.0);
    let ch = state.canvas_size.1.max(1.0);
    let scale = state.scale.max(1.0);
    let cam_x = (frame.x as f32) / 512.0;
    let cam_y = (frame.y as f32) / 512.0;

    let ptype = preset.particle_type.as_str();
    let is_emissive = matches!(
        ptype,
        "ember_red" | "gold_dust" | "pollen_warm" | "spore_cyan" | "spore_green"
    );

    graphics::set_blend_mode(
        ctx,
        if is_emissive { BlendMode::Add } else { BlendMode::Alpha },
    )?;

    for i in 0..count {
        let base_seed = (stage_id as u32).wrapping_mul(1009).wrapping_add((i as u32).wrapping_mul(97));
        let rx = hash01(base_seed + 1);
        let ry = hash01(base_seed + 2);
        let r_speed = 0.55 + hash01(base_seed + 3) * 0.90;
        let r_phase = hash01(base_seed + 4) * std::f32::consts::TAU;
        let parallax = 0.35 + hash01(base_seed + 5) * 0.50;

        let (vx, vy, size_px, base_alpha) = match ptype {
            "ember_red" => (6.0 * r_speed, -18.0 * r_speed, 1.5, 0.85),
            "gold_dust" | "pollen_warm" => (4.5 * r_speed, -6.0 * r_speed, 1.5, 0.72),
            "spore_cyan" | "spore_green" => (3.5 * r_speed, -4.0 * r_speed, 1.5, 0.76),
            "sand_mote" => (22.0 * r_speed, 5.0 * r_speed, 1.2, 0.45),
            "mist_droplet" => (3.0 * r_speed, 14.0 * r_speed, 1.2, 0.42),
            "cloud_wisp" => (10.0 * r_speed, 1.5 * r_speed, 2.2, 0.32),
            _ => (3.0 * r_speed, 4.5 * r_speed, 1.2, 0.48), // dust_cool / dust_warm
        };

        let wobble_x = (time_sec * 1.1 * r_speed + r_phase).sin() * 6.0;
        let wobble_y = (time_sec * 0.8 * r_speed + r_phase * 1.3).cos() * 4.0;

        let x = (rx * cw + time_sec * vx + wobble_x - cam_x * parallax).rem_euclid(cw);
        let y = (ry * ch + time_sec * vy + wobble_y - cam_y * parallax).rem_euclid(ch);

        let pulse = 0.55 + 0.45 * (time_sec * (1.5 + r_speed) + r_phase).sin();
        let alpha = (base_alpha * pulse).clamp(0.08, 0.95);

        let sz = (size_px * scale).round().max(2.0) as isize;
        let rect = Rect::new_size((x * scale) as isize, (y * scale) as isize, sz, sz);
        let color = Color::new(
            preset.particle_rgb[0],
            preset.particle_rgb[1],
            preset.particle_rgb[2],
            alpha,
        );
        graphics::draw_rect(ctx, rect, color)?;
    }

    graphics::set_blend_mode(ctx, BlendMode::Alpha)?;
    let _ = Alignment::Left; // keep import clean if needed
    Ok(())
}


/// Visible architectural tiles that should cast a directional shadow onto the background.
fn is_architectural_tile(attr: u8) -> bool {
    matches!(
        attr,
        0x41 | 0x42 | 0x43 | 0x44 | 0x46 | 0x4a
            | 0x50..=0x57
            | 0x5a..=0x5d
            | 0x61 | 0x62
            | 0x70..=0x77
            | 0x7a..=0x7d
    )
}

/// Slope silhouette in tile-local coordinates (x right, y down, 0..1).
/// Returns None for full rectangular blocks.
fn slope_polygon(attr: u8) -> Option<&'static [(f32, f32)]> {
    // Ceiling slopes: solid above the diagonal.
    const CEIL_UL_45: &[(f32, f32)] = &[(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)];
    const CEIL_UR_45: &[(f32, f32)] = &[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)];
    const CEIL_UL_HIGH: &[(f32, f32)] = &[(0.0, 0.0), (1.0, 0.0), (1.0, 0.5), (0.0, 1.0)];
    const CEIL_UL_LOW: &[(f32, f32)] = &[(0.0, 0.0), (1.0, 0.0), (1.0, 0.5)];
    const CEIL_UR_LOW: &[(f32, f32)] = &[(0.0, 0.0), (1.0, 0.0), (0.0, 0.5)];
    const CEIL_UR_HIGH: &[(f32, f32)] = &[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 0.5)];

    // Floor slopes: solid below the diagonal.
    const FLOOR_LL_45: &[(f32, f32)] = &[(0.0, 0.0), (0.0, 1.0), (1.0, 1.0)];
    const FLOOR_LR_45: &[(f32, f32)] = &[(1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
    const FLOOR_LL_HIGH: &[(f32, f32)] = &[(0.0, 0.0), (0.0, 1.0), (1.0, 1.0), (1.0, 0.5)];
    const FLOOR_LL_LOW: &[(f32, f32)] = &[(0.0, 0.5), (0.0, 1.0), (1.0, 1.0)];
    const FLOOR_LR_LOW: &[(f32, f32)] = &[(1.0, 0.5), (1.0, 1.0), (0.0, 1.0)];
    const FLOOR_LR_HIGH: &[(f32, f32)] = &[(1.0, 0.0), (1.0, 1.0), (0.0, 1.0), (0.0, 0.5)];

    match attr {
        0x5a | 0x7a => Some(CEIL_UL_45),
        0x5b | 0x7b => Some(CEIL_UR_45),
        0x50 | 0x70 => Some(CEIL_UL_HIGH),
        0x51 | 0x71 => Some(CEIL_UL_LOW),
        0x52 | 0x72 => Some(CEIL_UR_LOW),
        0x53 | 0x73 => Some(CEIL_UR_HIGH),
        0x5c | 0x7c => Some(FLOOR_LL_45),
        0x5d | 0x7d => Some(FLOOR_LR_45),
        0x54 | 0x74 => Some(FLOOR_LL_HIGH),
        0x55 | 0x75 => Some(FLOOR_LL_LOW),
        0x56 | 0x76 => Some(FLOOR_LR_LOW),
        0x57 | 0x77 => Some(FLOOR_LR_HIGH),
        _ => None,
    }
}


fn push_tri(verts: &mut Vec<crate::framework::backend::VertexData>, a: (f32, f32), b: (f32, f32), c: (f32, f32)) {
    let color = (255, 255, 255, 255);
    for position in [a, b, c] {
        verts.push(crate::framework::backend::VertexData { position, uv: (0.0, 0.0), color });
    }
}

fn push_poly(verts: &mut Vec<crate::framework::backend::VertexData>, pts: &[(f32, f32)]) {
    if pts.len() < 3 {
        return;
    }
    for i in 1..pts.len() - 1 {
        push_tri(verts, pts[0], pts[i], pts[i + 1]);
    }
}

/// Draw background/foreground separation scrim plus directional cast shadows
/// from every visible architectural map block onto the background.
pub fn draw_depth_and_cast_shadows(
    state: &SharedGameState,
    ctx: &mut Context,
    stage_id: usize,
    stage: &crate::game::stage::Stage,
    frame: &Frame,
) -> GameResult {
    if !state.is_hd2d_active() {
        return Ok(());
    }

    let quality = state.settings.hd2d_quality;
    let scale = state.scale.max(1.0);
    let cw = state.canvas_size.0.max(1.0);
    let ch = state.canvas_size.1.max(1.0);

    let scrim_a = match quality {
        Hd2dQuality::High => 0.34,
        Hd2dQuality::Medium => 0.24,
        Hd2dQuality::Off => 0.0,
    };
    let preset = db().preset_for_stage(stage_id);
    graphics::set_blend_mode(ctx, BlendMode::Alpha)?;
    let scrim = Color::new(0.09, 0.13, 0.20, scrim_a);
    graphics::draw_rect(
        ctx,
        Rect::new(0, 0, (cw * scale) as isize, (ch * scale) as isize),
        scrim,
    )?;

    let steps: &[(f32, f32, f32)] = match quality {
        Hd2dQuality::High => &[(2.0, 3.0, 0.46), (5.0, 7.0, 0.26), (9.0, 12.0, 0.12)],
        Hd2dQuality::Medium => &[(2.0, 3.0, 0.36), (5.0, 7.0, 0.18)],
        Hd2dQuality::Off => &[],
    };
    if steps.is_empty() {
        return Ok(());
    }

    let tile = stage.map.tile_size.as_float();
    let tile_scale = (tile / 16.0).max(0.5);
    let (frame_x, frame_y) = frame.xy_interpolated(state.frame_time);
    let half = tile * 0.5;
    let map_w = stage.map.width as usize;
    let map_h = stage.map.height as usize;

    let start_x = ((frame_x / tile) as i32 - 2).max(0) as usize;
    let start_y = ((frame_y / tile) as i32 - 2).max(0) as usize;
    let end_x = (((frame_x + cw) / tile) as i32 + 3).clamp(0, map_w as i32) as usize;
    let end_y = (((frame_y + ch) / tile) as i32 + 3).clamp(0, map_h as i32) as usize;

    thread_local! {
        static SHADOW_VERTS: std::cell::RefCell<Vec<crate::framework::backend::VertexData>> =
            std::cell::RefCell::new(Vec::with_capacity(2048));
    }

    SHADOW_VERTS.with(|cell| {
        let mut verts = cell.borrow_mut();
        verts.clear();

        for ty in start_y..end_y {
            for tx in start_x..end_x {
                let idx = ty * map_w + tx;
                let tile_id = match stage.map.tiles.get(idx) {
                    Some(t) => *t,
                    None => continue,
                };
                let attr = stage.map.attrib[tile_id as usize];
                if !is_architectural_tile(attr) {
                    continue;
                }
                let sx = (tx as f32 * tile - half - frame_x) * scale;
                let sy = (ty as f32 * tile - half - frame_y) * scale;
                let ts = tile * scale;
                if let Some(poly) = slope_polygon(attr) {
                    let pts: Vec<(f32, f32)> = poly.iter().map(|(px, py)| (sx + px * ts, sy + py * ts)).collect();
                    push_poly(&mut verts, &pts);
                } else {
                    let p0 = (sx, sy);
                    let p1 = (sx + ts, sy);
                    let p2 = (sx + ts, sy + ts);
                    let p3 = (sx, sy + ts);
                    push_tri(&mut verts, p0, p1, p2);
                    push_tri(&mut verts, p0, p2, p3);
                }
            }
        }

        let offsets: Vec<(f32, f32, f32)> = steps
            .iter()
            .map(|&(ox, oy, a)| (ox * tile_scale * scale, oy * tile_scale * scale, a))
            .collect();
        graphics::draw_cast_shadow_mask(ctx, &verts, &offsets, (8, 13, 28))
    })
}


fn attr_at(stage: &crate::game::stage::Stage, x: i32, y: i32) -> u8 {
    if x < 0 || y < 0 || x >= stage.map.width as i32 || y >= stage.map.height as i32 {
        return 0;
    }
    let idx = y as usize * stage.map.width as usize + x as usize;
    match stage.map.tiles.get(idx) {
        Some(t) => stage.map.attrib[*t as usize],
        None => 0,
    }
}

fn push_quad(
    verts: &mut Vec<crate::framework::backend::VertexData>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    color: (u8, u8, u8, u8),
) {
    let pts = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
    for idx in [0usize, 1, 2, 0, 2, 3] {
        verts.push(crate::framework::backend::VertexData {
            position: pts[idx],
            uv: (0.0, 0.0),
            color,
        });
    }
}

/// One batched draw of 1px warm top rims and subtle underside bevels on exposed solid edges.
pub fn draw_block_rim_highlights(
    state: &SharedGameState,
    ctx: &mut Context,
    stage: &crate::game::stage::Stage,
    frame: &Frame,
) -> GameResult {
    if !state.is_hd2d_active() {
        return Ok(());
    }
    let high = state.settings.hd2d_quality == Hd2dQuality::High;
    let rim_a = if high { 0.24 } else { 0.16 };
    let rim = (255, 245, 219, (rim_a * 255.0) as u8);
    let under = (10, 15, 31, (0.28 * 255.0) as u8);

    let scale = state.scale.max(1.0);
    let cw = state.canvas_size.0.max(1.0);
    let ch = state.canvas_size.1.max(1.0);
    let tile = stage.map.tile_size.as_float();
    let (frame_x, frame_y) = frame.xy_interpolated(state.frame_time);
    let half = tile * 0.5;
    let map_w = stage.map.width as i32;
    let map_h = stage.map.height as i32;
    let px = (scale).max(1.0); // 1 game pixel in canvas pixels
    let _ = px;

    let start_x = ((frame_x / tile) as i32 - 1).max(0);
    let start_y = ((frame_y / tile) as i32 - 1).max(0);
    let end_x = (((frame_x + cw) / tile) as i32 + 2).clamp(0, map_w);
    let end_y = (((frame_y + ch) / tile) as i32 + 2).clamp(0, map_h);

    thread_local! {
        static RIM_VERTS: std::cell::RefCell<Vec<crate::framework::backend::VertexData>> =
            std::cell::RefCell::new(Vec::with_capacity(2048));
    }

    RIM_VERTS.with(|cell| -> GameResult {
        let mut verts = cell.borrow_mut();
        verts.clear();
        let one = scale; // 1 logical game pixel

        for ty in start_y..end_y {
            for tx in start_x..end_x {
                let attr = attr_at(stage, tx, ty);
                if !is_architectural_tile(attr) {
                    continue;
                }
                let sx = (tx as f32 * tile - half - frame_x) * scale;
                let sy = (ty as f32 * tile - half - frame_y) * scale;
                let ts = tile * scale;
                let above_solid = is_architectural_tile(attr_at(stage, tx, ty - 1));
                let below_solid = is_architectural_tile(attr_at(stage, tx, ty + 1));

                if let Some(poly) = slope_polygon(attr) {
                    // Highlight the upper silhouette edge of slope tiles when exposed above.
                    if !above_solid {
                        // Use the top-most edge of the slope polygon.
                        let mut best = poly[0];
                        for p in poly.iter() {
                            if p.1 < best.1 {
                                best = *p;
                            }
                        }
                        let _ = best;
                        // Draw short segments between consecutive polygon vertices that form the upper boundary.
                        for i in 0..poly.len() {
                            let a = poly[i];
                            let b = poly[(i + 1) % poly.len()];
                            let upper = a.1 <= 0.55 && b.1 <= 0.55;
                            if !upper {
                                continue;
                            }
                            let ax = sx + a.0 * ts;
                            let ay = sy + a.1 * ts;
                            let bx = sx + b.0 * ts;
                            let by = sy + b.1 * ts;
                            // Thin quad along the segment, offset slightly downward into the tile.
                            let dx = bx - ax;
                            let dy = by - ay;
                            let len = (dx * dx + dy * dy).sqrt().max(0.001);
                            let nx = -dy / len * one;
                            let ny = dx / len * one;
                            let (nx, ny) = if ny < 0.0 { (-nx, -ny) } else { (nx, ny) };
                            let color = rim;
                            let p0 = (ax, ay);
                            let p1 = (bx, by);
                            let p2 = (bx + nx, by + ny);
                            let p3 = (ax + nx, ay + ny);
                            for idx in [p0, p1, p2, p0, p2, p3] {
                                verts.push(crate::framework::backend::VertexData {
                                    position: idx,
                                    uv: (0.0, 0.0),
                                    color,
                                });
                            }
                        }
                    }
                } else if !above_solid {
                    push_quad(&mut verts, sx, sy, sx + ts, sy + one, rim);
                }

                if !below_solid && slope_polygon(attr).is_none() {
                    push_quad(&mut verts, sx, sy + ts - one, sx + ts, sy + ts, under);
                }
            }
        }

        if verts.is_empty() {
            return Ok(());
        }
        graphics::set_blend_mode(ctx, BlendMode::Alpha)?;
        graphics::draw_triangles(ctx, &verts, None, crate::framework::backend::BackendShader::Fill)
    })
}
