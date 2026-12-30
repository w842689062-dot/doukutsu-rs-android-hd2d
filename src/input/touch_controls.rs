use std::cell::Cell;
use std::time::Instant;

use crate::common::Rect;
use crate::engine_constants::EngineConstants;
use crate::framework::backend::{BackendShader, VertexData};
use crate::framework::context::Context;
use crate::framework::error::GameResult;
use crate::framework::graphics::{self, BlendMode};
use crate::graphics::texture_set::TextureSet;
use crate::input::touch_layout::{self, CircleButton, TouchElementId};

#[derive(Copy, Clone, PartialEq, Eq)]
pub enum TouchControlType {
    None,
    Dialog,
    Controls,
}

/// Overlay UI currently covering gameplay.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum TouchOverlay {
    None,
    /// Teleporter, map, or pause menu: gameplay touch buttons are fully disabled.
    Modal,
    /// Inventory: disabled unless an item script is running a dialog.
    Inventory { dialog: bool },
}

impl TouchOverlay {
    /// Restrict the touch mode so gameplay buttons can never be live under an overlay.
    pub fn restrict(self, current: TouchControlType) -> TouchControlType {
        match self {
            TouchOverlay::None => current,
            TouchOverlay::Modal => TouchControlType::None,
            TouchOverlay::Inventory { dialog } => {
                if dialog && current == TouchControlType::Dialog {
                    TouchControlType::Dialog
                } else {
                    TouchControlType::None
                }
            }
        }
    }
}

/// Logical pixel upward drag distance from Shoot press to lock autofire.
pub const AUTOFIRE_LOCK_THRESHOLD: f32 = 24.0;

/// Hit box of the top-right X close button shared by the teleporter and inventory.
pub fn close_button_bounds(canvas_width: f32, off_top: f32, off_right: f32) -> Rect {
    Rect::new_size(canvas_width as isize - 34 - off_right as isize, 8 + off_top as isize, 26, 26)
}

#[derive(Copy, Clone, Debug)]
pub struct TouchPoint {
    pub id: u64,
    pub touch_id: u64,
    pub position: (f64, f64),
    pub first_position: (f64, f64),
    pub last_position: (f64, f64),
}

impl TouchPoint {
    pub fn is_in(&self, bounds: Rect) -> bool {
        (self.position.0 as isize) > bounds.left
            && (self.position.0 as isize) < bounds.right
            && (self.position.1 as isize) > bounds.top
            && (self.position.1 as isize) < bounds.bottom
    }
}

/// Platform-agnostic touch event delivered by backends.
#[derive(Copy, Clone, Debug)]
pub enum TouchEvent {
    Down { id: u64, x: f64, y: f64 },
    Move { id: u64, x: f64, y: f64 },
    Up { id: u64 },
}

pub struct TouchControls {
    pub control_type: TouchControlType,
    pub points: Vec<TouchPoint>,
    pub interact_icon: bool,
    pub touch_id_counter: u64,
    pub clicks: Vec<TouchPoint>,
    /// touch_ids owned by an overlay UI; they cannot press gameplay buttons until lifted.
    ui_owned: Vec<u64>,
    /// touch_ids carried over from a dialog; they cannot press Pause/Inventory/Map until lifted.
    dialog_owned: Vec<u64>,
    /// Bitmask of pressed action buttons, written by the touch controller.
    pub pressed_visual: u16,
    /// 0 none, 1 L, 2 R, 3 U, 4 D, 5 UL, 6 UR, 7 DL, 8 DR.
    pub dpad_visual: u8,
    last_activity: Instant,
    fade: f32,
    last_draw: Instant,
    /// Monotonic frame counter incremented at the end of each UI tick.
    pub ui_frame: u64,
    /// Mirrors settings.touch_autofire_lock so draw() knows whether to show the slide-up lock guide.
    pub autofire_lock_enabled: bool,
    /// True while swipe-up autofire lock is actively engaged.
    pub autofire_locked: bool,
    /// 0..1 progress of the upward drag from Shoot toward the lock badge.
    pub autofire_lock_progress: f32,
    /// Smoothed press amount for D-pad arms: left, right, up, down. 0 idle, 1 fully pressed.
    dpad_press: Cell<[f32; 4]>,
    dpad_anim_at: Cell<Instant>,
    /// Smoothed press amount for square buttons:
    /// jump, shoot, prev, next, inventory, map, pause, fast-forward.
    button_press: Cell<[f32; 8]>,
    button_anim_at: Cell<Instant>,
}

impl TouchControls {
    pub fn new() -> TouchControls {
        TouchControls {
            control_type: TouchControlType::None,
            points: Vec::with_capacity(8),
            interact_icon: false,
            touch_id_counter: 0,
            clicks: Vec::with_capacity(8),
            ui_owned: Vec::with_capacity(8),
            dialog_owned: Vec::with_capacity(8),
            pressed_visual: 0,
            dpad_visual: 0,
            last_activity: Instant::now(),
            fade: 0.0,
            last_draw: Instant::now(),
            ui_frame: 0,
            autofire_lock_enabled: true,
            autofire_locked: false,
            autofire_lock_progress: 0.0,
            dpad_press: Cell::new([0.0; 4]),
            dpad_anim_at: Cell::new(Instant::now()),
            button_press: Cell::new([0.0; 8]),
            button_anim_at: Cell::new(Instant::now()),
        }
    }

    pub fn note_activity(&mut self) {
        self.last_activity = Instant::now();
    }

    pub fn clear_touches(&mut self) {
        self.points.clear();
        self.clicks.clear();
        self.ui_owned.clear();
        self.dialog_owned.clear();
        self.pressed_visual = 0;
        self.dpad_visual = 0;
        self.autofire_locked = false;
        self.autofire_lock_progress = 0.0;
    }

    pub fn find_point_in(&self, bounds: Rect) -> Option<TouchPoint> {
        self.points
            .iter()
            .find(|p| p.is_in(bounds))
            .map(|p| *p)
    }

    pub fn point_in(&self, bounds: Rect) -> Option<u64> {
        self.find_point_in(bounds).map(|p| p.touch_id)
    }

    /// Apply a platform-agnostic touch event, updating points/clicks bookkeeping.
    pub fn apply_event(&mut self, ev: TouchEvent) {
        self.note_activity();
        match ev {
            TouchEvent::Down { id, x, y } | TouchEvent::Move { id, x, y } => {
                if let Some(point) = self.points.iter_mut().find(|p| p.id == id) {
                    point.last_position = point.position;
                    point.position = (x, y);
                } else {
                    self.touch_id_counter = self.touch_id_counter.wrapping_add(1);
                    let point = TouchPoint {
                        id,
                        touch_id: self.touch_id_counter,
                        position: (x, y),
                        first_position: (x, y),
                        last_position: (x, y),
                    };
                    self.points.push(point);
                    self.clicks.push(point);
                }
            }
            TouchEvent::Up { id } => {
                // Keep unconsumed clicks so a Down+Up inside the same poll still
                // reaches overlay UI (teleporter/inventory X, menu rows, etc.).
                if let Some(pt) = self.points.iter().find(|p| p.id == id) {
                    if let Some(click) = self.clicks.iter_mut().find(|c| c.id == id) {
                        click.position = pt.position;
                        click.last_position = pt.last_position;
                    }
                }
                self.points.retain(|p| p.id != id);
                let points = &self.points;
                self.ui_owned.retain(|t| points.iter().any(|p| p.touch_id == *t));
                self.dialog_owned.retain(|t| points.iter().any(|p| p.touch_id == *t));
            }
        }
    }

    /// Drop one-frame click edges after UI has ticked. Keeps ui_owned for fingers
    /// that are still down so overlay close taps cannot fall through to Pause.
    pub fn end_frame_touch_ui(&mut self) {
        self.ui_frame = self.ui_frame.wrapping_add(1);
        self.clicks.clear();
        self.ui_owned.retain(|t| self.points.iter().any(|p| p.touch_id == *t));
        self.dialog_owned.retain(|t| self.points.iter().any(|p| p.touch_id == *t));
    }

    pub fn consume_click_in(&mut self, bounds: Rect) -> bool {
        self.clicks.retain(|p| p.touch_id != 0);

        if let Some(point) = self.clicks.iter_mut().find(|p| p.is_in(bounds)) {
            let touch_id = point.touch_id;
            point.touch_id = 0;
            if !self.ui_owned.contains(&touch_id) {
                self.ui_owned.push(touch_id);
            }

            return true;
        }

        false
    }

    /// Mark every finger currently down as owned by overlay UI until it is lifted.
    pub fn claim_touch_id_for_ui(&mut self, touch_id: u64) {
        if touch_id != 0 && !self.ui_owned.contains(&touch_id) {
            self.ui_owned.push(touch_id);
        }
    }

    pub fn claim_touches_for_ui(&mut self) {
        for p in &self.points {
            if !self.ui_owned.contains(&p.touch_id) {
                self.ui_owned.push(p.touch_id);
            }
        }
    }

    pub fn is_ui_owned(&self, touch_id: u64) -> bool {
        self.ui_owned.contains(&touch_id)
    }

    pub fn claim_touches_for_dialog(&mut self) {
        for p in &self.points {
            if !self.dialog_owned.contains(&p.touch_id) {
                self.dialog_owned.push(p.touch_id);
            }
        }
    }

    pub fn is_dialog_owned(&self, touch_id: u64) -> bool {
        self.dialog_owned.contains(&touch_id)
    }

    pub fn draw(
        &mut self,
        layout: &touch_layout::TouchLayout,
        opacity_scale: f32,
        constants: &EngineConstants,
        texture_set: &mut TextureSet,
        ctx: &mut Context,
    ) -> GameResult {
        let now = Instant::now();
        let dt = now.saturating_duration_since(self.last_draw).as_secs_f32().min(0.1);
        self.last_draw = now;

        let idle_for = now.saturating_duration_since(self.last_activity).as_secs_f32();
        let want_inactive = self.points.is_empty() && idle_for >= 4.0;
        let target = if want_inactive { 1.0 } else { 0.0 };
        let duration = if want_inactive { 0.600 } else { 0.120 };
        let step = if duration <= 0.0 { 1.0 } else { (dt / duration).min(1.0) };
        self.fade += (target - self.fade) * step;

        let mag = ctx.viewport.pixel_scale.max(1) as f32;
        let op = opacity_scale.clamp(touch_layout::MIN_OPACITY, touch_layout::MAX_OPACITY);

        graphics::set_blend_mode(ctx, BlendMode::Alpha)?;

        match self.control_type {
            TouchControlType::None => {}
            TouchControlType::Dialog => {
                self.draw_button(
                    ctx,
                    texture_set,
                    constants,
                    layout.fast_forward,
                    self.advance_button_press([false, false, false, false, false, false, false, self.pressed_visual & (1 << 5) != 0])[7],
                    false,
                    false,
                    op,
                    Icon::Sprite(2 * 32, 3 * 32),
                    mag,
                )?;
            }
            TouchControlType::Controls => {
                self.draw_dpad(ctx, texture_set, constants, layout, false, op, mag)?;

                let pressed = self.pressed_visual;
                let shoot_held = pressed & (1 << 7) != 0;
                let anim = self.advance_button_press([
                    pressed & (1 << 6) != 0,
                    shoot_held,
                    pressed & (1 << 9) != 0,
                    pressed & (1 << 8) != 0,
                    pressed & (1 << 5) != 0,
                    pressed & (1 << 4) != 0,
                    pressed & (1 << 10) != 0,
                    false,
                ]);
                self.draw_button(ctx, texture_set, constants, layout.jump, anim[0], false, false, op, Icon::Sprite(3 * 32, 32), mag)?;
                self.draw_button(ctx, texture_set, constants, layout.shoot, anim[1], false, self.autofire_locked, op, Icon::Sprite(3 * 32, 0), mag)?;
                self.draw_autofire_lock_ui(ctx, layout.shoot, shoot_held, op, mag)?;
                self.draw_button(ctx, texture_set, constants, layout.prev_weapon, anim[2], false, false, op, Icon::ChevronLeft, mag)?;
                self.draw_button(ctx, texture_set, constants, layout.next_weapon, anim[3], false, false, op, Icon::ChevronRight, mag)?;
                self.draw_button(ctx, texture_set, constants, layout.inventory, anim[4], false, false, op, Icon::Sprite(0, 3 * 32), mag)?;
                self.draw_button(ctx, texture_set, constants, layout.map, anim[5], false, false, op, Icon::Map, mag)?;
                self.draw_button(ctx, texture_set, constants, layout.pause, anim[6], false, false, op, Icon::Sprite(32, 3 * 32), mag)?;
            }
        }

        Ok(())
    }

    /// Draw all 8 buttons in the interactive touch layout customizer, highlighting the selected element.
    pub fn draw_customizer_preview(
        &self,
        layout: &touch_layout::TouchLayout,
        selected: TouchElementId,
        dragging: Option<TouchElementId>,
        opacity_scale: f32,
        constants: &EngineConstants,
        texture_set: &mut TextureSet,
        ctx: &mut Context,
    ) -> GameResult {
        let mag = ctx.viewport.pixel_scale.max(1) as f32;
        let op = opacity_scale.clamp(touch_layout::MIN_OPACITY, touch_layout::MAX_OPACITY);
        graphics::set_blend_mode(ctx, BlendMode::Alpha)?;

        self.draw_dpad(
            ctx,
            texture_set,
            constants,
            layout,
            selected == TouchElementId::Dpad || dragging == Some(TouchElementId::Dpad),
            op,
            mag,
        )?;
        let anim = self.advance_button_press([
            dragging == Some(TouchElementId::Jump),
            dragging == Some(TouchElementId::Shoot),
            dragging == Some(TouchElementId::PrevWeapon),
            dragging == Some(TouchElementId::NextWeapon),
            dragging == Some(TouchElementId::Inventory),
            dragging == Some(TouchElementId::Map),
            dragging == Some(TouchElementId::Pause),
            false,
        ]);
        self.draw_button(ctx, texture_set, constants, layout.jump, anim[0], selected == TouchElementId::Jump, false, op, Icon::Sprite(3 * 32, 32), mag)?;
        self.draw_button(ctx, texture_set, constants, layout.shoot, anim[1], selected == TouchElementId::Shoot, false, op, Icon::Sprite(3 * 32, 0), mag)?;
        self.draw_button(ctx, texture_set, constants, layout.prev_weapon, anim[2], selected == TouchElementId::PrevWeapon, false, op, Icon::ChevronLeft, mag)?;
        self.draw_button(ctx, texture_set, constants, layout.next_weapon, anim[3], selected == TouchElementId::NextWeapon, false, op, Icon::ChevronRight, mag)?;
        self.draw_button(ctx, texture_set, constants, layout.inventory, anim[4], selected == TouchElementId::Inventory, false, op, Icon::Sprite(0, 3 * 32), mag)?;
        self.draw_button(ctx, texture_set, constants, layout.map, anim[5], selected == TouchElementId::Map, false, op, Icon::Map, mag)?;
        self.draw_button(ctx, texture_set, constants, layout.pause, anim[6], selected == TouchElementId::Pause, false, op, Icon::Sprite(32, 3 * 32), mag)?;

        // Crisp pixel-art corner-bracket selection box around the selected element.
        let sel_btn = layout.button_by_id(selected);
        draw_pixel_selection_box(
            ctx,
            sel_btn.cx,
            sel_btn.cy,
            sel_btn.visual_r + 3.0,
            (0x7A, 0xE5, 0xFF, 245),
            mag,
        )?;

        Ok(())
    }


    fn advance_dpad_press(&self) -> [f32; 4] {
        let now = Instant::now();
        let dt = now.saturating_duration_since(self.dpad_anim_at.get()).as_secs_f32().min(0.1);
        self.dpad_anim_at.set(now);
        let flags = dpad_direction_flags(self.dpad_visual);
        let mut press = self.dpad_press.get();
        for i in 0..4 {
            let target = if flags[i] { 1.0 } else { 0.0 };
            // Press in quickly, release a little slower so the arm visibly springs back.
            let duration = if flags[i] { 0.045 } else { 0.090 };
            press[i] = approach_press(press[i], target, dt, duration);
        }
        self.dpad_press.set(press);
        press
    }

    fn alphas(&self, pressed: bool, opacity_scale: f32) -> (f32, f32, f32) {
        // returns (fill, stroke, icon)
        if pressed {
            // Pressed feedback stays clearly stronger than the resting opacity.
            let boost = (opacity_scale / 0.72).clamp(0.55, 1.25);
            (
                (0.72 * boost).clamp(0.40, 0.92),
                (0.88 * boost).clamp(0.55, 1.00),
                (0.94 * boost).clamp(0.60, 1.00),
            )
        } else {
            let fill = ((0.44 + (0.16 - 0.44) * self.fade) * opacity_scale).clamp(0.08, 0.88);
            let stroke = ((0.76 + (0.28 - 0.76) * self.fade) * opacity_scale).clamp(0.14, 1.00);
            let icon = ((0.84 + (0.34 - 0.84) * self.fade) * opacity_scale).clamp(0.18, 1.00);
            (fill, stroke, icon)
        }
    }

    fn advance_button_press(&self, targets: [bool; 8]) -> [f32; 8] {
        let now = Instant::now();
        let dt = now.saturating_duration_since(self.button_anim_at.get()).as_secs_f32().min(0.1);
        self.button_anim_at.set(now);
        let mut press = self.button_press.get();
        for i in 0..8 {
            let target = if targets[i] { 1.0 } else { 0.0 };
            let duration = if targets[i] { 0.045 } else { 0.090 };
            press[i] = approach_press(press[i], target, dt, duration);
        }
        self.button_press.set(press);
        press
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_button(
        &self,
        ctx: &mut Context,
        texture_set: &mut TextureSet,
        constants: &EngineConstants,
        btn: CircleButton,
        press: f32,
        highlighted: bool,
        locked_rim: bool,
        opacity_scale: f32,
        icon: Icon,
        mag: f32,
    ) -> GameResult {
        let press = press.clamp(0.0, 1.0);
        let (idle_fill_a, idle_stroke_a, idle_icon_a) = self.alphas(false, opacity_scale);
        let (press_fill_a, press_stroke_a, press_icon_a) = self.alphas(true, opacity_scale);
        let fill_a = lerp_f32(idle_fill_a, press_fill_a, press);
        let stroke_a = lerp_f32(idle_stroke_a, press_stroke_a, press);
        let icon_a = lerp_f32(idle_icon_a, press_icon_a, press);

        let u = (btn.visual_r / 8.5).round().max(1.0);
        let half = ((btn.visual_r * 0.94) / u).round().max(4.0) * u;
        let pose = button_press_pose(press, u);
        let base_cx = btn.cx.round();
        let base_cy = btn.cy.round();
        // Cap sinks straight down into the socket.
        let cx = base_cx;
        let cy = base_cy + pose.face_offset;

        let mut verts: Vec<VertexData> = Vec::with_capacity(160);

        // Fixed recessed socket / well underneath the cap.
        let sock_rim = if highlighted {
            (0x7A, 0xE5, 0xFF, (stroke_a * 235.0) as u8)
        } else {
            (0x05, 0x08, 0x10, (stroke_a * 215.0) as u8)
        };
        push_pixel_chamfer_fill(&mut verts, base_cx, base_cy + u * 0.35, half + u * 1.6, u * 1.6, sock_rim, mag);
        let sock_well = (0x0A, 0x0E, 0x19, (fill_a * 238.0).min(245.0) as u8);
        push_pixel_chamfer_fill(&mut verts, base_cx, base_cy + u * 0.2, half + u * 0.7, u, sock_well, mag);
        // Bottom-right socket lip catch-light.
        let lip = (0x2D, 0x39, 0x52, (stroke_a * 115.0) as u8);
        push_rect(&mut verts, base_cx - half, base_cy + half + u * 0.6, base_cx + half + u * 0.8, base_cy + half + u * 1.5, lip, mag);
        push_rect(&mut verts, base_cx + half + u * 0.5, base_cy - half, base_cx + half + u * 1.4, base_cy + half + u * 0.6, lip, mag);

        // Underside thickness collapses flush into the socket as the cap is pressed.
        if pose.skirt > 0.12 {
            let skirt_c = (0x04, 0x07, 0x0E, (stroke_a * 225.0) as u8);
            push_rect(&mut verts, cx - half + u, cy + half, cx + half + pose.skirt * 0.45, cy + half + pose.skirt, skirt_c, mag);
            push_rect(&mut verts, cx + half, cy - half + u, cx + half + pose.skirt * 0.7, cy + half + pose.skirt, skirt_c, mag);
        }

        let rest_rgb: (u8, u8, u8) = (0x22, 0x2B, 0x3D);
        let sink_rgb: (u8, u8, u8) = (0x12, 0x18, 0x26);
        let face = lerp_rgb(rest_rgb, sink_rgb, press);
        let outline = if highlighted {
            (0x7A, 0xE5, 0xFF, (stroke_a * 230.0) as u8)
        } else {
            (0x09, 0x0D, 0x16, (stroke_a * 220.0) as u8)
        };
        push_pixel_chamfer_fill(&mut verts, cx, cy, half + u, u * 1.4, outline, mag);
        push_pixel_chamfer_fill(&mut verts, cx, cy, half, u, (face.0, face.1, face.2, (fill_a * 255.0) as u8), mag);

        let x0 = cx - half;
        let x1 = cx + half;
        let y0 = cy - half;
        let y1 = cy + half;
        // Raised top/left highlight fades as the cap sinks; pressed face gains an inner cavity shadow.
        let raised_a = ((1.0 - press) * stroke_a * 215.0) as u8;
        let raised = (0xD8, 0xD0, 0xBC, raised_a);
        if raised_a > 8 {
            push_rect(&mut verts, x0 + u, y0, x1 - u, y0 + u, raised, mag);
            push_rect(&mut verts, x0, y0 + u, x0 + u, y1 - u, raised, mag);
        }
        let under_a = ((1.0 - press) * stroke_a * 225.0) as u8;
        let underside = (0x0A, 0x0E, 0x18, under_a);
        if under_a > 8 {
            push_rect(&mut verts, x0 + u, y1 - u, x1 - u, y1, underside, mag);
            push_rect(&mut verts, x1 - u, y0 + u, x1, y1 - u, underside, mag);
        }
        let cavity_a = (press * stroke_a * 230.0) as u8;
        if cavity_a > 8 {
            let cavity = (0x07, 0x0A, 0x13, cavity_a);
            push_rect(&mut verts, x0 + u, y0, x1 - u, y0 + u, cavity, mag);
            push_rect(&mut verts, x0, y0 + u, x0 + u, y1 - u, cavity, mag);
            let catch_a = (press * stroke_a * 140.0) as u8;
            let catch = (0x4A, 0x5E, 0x80, catch_a);
            push_rect(&mut verts, x0 + u, y1 - u, x1 - u, y1, catch, mag);
            push_rect(&mut verts, x1 - u, y0 + u, x1, y1 - u, catch, mag);
        }

        if locked_rim {
            let pulse_phase = (self.last_draw.elapsed().as_secs_f32() * 6.0
                + (self.ui_frame as f32) * 0.14)
                .sin()
                * 0.5
                + 0.5;
            let rim_a = (stroke_a * (90.0 + 70.0 * pulse_phase)).min(200.0) as u8;
            let rim_c = (0xFF, 0xD2, 0x6E, rim_a);
            let bx0 = base_cx - half - u * 1.4;
            let bx1 = base_cx + half + u * 1.4;
            let by0 = base_cy - half - u * 1.4;
            let by1 = base_cy + half + u * 1.4;
            push_rect(&mut verts, bx0 + u, by0, bx1 - u, by0 + u, rim_c, mag);
            push_rect(&mut verts, bx0 + u, by1 - u, bx1 - u, by1, rim_c, mag);
            push_rect(&mut verts, bx0, by0 + u, bx0 + u, by1 - u, rim_c, mag);
            push_rect(&mut verts, bx1 - u, by0 + u, bx1, by1 - u, rim_c, mag);
        }

        graphics::draw_triangles(ctx, &verts, None, BackendShader::Fill)?;

        let idle_icon: (u8, u8, u8) = (0xF6, 0xEE, 0xDC);
        let lit_icon: (u8, u8, u8) = (0xFF, 0xEA, 0xB4);
        let icon_rgb = lerp_rgb(idle_icon, lit_icon, press);
        let icon_color = (icon_rgb.0, icon_rgb.1, icon_rgb.2, (icon_a * 255.0) as u8);
        let shadow_color = (0x08, 0x0B, 0x12, (icon_a * 175.0) as u8);
        let icon_size = (half * 1.24).round();
        match icon {
            Icon::Sprite(sx, sy) => {
                let batch = texture_set.get_or_load_batch(ctx, constants, "builtin/touch")?;
                let s = icon_size / 32.0;
                let ix = (cx - icon_size * 0.5).round();
                let iy = (cy - icon_size * 0.5).round();
                batch.add_rect_scaled_tinted(
                    ix + u * 0.5,
                    iy + u * 0.5,
                    shadow_color,
                    s,
                    s,
                    &Rect::new_size(sx, sy, 32, 32),
                );
                batch.add_rect_scaled_tinted(ix, iy, icon_color, s, s, &Rect::new_size(sx, sy, 32, 32));
                batch.draw(ctx)?;
            }
            Icon::ChevronLeft => draw_pixel_chevron(ctx, cx, cy, u, true, icon_color, shadow_color, mag)?,
            Icon::ChevronRight => draw_pixel_chevron(ctx, cx, cy, u, false, icon_color, shadow_color, mag)?,
            Icon::Map => draw_pixel_map_icon(ctx, cx, cy, u, icon_color, shadow_color, mag)?,
        }
        Ok(())
    }

    fn draw_dpad(
        &self,
        ctx: &mut Context,
        texture_set: &mut TextureSet,
        constants: &EngineConstants,
        layout: &touch_layout::TouchLayout,
        highlighted: bool,
        opacity_scale: f32,
        mag: f32,
    ) -> GameResult {
        let btn = layout.dpad;
        let press = self.advance_dpad_press();

        // Crisp retro pixel-art cross (+) D-pad geometry
        let u = (btn.visual_r / 11.0).round().max(1.0);
        let ext = ((btn.visual_r * 0.98) / u).round().max(6.0) * u;
        let arm = ((btn.visual_r * 0.36) / u).round().max(2.0) * u;
        let cx = btn.cx.round();
        let cy = btn.cy.round();

        let pose = dpad_rocker_pose(press, u);
        let (idle_fill_a, idle_stroke_a, idle_icon_a) = self.alphas(false, opacity_scale);
        let (press_fill_a, press_stroke_a, press_icon_a) = self.alphas(true, opacity_scale);
        let fill_a = lerp_f32(idle_fill_a, press_fill_a, pose.any_press);
        let stroke_a = lerp_f32(idle_stroke_a, press_stroke_a, pose.any_press);
        let icon_a = lerp_f32(idle_icon_a, press_icon_a, pose.any_press);

        let mut verts: Vec<VertexData> = Vec::with_capacity(320);

        // 1) Fixed recessed cross-shaped socket underneath the rocker (never a square box).
        //    Non-overlapping 3-rect cross avoids center alpha double-blending.
        let sock_rim_c = if highlighted {
            (0x7A, 0xE5, 0xFF, (stroke_a * 235.0) as u8)
        } else {
            (0x05, 0x08, 0x10, (stroke_a * 215.0) as u8)
        };
        push_cross_non_overlapping(&mut verts, cx, cy, ext + u * 1.5, arm + u * 1.5, sock_rim_c, mag);

        let sock_well_c = (0x0A, 0x0E, 0x19, (fill_a * 238.0).min(245.0) as u8);
        push_cross_non_overlapping(&mut verts, cx, cy, ext + u * 0.5, arm + u * 0.5, sock_well_c, mag);

        // Subtle bottom-right socket lip catch-light so the recessed well reads as carved depth.
        let sock_lip_c = (0x2D, 0x39, 0x52, (stroke_a * 115.0) as u8);
        push_rect(&mut verts, cx - arm - u * 0.5, cy + ext + u * 0.5, cx + arm + u * 0.5, cy + ext + u * 1.5, sock_lip_c, mag);
        push_rect(&mut verts, cx + ext + u * 0.5, cy - arm - u * 0.5, cx + ext + u * 1.5, cy + arm + u * 0.5, sock_lip_c, mag);

        // 2) Per-arm underside skirt / drop shadow inside the socket.
        //    Resting arms sit raised above the socket; pressed arms collapse flush into it;
        //    opposite arms tilt slightly up so their underside skirt grows.
        let skirt_c = (0x04, 0x07, 0x0E, (stroke_a * 225.0) as u8);
        let arm_skirt = |idx: usize| ((1.0 - pose.arm_sink[idx]) * 1.15 + pose.arm_lift[idx] * 0.45) * u;
        let l_sk = arm_skirt(0);
        if l_sk > 0.15 {
            push_rect(&mut verts, cx - ext, cy + arm, cx - arm, cy + arm + l_sk, skirt_c, mag);
        }
        let r_sk = arm_skirt(1);
        if r_sk > 0.15 {
            push_rect(&mut verts, cx + arm, cy + arm, cx + ext + r_sk * 0.5, cy + arm + r_sk, skirt_c, mag);
            push_rect(&mut verts, cx + ext, cy - arm, cx + ext + r_sk * 0.65, cy + arm, skirt_c, mag);
        }
        let u_sk = arm_skirt(2);
        if u_sk > 0.15 {
            push_rect(&mut verts, cx + arm, cy - ext, cx + arm + u_sk * 0.65, cy - arm, skirt_c, mag);
        }
        let d_sk = arm_skirt(3);
        if d_sk > 0.15 {
            push_rect(&mut verts, cx - arm, cy + ext, cx + arm + d_sk * 0.5, cy + ext + d_sk, skirt_c, mag);
            push_rect(&mut verts, cx + arm, cy + arm, cx + arm + d_sk * 0.65, cy + ext, skirt_c, mag);
        }

        // 3) Unified physical cross rocker body as 5 disjoint regions (center hub + 4 arms).
        let rest_rgb: (u8, u8, u8) = (0x22, 0x2B, 0x3D);
        let sink_rgb: (u8, u8, u8) = (0x12, 0x18, 0x26);
        let lift_rgb: (u8, u8, u8) = (0x2C, 0x38, 0x50);
        let arm_body_color = |idx: usize| -> (u8, u8, u8, u8) {
            let raised = lerp_rgb(rest_rgb, lift_rgb, pose.arm_lift[idx]);
            let final_rgb = lerp_rgb(raised, sink_rgb, pose.arm_sink[idx]);
            let a = (fill_a * (0.92 + 0.08 * pose.arm_sink[idx]) * 255.0).min(248.0) as u8;
            (final_rgb.0, final_rgb.1, final_rgb.2, a)
        };

        // Center hub
        let hub_rgb = lerp_rgb(rest_rgb, sink_rgb, pose.any_press * 0.30);
        let hub_c = (hub_rgb.0, hub_rgb.1, hub_rgb.2, (fill_a * 240.0).min(245.0) as u8);
        push_rect(&mut verts, cx - arm, cy - arm, cx + arm, cy + arm, hub_c, mag);

        // Four disjoint arms flush against the hub
        push_rect(&mut verts, cx - ext, cy - arm, cx - arm, cy + arm, arm_body_color(0), mag); // Left
        push_rect(&mut verts, cx + arm, cy - arm, cx + ext, cy + arm, arm_body_color(1), mag); // Right
        push_rect(&mut verts, cx - arm, cy - ext, cx + arm, cy - arm, arm_body_color(2), mag); // Up
        push_rect(&mut verts, cx - arm, cy + arm, cx + arm, cy + ext, arm_body_color(3), mag); // Down

        // 4) Per-arm 3D bevels: raised top/left highlight when idle/lifted;
        //    depressed dark inner cavity shadow + soft inner pivot catch-light when pressed.
        let hi_rest: (u8, u8, u8) = if highlighted { (0x9E, 0xEE, 0xFF) } else { (0x7E, 0x90, 0xB0) };
        let hi_lift: (u8, u8, u8) = (0xA8, 0xBC, 0xDC);
        let sh_rgb: (u8, u8, u8) = (0x0A, 0x0E, 0x18);
        let cavity_rgb: (u8, u8, u8) = (0x06, 0x09, 0x12);
        let inner_catch_rgb: (u8, u8, u8) = (0x4D, 0x63, 0x88);

        let hi_col = |idx: usize| -> (u8, u8, u8, u8) {
            let rgb = lerp_rgb(hi_rest, hi_lift, pose.arm_lift[idx]);
            let a = (stroke_a * (1.0 - pose.arm_sink[idx]) * (205.0 + 35.0 * pose.arm_lift[idx])).min(245.0) as u8;
            (rgb.0, rgb.1, rgb.2, a)
        };
        let sh_col = |idx: usize| -> (u8, u8, u8, u8) {
            let a = (stroke_a * (1.0 - pose.arm_sink[idx] * 0.85) * 220.0).min(240.0) as u8;
            (sh_rgb.0, sh_rgb.1, sh_rgb.2, a)
        };
        let cav_col = |idx: usize, strength: f32| -> (u8, u8, u8, u8) {
            let a = (stroke_a * pose.arm_sink[idx] * strength * 245.0).min(248.0) as u8;
            (cavity_rgb.0, cavity_rgb.1, cavity_rgb.2, a)
        };
        let catch_col = |idx: usize| -> (u8, u8, u8, u8) {
            let a = (stroke_a * pose.arm_sink[idx] * 145.0).min(175.0) as u8;
            (inner_catch_rgb.0, inner_catch_rgb.1, inner_catch_rgb.2, a)
        };

        // Left arm bevels
        if pose.arm_sink[0] < 0.95 {
            let hi = hi_col(0);
            let sh = sh_col(0);
            push_rect(&mut verts, cx - ext, cy - arm, cx - arm, cy - arm + u, hi, mag);
            push_rect(&mut verts, cx - ext, cy - arm, cx - ext + u, cy + arm, hi, mag);
            push_rect(&mut verts, cx - ext, cy + arm - u, cx - arm, cy + arm, sh, mag);
        }
        if pose.arm_sink[0] > 0.02 {
            let s = pose.arm_sink[0];
            let lip = u * (1.0 + 0.8 * s);
            push_rect(&mut verts, cx - ext, cy - arm, cx - ext + lip, cy + arm, cav_col(0, 0.95), mag);
            push_rect(&mut verts, cx - ext, cy - arm, cx - arm, cy - arm + u * (0.9 + 0.5 * s), cav_col(0, 0.85), mag);
            push_rect(&mut verts, cx - ext + u, cy + arm - u, cx - arm, cy + arm, catch_col(0), mag);
        }

        // Right arm bevels
        if pose.arm_sink[1] < 0.95 {
            let hi = hi_col(1);
            let sh = sh_col(1);
            push_rect(&mut verts, cx + arm, cy - arm, cx + ext, cy - arm + u, hi, mag);
            push_rect(&mut verts, cx + arm, cy + arm - u, cx + ext, cy + arm, sh, mag);
            push_rect(&mut verts, cx + ext - u, cy - arm, cx + ext, cy + arm, sh, mag);
        }
        if pose.arm_sink[1] > 0.02 {
            let s = pose.arm_sink[1];
            let lip = u * (1.0 + 0.8 * s);
            push_rect(&mut verts, cx + ext - lip, cy - arm, cx + ext, cy + arm, cav_col(1, 0.95), mag);
            push_rect(&mut verts, cx + arm, cy - arm, cx + ext, cy - arm + u * (0.9 + 0.5 * s), cav_col(1, 0.85), mag);
            push_rect(&mut verts, cx + arm, cy + arm - u, cx + ext - u, cy + arm, catch_col(1), mag);
        }

        // Up arm bevels
        if pose.arm_sink[2] < 0.95 {
            let hi = hi_col(2);
            let sh = sh_col(2);
            push_rect(&mut verts, cx - arm, cy - ext, cx + arm, cy - ext + u, hi, mag);
            push_rect(&mut verts, cx - arm, cy - ext, cx - arm + u, cy - arm, hi, mag);
            push_rect(&mut verts, cx + arm - u, cy - ext, cx + arm, cy - arm, sh, mag);
        }
        if pose.arm_sink[2] > 0.02 {
            let s = pose.arm_sink[2];
            let lip = u * (1.0 + 0.8 * s);
            push_rect(&mut verts, cx - arm, cy - ext, cx + arm, cy - ext + lip, cav_col(2, 0.95), mag);
            push_rect(&mut verts, cx - arm, cy - ext, cx - arm + u * (0.9 + 0.5 * s), cy - arm, cav_col(2, 0.85), mag);
            push_rect(&mut verts, cx + arm - u, cy - ext + u, cx + arm, cy - arm, catch_col(2), mag);
        }

        // Down arm bevels
        if pose.arm_sink[3] < 0.95 {
            let hi = hi_col(3);
            let sh = sh_col(3);
            push_rect(&mut verts, cx - arm, cy + arm, cx - arm + u, cy + ext, hi, mag);
            push_rect(&mut verts, cx - arm, cy + ext - u, cx + arm, cy + ext, sh, mag);
            push_rect(&mut verts, cx + arm - u, cy + arm, cx + arm, cy + ext, sh, mag);
        }
        if pose.arm_sink[3] > 0.02 {
            let s = pose.arm_sink[3];
            let lip = u * (1.0 + 0.8 * s);
            push_rect(&mut verts, cx - arm, cy + ext - lip, cx + arm, cy + ext, cav_col(3, 0.95), mag);
            push_rect(&mut verts, cx - arm, cy + arm, cx - arm + u * (0.9 + 0.5 * s), cy + ext, cav_col(3, 0.80), mag);
            push_rect(&mut verts, cx + arm - u, cy + arm, cx + arm, cy + ext - u, catch_col(3), mag);
        }

        // 5) Sculpted concave circular/octagonal center pivot dimple, shifting toward the pressed direction.
        let dimple_r = (arm * 0.44 / u).round().max(1.5) * u;
        let dcx = cx + pose.pivot_offset.0;
        let dcy = cy + pose.pivot_offset.1;
        let dimple_rim_sh = (0x07, 0x0A, 0x13, (stroke_a * 210.0) as u8);
        let dimple_rim_hi = (0x4A, 0x5E, 0x80, (stroke_a * 145.0) as u8);
        let dimple_body = (0x0E, 0x14, 0x22, (fill_a * 235.0).min(245.0) as u8);
        push_pixel_chamfer_fill(&mut verts, dcx - u * 0.35, dcy - u * 0.35, dimple_r, u, dimple_rim_sh, mag);
        push_pixel_chamfer_fill(&mut verts, dcx + u * 0.35, dcy + u * 0.35, dimple_r, u, dimple_rim_hi, mag);
        push_pixel_chamfer_fill(&mut verts, dcx, dcy, (dimple_r - u * 0.5).max(u), u * 0.8, dimple_body, mag);

        // 6) Crisp directional arrows moving with each arm face, cleanly illuminating when depressed.
        let idle_arrow_rgb: (u8, u8, u8) = (0xE6, 0xEE, 0xFA);
        let active_arrow_rgb: (u8, u8, u8) = (0xFF, 0xEA, 0xB4);
        let arrow_col = |idx: usize| -> (u8, u8, u8, u8) {
            let rgb = lerp_rgb(idle_arrow_rgb, active_arrow_rgb, pose.arm_sink[idx]);
            let a = (icon_a * (235.0 + 20.0 * pose.arm_sink[idx])).min(255.0) as u8;
            (rgb.0, rgb.1, rgb.2, a)
        };
        let arrow_shadow = |idx: usize| -> (u8, u8, u8, u8) {
            let a = (icon_a * (1.0 - pose.arm_sink[idx] * 0.65) * 165.0) as u8;
            (0x06, 0x09, 0x11, a)
        };

        let arm_mid = (arm + ext) * 0.5;
        let arrow_centers = [
            (cx - arm_mid, cy, 1u8),
            (cx + arm_mid, cy, 2u8),
            (cx, cy - arm_mid, 3u8),
            (cx, cy + arm_mid, 4u8),
        ];
        for (idx, (ax, ay, dir)) in arrow_centers.iter().enumerate() {
            if idx == 3 && self.interact_icon {
                continue;
            }
            let (ox, oy) = pose.arm_face_offset[idx];
            let fx = ax + ox;
            let fy = ay + oy;
            push_pixel_arrow(&mut verts, fx + u * 0.4, fy + u * 0.5, u, *dir, arrow_shadow(idx), mag);
            push_pixel_arrow(&mut verts, fx, fy, u, *dir, arrow_col(idx), mag);
        }

        graphics::draw_triangles(ctx, &verts, None, BackendShader::Fill)?;

        // When standing in front of a door/NPC/chest, show the crisp pixel interact icon on the down arm
        if self.interact_icon {
            let batch = texture_set.get_or_load_batch(ctx, constants, "builtin/touch")?;
            let icon = (arm * 1.15).round();
            let s = icon / 32.0;
            let (ox, oy) = pose.arm_face_offset[3];
            let c = arrow_col(3);
            batch.add_rect_scaled_tinted(
                (cx + ox - icon * 0.5).round(),
                (cy + arm_mid + oy - icon * 0.5).round(),
                c,
                s,
                s,
                &Rect::new_size(3 * 32, 2 * 32, 32, 32),
            );
            batch.draw(ctx)?;
        }

        Ok(())
    }

    /// Draw the self-explanatory pixel-art slide-up autofire lock guide (while holding Shoot)
    /// or the locked warm-amber padlock badge + pulsing rim (while autofire is locked).
    fn draw_autofire_lock_ui(
        &self,
        ctx: &mut Context,
        shoot: CircleButton,
        shoot_held: bool,
        opacity_scale: f32,
        mag: f32,
    ) -> GameResult {
        if !self.autofire_locked && !(self.autofire_lock_enabled && shoot_held) {
            return Ok(());
        }

        let (fill_a, stroke_a, icon_a) = self.alphas(true, opacity_scale);
        let u = (shoot.visual_r / 12.0).round().max(1.0);
        let cx = shoot.cx.round();
        let badge_half = (u * 5.0).max(6.0);
        let badge_cy = (shoot.cy - shoot.visual_r - badge_half - u * 4.5).max(badge_half + 3.0).round();

        let mut verts: Vec<VertexData> = Vec::with_capacity(192);

        if self.autofire_locked {
            // Subtle pulsing warm-gold outer rim around Shoot so locked-on state is unmistakable.
            let pulse_phase = (self.last_draw.elapsed().as_secs_f32() * 6.0
                + (self.ui_frame as f32) * 0.14)
                .sin()
                * 0.5
                + 0.5;
            let btn_u = (shoot.visual_r / 8.5).round().max(1.0);
            let btn_half = ((shoot.visual_r * 0.94) / btn_u).round().max(4.0) * btn_u;
            let rim_a = (stroke_a * (95.0 + 75.0 * pulse_phase)).min(210.0) as u8;
            let rim_c = (0xFF, 0xD2, 0x6E, rim_a);
            let bx0 = shoot.cx.round() - btn_half - btn_u * 2.0;
            let bx1 = shoot.cx.round() + btn_half + btn_u * 2.0;
            let by0 = shoot.cy.round() - btn_half - btn_u * 2.0;
            let by1 = shoot.cy.round() + btn_half + btn_u * 2.0;
            push_rect(&mut verts, bx0 + btn_u, by0, bx1 - btn_u, by0 + btn_u, rim_c, mag);
            push_rect(&mut verts, bx0 + btn_u, by1 - btn_u, bx1 - btn_u, by1, rim_c, mag);
            push_rect(&mut verts, bx0, by0 + btn_u, bx0 + btn_u, by1 - btn_u, rim_c, mag);
            push_rect(&mut verts, bx1 - btn_u, by0 + btn_u, bx1, by1 - btn_u, rim_c, mag);

            // Locked badge directly above Shoot
            let border_c = (0xFF, 0xCE, 0x6A, (stroke_a * 245.0).min(255.0) as u8);
            let body_c = (0x2B, 0x1E, 0x0C, (fill_a * 235.0).min(245.0) as u8);
            push_pixel_chamfer_fill(&mut verts, cx, badge_cy, badge_half + u, u * 1.5, border_c, mag);
            push_pixel_chamfer_fill(&mut verts, cx, badge_cy, badge_half, u, body_c, mag);

            let lock_c = (0xFF, 0xEC, 0xA2, (icon_a * 255.0).min(255.0) as u8);
            let keyhole_c = (0x26, 0x18, 0x08, (icon_a * 245.0).min(255.0) as u8);
            push_pixel_padlock(&mut verts, cx, badge_cy, u, true, lock_c, keyhole_c, mag);
        } else {
            // Slide-up guide while holding Shoot: upward chevron + progress track + open padlock badge.
            let p = self.autofire_lock_progress.clamp(0.0, 1.0);
            let border_rgb = lerp_rgb((0x7E, 0x94, 0xBA), (0xFF, 0xD2, 0x72), p);
            let body_rgb = lerp_rgb((0x12, 0x1A, 0x2B), (0x34, 0x24, 0x0F), p);
            let icon_rgb = lerp_rgb((0xDC, 0xE6, 0xF8), (0xFF, 0xEE, 0xAA), p);

            let badge_a = ((0.62 + 0.34 * p) * stroke_a * 255.0).min(248.0) as u8;
            let body_a = ((0.58 + 0.32 * p) * fill_a * 255.0).min(238.0) as u8;
            let ico_a = ((0.76 + 0.24 * p) * icon_a * 255.0).min(255.0) as u8;

            // Track between Shoot top and badge bottom
            let track_top = badge_cy + badge_half + u;
            let track_bot = (shoot.cy - shoot.visual_r - u).max(track_top + u * 2.0);
            let track_bg = (0x0A, 0x0F, 0x1A, (fill_a * 175.0) as u8);
            push_rect(&mut verts, cx - u, track_top, cx + u, track_bot, track_bg, mag);
            if p > 0.02 {
                let fill_top = track_bot - (track_bot - track_top) * p;
                let fill_c = (border_rgb.0, border_rgb.1, border_rgb.2, (stroke_a * 225.0) as u8);
                push_rect(&mut verts, cx - u, fill_top, cx + u, track_bot, fill_c, mag);
            }

            // Upward chevron floating along the track toward the padlock
            let chev_y = track_bot - (track_bot - track_top) * (0.35 + 0.45 * p);
            let chev_c = (icon_rgb.0, icon_rgb.1, icon_rgb.2, ico_a);
            push_pixel_arrow(&mut verts, cx, chev_y, (u * 0.85).max(1.0), 3, chev_c, mag);

            // Open padlock badge
            let border_c = (border_rgb.0, border_rgb.1, border_rgb.2, badge_a);
            let body_c = (body_rgb.0, body_rgb.1, body_rgb.2, body_a);
            push_pixel_chamfer_fill(&mut verts, cx, badge_cy, badge_half + u, u * 1.5, border_c, mag);
            push_pixel_chamfer_fill(&mut verts, cx, badge_cy, badge_half, u, body_c, mag);

            let lock_c = (icon_rgb.0, icon_rgb.1, icon_rgb.2, ico_a);
            let keyhole_c = (0x10, 0x16, 0x24, ico_a);
            push_pixel_padlock(&mut verts, cx, badge_cy, u, false, lock_c, keyhole_c, mag);
        }

        graphics::draw_triangles(ctx, &verts, None, BackendShader::Fill)
    }
}

/// Physical rocker pose computed from the 4 smoothed arm press amounts (left, right, up, down).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DpadRockerPose {
    /// 0..1 depth that each arm (L, R, U, D) is depressed into the socket.
    pub arm_sink: [f32; 4],
    /// 0..1 opposite-arm seesaw lift when the opposing side is pressed.
    pub arm_lift: [f32; 4],
    /// Logical pixel offset (dx, dy) for each arm's face & arrow.
    pub arm_face_offset: [(f32, f32); 4],
    /// Logical pixel offset (dx, dy) for the sculpted center pivot dimple.
    pub pivot_offset: (f32, f32),
    /// Max press across all four arms (0..1).
    pub any_press: f32,
}


#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ButtonPressPose {
    pub sink: f32,
    /// Downward offset of the cap, in logical pixels.
    pub face_offset: f32,
    /// Remaining underside thickness, in logical pixels.
    pub skirt: f32,
}

pub fn button_press_pose(press: f32, u: f32) -> ButtonPressPose {
    let p = press.clamp(0.0, 1.0);
    ButtonPressPose {
        sink: p,
        face_offset: 1.25 * u * p,
        skirt: (1.0 - p) * 1.15 * u,
    }
}

pub fn dpad_rocker_pose(press: [f32; 4], u: f32) -> DpadRockerPose {
    let clamped = [
        press[0].clamp(0.0, 1.0),
        press[1].clamp(0.0, 1.0),
        press[2].clamp(0.0, 1.0),
        press[3].clamp(0.0, 1.0),
    ];
    let opp = [1usize, 0, 3, 2];
    let mut arm_lift = [0.0f32; 4];
    for i in 0..4 {
        arm_lift[i] = clamped[opp[i]] * (1.0 - clamped[i]);
    }
    // Pressed arms depress downward/inward into the socket (~1-1.2 logical px);
    // lifted opposite arms rise subtly (~0.35u) for a physical seesaw feel.
    let arm_face_offset = [
        (-0.35 * u * clamped[0], (1.05 * clamped[0] - 0.35 * arm_lift[0]) * u),
        (0.35 * u * clamped[1], (1.05 * clamped[1] - 0.35 * arm_lift[1]) * u),
        (0.0, (0.90 * clamped[2] - 0.40 * arm_lift[2]) * u),
        (0.0, (1.20 * clamped[3] - 0.35 * arm_lift[3]) * u),
    ];
    let pivot_offset = (
        (clamped[1] - clamped[0]) * 1.15 * u,
        (clamped[3] - clamped[2]) * 1.15 * u,
    );
    let any_press = clamped[0].max(clamped[1]).max(clamped[2]).max(clamped[3]);
    DpadRockerPose {
        arm_sink: clamped,
        arm_lift,
        arm_face_offset,
        pivot_offset,
        any_press,
    }
}

#[inline]
fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

#[inline]
fn lerp_rgb(a: (u8, u8, u8), b: (u8, u8, u8), t: f32) -> (u8, u8, u8) {
    let t = t.clamp(0.0, 1.0);
    (
        (a.0 as f32 + (b.0 as f32 - a.0 as f32) * t).round() as u8,
        (a.1 as f32 + (b.1 as f32 - a.1 as f32) * t).round() as u8,
        (a.2 as f32 + (b.2 as f32 - a.2 as f32) * t).round() as u8,
    )
}

/// Draw a '+' cross as 3 non-overlapping rectangles so semi-transparent fills never double-blend at the center.
fn push_cross_non_overlapping(
    verts: &mut Vec<VertexData>,
    cx: f32,
    cy: f32,
    ext: f32,
    arm: f32,
    color: (u8, u8, u8, u8),
    mag: f32,
) {
    push_rect(verts, cx - ext, cy - arm, cx + ext, cy + arm, color, mag);
    push_rect(verts, cx - arm, cy - ext, cx + arm, cy - arm, color, mag);
    push_rect(verts, cx - arm, cy + arm, cx + arm, cy + ext, color, mag);
}

/// Crisp pixel-art padlock icon (closed when locked == true, open shackle when locked == false).
fn push_pixel_padlock(
    verts: &mut Vec<VertexData>,
    cx: f32,
    cy: f32,
    u: f32,
    locked: bool,
    color: (u8, u8, u8, u8),
    keyhole: (u8, u8, u8, u8),
    mag: f32,
) {
    // Lock body (6u wide x 4u tall)
    let bx0 = cx - u * 3.0;
    let bx1 = cx + u * 3.0;
    let by0 = cy - u * 0.2;
    let by1 = cy + u * 3.6;
    push_rect(verts, bx0, by0, bx1, by1, color, mag);
    // Keyhole cutout in the middle of the lock body
    push_rect(verts, cx - u * 0.6, by0 + u * 1.1, cx + u * 0.6, by0 + u * 2.7, keyhole, mag);

    // Shackle arch above the body
    let sy_top = if locked { by0 - u * 3.0 } else { by0 - u * 3.8 };
    let sx0 = cx - u * 2.0;
    let sx1 = cx + u * 2.0;
    // Top bar of shackle
    push_rect(verts, sx0 + u * 0.5, sy_top, sx1 - u * 0.5, sy_top + u * 0.9, color, mag);
    // Left leg of shackle (always anchored into body)
    push_rect(verts, sx0, sy_top + u * 0.6, sx0 + u * 0.9, by0 + u * 0.2, color, mag);
    // Right leg of shackle (anchored when locked, lifted open when unlocked)
    let right_bot = if locked { by0 + u * 0.2 } else { sy_top + u * 2.0 };
    push_rect(verts, sx1 - u * 0.9, sy_top + u * 0.6, sx1, right_bot, color, mag);
}

/// left, right, up, down.
pub fn dpad_direction_flags(visual: u8) -> [bool; 4] {
    [
        matches!(visual, 1 | 5 | 7),
        matches!(visual, 2 | 6 | 8),
        matches!(visual, 3 | 5 | 6),
        matches!(visual, 4 | 7 | 8),
    ]
}

/// Move a press amount toward its target. `duration` is the time to travel the full 0..1 range.
pub fn approach_press(current: f32, target: f32, dt: f32, duration: f32) -> f32 {
    if duration <= 0.0 {
        return target;
    }
    let step = (dt / duration).clamp(0.0, 1.0);
    let next = current + (target - current) * step;
    if (next - target).abs() < 0.02 {
        target
    } else {
        next.clamp(0.0, 1.0)
    }
}

#[derive(Clone, Copy)]
enum Icon {
    Sprite(u16, u16),
    ChevronLeft,
    ChevronRight,
    Map,
}

#[inline]
fn push_rect(
    verts: &mut Vec<VertexData>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    color: (u8, u8, u8, u8),
    mag: f32,
) {
    let lx0 = x0 * mag;
    let ly0 = y0 * mag;
    let lx1 = x1 * mag;
    let ly1 = y1 * mag;
    let pts = [(lx0, ly1), (lx0, ly0), (lx1, ly0), (lx1, ly1)];
    for idx in [0, 1, 2, 0, 2, 3] {
        verts.push(VertexData { position: pts[idx], uv: (0.0, 0.0), color });
    }
}

/// Stepped retro pixel chamfered square (2-rect cross union with chamfered corners).
fn push_pixel_chamfer_fill(
    verts: &mut Vec<VertexData>,
    cx: f32,
    cy: f32,
    half: f32,
    chamfer: f32,
    color: (u8, u8, u8, u8),
    mag: f32,
) {
    let ch = chamfer.min(half * 0.45);
    // Wide middle band
    push_rect(verts, cx - half, cy - half + ch, cx + half, cy + half - ch, color, mag);
    // Top & bottom inset bands
    push_rect(verts, cx - half + ch, cy - half, cx + half - ch, cy - half + ch, color, mag);
    push_rect(verts, cx - half + ch, cy + half - ch, cx + half - ch, cy + half, color, mag);
}

/// Crisp stepped pixel triangle arrow (dir: 1=L, 2=R, 3=U, 4=D).
fn push_pixel_arrow(
    verts: &mut Vec<VertexData>,
    cx: f32,
    cy: f32,
    u: f32,
    dir: u8,
    color: (u8, u8, u8, u8),
    mag: f32,
) {
    // 3-step pixel triangle (width 5u, depth 3u)
    let steps: [(f32, f32); 3] = [(-1.0, 0.5), (0.0, 1.5), (1.0, 2.5)];
    for (d, half_span) in steps {
        match dir {
            1 => {
                // Left
                let x0 = cx + d * u - u * 0.5;
                push_rect(verts, x0, cy - half_span * u, x0 + u, cy + half_span * u, color, mag);
            }
            2 => {
                // Right
                let x0 = cx - d * u - u * 0.5;
                push_rect(verts, x0, cy - half_span * u, x0 + u, cy + half_span * u, color, mag);
            }
            3 => {
                // Up
                let y0 = cy + d * u - u * 0.5;
                push_rect(verts, cx - half_span * u, y0, cx + half_span * u, y0 + u, color, mag);
            }
            _ => {
                // Down
                let y0 = cy - d * u - u * 0.5;
                push_rect(verts, cx - half_span * u, y0, cx + half_span * u, y0 + u, color, mag);
            }
        }
    }
}

fn draw_pixel_chevron(
    ctx: &mut Context,
    cx: f32,
    cy: f32,
    u: f32,
    left: bool,
    color: (u8, u8, u8, u8),
    shadow: (u8, u8, u8, u8),
    mag: f32,
) -> GameResult {
    let dir = if left { 1 } else { 2 };
    let mut verts = Vec::with_capacity(48);
    push_pixel_arrow(&mut verts, cx + u * 0.5, cy + u * 0.5, u, dir, shadow, mag);
    push_pixel_arrow(&mut verts, cx, cy, u, dir, color, mag);
    graphics::draw_triangles(ctx, &verts, None, BackendShader::Fill)
}

fn draw_pixel_map_icon(
    ctx: &mut Context,
    cx: f32,
    cy: f32,
    u: f32,
    color: (u8, u8, u8, u8),
    shadow: (u8, u8, u8, u8),
    mag: f32,
) -> GameResult {
    let mut verts = Vec::with_capacity(96);
    for (ox, oy, c) in [(u * 0.5, u * 0.5, shadow), (0.0, 0.0, color)] {
        let x = cx + ox;
        let y = cy + oy;
        let l = x - u * 3.5;
        let r = x + u * 3.5;
        let t = y - u * 2.5;
        let b = y + u * 2.5;
        // Pixel frame + fold divider + tiny player dot
        push_rect(&mut verts, l, t, r, t + u, c, mag);
        push_rect(&mut verts, l, b - u, r, b, c, mag);
        push_rect(&mut verts, l, t, l + u, b, c, mag);
        push_rect(&mut verts, r - u, t, r, b, c, mag);
        push_rect(&mut verts, x - u * 0.5, t, x + u * 0.5, b, c, mag);
        push_rect(&mut verts, l + u * 1.5, y - u * 0.5, l + u * 2.5, y + u * 0.5, c, mag);
    }
    graphics::draw_triangles(ctx, &verts, None, BackendShader::Fill)
}

fn draw_pixel_selection_box(
    ctx: &mut Context,
    cx: f32,
    cy: f32,
    r: f32,
    color: (u8, u8, u8, u8),
    mag: f32,
) -> GameResult {
    let u = (r / 10.0).round().max(1.5);
    let arm = (r * 0.42).max(u * 3.0);
    let l = (cx - r).round();
    let ri = (cx + r).round();
    let t = (cy - r).round();
    let b = (cy + r).round();

    let mut verts = Vec::with_capacity(48);
    // Top-left bracket
    push_rect(&mut verts, l, t, l + arm, t + u, color, mag);
    push_rect(&mut verts, l, t, l + u, t + arm, color, mag);
    // Top-right bracket
    push_rect(&mut verts, ri - arm, t, ri, t + u, color, mag);
    push_rect(&mut verts, ri - u, t, ri, t + arm, color, mag);
    // Bottom-left bracket
    push_rect(&mut verts, l, b - u, l + arm, b, color, mag);
    push_rect(&mut verts, l, b - arm, l + u, b, color, mag);
    // Bottom-right bracket
    push_rect(&mut verts, ri - arm, b - u, ri, b, color, mag);
    push_rect(&mut verts, ri - u, b - arm, ri, b, color, mag);

    graphics::draw_triangles(ctx, &verts, None, BackendShader::Fill)
}

#[cfg(test)]
mod dpad_press_tests {
    use super::*;

    #[test]
    fn direction_flags_cover_cardinals_and_diagonals() {
        assert_eq!(dpad_direction_flags(0), [false, false, false, false]);
        assert_eq!(dpad_direction_flags(1), [true, false, false, false]);
        assert_eq!(dpad_direction_flags(2), [false, true, false, false]);
        assert_eq!(dpad_direction_flags(3), [false, false, true, false]);
        assert_eq!(dpad_direction_flags(4), [false, false, false, true]);
        assert_eq!(dpad_direction_flags(5), [true, false, true, false]);
        assert_eq!(dpad_direction_flags(6), [false, true, true, false]);
        assert_eq!(dpad_direction_flags(7), [true, false, false, true]);
        assert_eq!(dpad_direction_flags(8), [false, true, false, true]);
    }

    #[test]
    fn press_amount_eases_toward_target_and_releases() {
        let mut amount = 0.0;
        amount = approach_press(amount, 1.0, 0.016, 0.045);
        assert!(amount > 0.2 && amount < 1.0, "press should rise smoothly, got {amount}");
        for _ in 0..8 {
            amount = approach_press(amount, 1.0, 0.016, 0.045);
        }
        assert_eq!(amount, 1.0);

        amount = approach_press(amount, 0.0, 0.016, 0.090);
        assert!(amount > 0.0 && amount < 1.0, "release should ease back, got {amount}");
        for _ in 0..30 {
            amount = approach_press(amount, 0.0, 0.016, 0.090);
        }
        assert_eq!(amount, 0.0);
    }

    #[test]
    fn animation_state_tracks_each_arm_independently() {
        let mut touch = TouchControls::new();
        touch.dpad_visual = 6; // up-right
        touch.dpad_anim_at.set(Instant::now() - std::time::Duration::from_millis(80));
        let press = touch.advance_dpad_press();
        assert_eq!(press[0], 0.0, "left stays idle");
        assert!(press[1] > 0.8, "right presses, got {}", press[1]);
        assert!(press[2] > 0.8, "up presses, got {}", press[2]);
        assert_eq!(press[3], 0.0, "down stays idle");

        touch.dpad_visual = 0;
        touch.dpad_anim_at.set(Instant::now() - std::time::Duration::from_millis(200));
        let released = touch.advance_dpad_press();
        assert_eq!(released, [0.0; 4]);
    }

    #[test]
    fn rocker_pose_depresses_pressed_arm_and_lifts_opposite_arm() {
        let pose = dpad_rocker_pose([0.0, 1.0, 0.0, 0.0], 1.0);
        assert_eq!(pose.arm_sink, [0.0, 1.0, 0.0, 0.0]);
        assert_eq!(pose.arm_lift, [1.0, 0.0, 0.0, 0.0]);
        assert!(pose.arm_face_offset[1].1 > 0.8, "pressed right arm should depress downward");
        assert!(pose.arm_face_offset[0].1 < 0.0, "opposite left arm should subtly lift");
        assert!(pose.pivot_offset.0 > 0.8, "center pivot dimple should shift right");
        assert_eq!(pose.pivot_offset.1, 0.0);
        assert_eq!(pose.any_press, 1.0);
    }

    #[test]
    fn rocker_pose_handles_diagonal_press_cohesively() {
        let pose = dpad_rocker_pose([0.0, 1.0, 1.0, 0.0], 1.0);
        assert_eq!(pose.arm_sink, [0.0, 1.0, 1.0, 0.0]);
        assert_eq!(pose.arm_lift, [1.0, 0.0, 0.0, 1.0]);
        assert!(pose.arm_face_offset[1].1 > 0.8 && pose.arm_face_offset[2].1 > 0.7);
        assert!(pose.arm_face_offset[0].1 < 0.0 && pose.arm_face_offset[3].1 < 0.0);
        assert!(pose.pivot_offset.0 > 0.8 && pose.pivot_offset.1 < -0.8);
    }
}

#[cfg(test)]
mod step37_button_press_tests {
    use super::*;

    #[test]
    fn button_press_sinks_cap_and_collapses_underside() {
        let rest = button_press_pose(0.0, 2.0);
        let mid = button_press_pose(0.5, 2.0);
        let down = button_press_pose(1.0, 2.0);
        assert_eq!(rest.face_offset, 0.0);
        assert!(rest.skirt > mid.skirt && mid.skirt > down.skirt);
        assert!(down.skirt.abs() < 0.001);
        assert!(rest.face_offset < mid.face_offset && mid.face_offset < down.face_offset);
        assert!((down.face_offset - 2.5).abs() < 0.001);
    }

    #[test]
    fn button_press_eases_in_faster_than_it_releases() {
        let mut press = 0.0;
        press = approach_press(press, 1.0, 0.045, 0.045);
        assert!((press - 1.0).abs() < 0.001);
        let mut release = 1.0;
        release = approach_press(release, 0.0, 0.045, 0.090);
        assert!(release > 0.4 && release < 0.6);
        release = approach_press(release, 0.0, 0.090, 0.090);
        assert!(release < 0.05);
    }
}
