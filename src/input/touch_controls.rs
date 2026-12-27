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
                self.points.retain(|p| p.id != id);
                self.clicks.retain(|p| p.id != id);
                let points = &self.points;
                self.ui_owned.retain(|t| points.iter().any(|p| p.touch_id == *t));
                self.dialog_owned.retain(|t| points.iter().any(|p| p.touch_id == *t));
            }
        }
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
                    self.pressed_visual & (1 << 5) != 0,
                    false,
                    op,
                    Icon::Sprite(2 * 32, 3 * 32),
                    mag,
                )?;
            }
            TouchControlType::Controls => {
                self.draw_dpad(ctx, texture_set, constants, layout, false, op, mag)?;

                let pressed = self.pressed_visual;
                self.draw_button(ctx, texture_set, constants, layout.jump, pressed & (1 << 6) != 0, false, op, Icon::Sprite(3 * 32, 32), mag)?;
                self.draw_button(ctx, texture_set, constants, layout.shoot, pressed & (1 << 7) != 0, false, op, Icon::Sprite(3 * 32, 0), mag)?;
                self.draw_button(ctx, texture_set, constants, layout.prev_weapon, pressed & (1 << 9) != 0, false, op, Icon::ChevronLeft, mag)?;
                self.draw_button(ctx, texture_set, constants, layout.next_weapon, pressed & (1 << 8) != 0, false, op, Icon::ChevronRight, mag)?;
                self.draw_button(ctx, texture_set, constants, layout.inventory, pressed & (1 << 5) != 0, false, op, Icon::Sprite(0, 3 * 32), mag)?;
                self.draw_button(ctx, texture_set, constants, layout.map, pressed & (1 << 4) != 0, false, op, Icon::Map, mag)?;
                self.draw_button(ctx, texture_set, constants, layout.pause, pressed & (1 << 10) != 0, false, op, Icon::Sprite(32, 3 * 32), mag)?;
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
        self.draw_button(ctx, texture_set, constants, layout.jump, dragging == Some(TouchElementId::Jump), selected == TouchElementId::Jump, op, Icon::Sprite(3 * 32, 32), mag)?;
        self.draw_button(ctx, texture_set, constants, layout.shoot, dragging == Some(TouchElementId::Shoot), selected == TouchElementId::Shoot, op, Icon::Sprite(3 * 32, 0), mag)?;
        self.draw_button(ctx, texture_set, constants, layout.prev_weapon, dragging == Some(TouchElementId::PrevWeapon), selected == TouchElementId::PrevWeapon, op, Icon::ChevronLeft, mag)?;
        self.draw_button(ctx, texture_set, constants, layout.next_weapon, dragging == Some(TouchElementId::NextWeapon), selected == TouchElementId::NextWeapon, op, Icon::ChevronRight, mag)?;
        self.draw_button(ctx, texture_set, constants, layout.inventory, dragging == Some(TouchElementId::Inventory), selected == TouchElementId::Inventory, op, Icon::Sprite(0, 3 * 32), mag)?;
        self.draw_button(ctx, texture_set, constants, layout.map, dragging == Some(TouchElementId::Map), selected == TouchElementId::Map, op, Icon::Map, mag)?;
        self.draw_button(ctx, texture_set, constants, layout.pause, dragging == Some(TouchElementId::Pause), selected == TouchElementId::Pause, op, Icon::Sprite(32, 3 * 32), mag)?;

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

    #[allow(clippy::too_many_arguments)]
    fn draw_button(
        &self,
        ctx: &mut Context,
        texture_set: &mut TextureSet,
        constants: &EngineConstants,
        btn: CircleButton,
        pressed: bool,
        highlighted: bool,
        opacity_scale: f32,
        icon: Icon,
        mag: f32,
    ) -> GameResult {
        let active = pressed || highlighted;
        let (fill_a, stroke_a, icon_a) = self.alphas(pressed, opacity_scale);

        // Snap to crisp retro pixel grid
        let u = (btn.visual_r / 8.5).round().max(1.0);
        let half = ((btn.visual_r * 0.94) / u).round().max(4.0) * u;
        let press_off = if pressed { u } else { 0.0 };
        let cx = btn.cx.round() + press_off;
        let cy = btn.cy.round() + press_off;

        let mut verts: Vec<VertexData> = Vec::with_capacity(96);

        // Outer warm amber pixel glow border when pressed so feedback is unmistakable under thumb
        if pressed {
            let halo_c = (0xFF, 0xC6, 0x7A, 110);
            push_pixel_chamfer_fill(&mut verts, cx, cy, half + u * 2.0, u * 2.0, halo_c, mag);
        }

        // 1u dark retro pixel outline (or warm amber highlight outline when pressed/selected)
        let outline_c = if active {
            (0xFF, 0xCE, 0x82, (stroke_a * 255.0) as u8)
        } else {
            (0x09, 0x0D, 0x16, (stroke_a * 255.0) as u8)
        };
        push_pixel_chamfer_fill(&mut verts, cx, cy, half + u, u * 2.0, outline_c, mag);

        // Main retro pixel body
        let fill_rgb = if pressed { (0x3D, 0x28, 0x12) } else { (0x16, 0x1F, 0x30) };
        let body_c = (fill_rgb.0, fill_rgb.1, fill_rgb.2, (fill_a * 255.0) as u8);
        push_pixel_chamfer_fill(&mut verts, cx, cy, half, u, body_c, mag);

        // Tactile 3D pixel bevel: top+left highlight & bottom+right shadow (inverted when pressed)
        let (tl_bevel, br_bevel) = if pressed {
            (
                (0x1C, 0x11, 0x07, (stroke_a * 235.0) as u8),
                (0xFF, 0xD8, 0x8E, (stroke_a * 230.0) as u8),
            )
        } else if highlighted {
            (
                (0xFF, 0xE2, 0xA4, (stroke_a * 240.0) as u8),
                (0x52, 0x3A, 0x18, (stroke_a * 220.0) as u8),
            )
        } else {
            (
                (0xD8, 0xD0, 0xBC, (stroke_a * 215.0) as u8),
                (0x0A, 0x0E, 0x18, (stroke_a * 225.0) as u8),
            )
        };

        let x0 = cx - half;
        let x1 = cx + half;
        let y0 = cy - half;
        let y1 = cy + half;
        // Top & left bevel strips
        push_rect(&mut verts, x0 + u, y0, x1 - u, y0 + u, tl_bevel, mag);
        push_rect(&mut verts, x0, y0 + u, x0 + u, y1 - u, tl_bevel, mag);
        // Bottom & right bevel strips
        push_rect(&mut verts, x0 + u, y1 - u, x1 - u, y1, br_bevel, mag);
        push_rect(&mut verts, x1 - u, y0 + u, x1, y1 - u, br_bevel, mag);

        graphics::draw_triangles(ctx, &verts, None, BackendShader::Fill)?;

        let icon_color = if pressed {
            (0xFF, 0xE8, 0xB0, (icon_a * 255.0) as u8)
        } else {
            (0xF6, 0xEE, 0xDC, (icon_a * 255.0) as u8)
        };
        let shadow_color = (0x08, 0x0B, 0x12, (icon_a * 175.0) as u8);
        let icon_size = (half * 1.24).round();
        match icon {
            Icon::Sprite(sx, sy) => {
                let batch = texture_set.get_or_load_batch(ctx, constants, "builtin/touch")?;
                let s = icon_size / 32.0;
                let ix = (cx - icon_size * 0.5).round();
                let iy = (cy - icon_size * 0.5).round();
                // 1px crisp pixel shadow behind icon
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

    #[allow(clippy::too_many_arguments)]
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
        let pressed = self.dpad_visual != 0;
        let (fill_a, stroke_a, icon_a) = self.alphas(pressed, opacity_scale);
        let btn = layout.dpad;

        // Crisp retro pixel-art cross (+) D-pad geometry
        let u = (btn.visual_r / 11.0).round().max(1.0);
        let ext = ((btn.visual_r * 0.98) / u).round().max(6.0) * u;
        let arm = ((btn.visual_r * 0.36) / u).round().max(2.0) * u;
        let cx = btn.cx.round();
        let cy = btn.cy.round();

        let left_active = matches!(self.dpad_visual, 1 | 5 | 7);
        let right_active = matches!(self.dpad_visual, 2 | 6 | 8);
        let up_active = matches!(self.dpad_visual, 3 | 5 | 6);
        let down_active = matches!(self.dpad_visual, 4 | 7 | 8);

        let mut verts: Vec<VertexData> = Vec::with_capacity(192);

        // Outer warm amber glow when any direction is pressed
        if pressed {
            let glow_c = (0xFF, 0xC6, 0x7A, 92);
            push_rect(&mut verts, cx - ext - u * 2.0, cy - arm - u * 2.0, cx + ext + u * 2.0, cy + arm + u * 2.0, glow_c, mag);
            push_rect(&mut verts, cx - arm - u * 2.0, cy - ext - u * 2.0, cx + arm + u * 2.0, cy + ext + u * 2.0, glow_c, mag);
        }

        // 1u retro pixel outline around the + cross
        let outline_c = if pressed || highlighted {
            (0xFF, 0xCE, 0x82, (stroke_a * 255.0) as u8)
        } else {
            (0x09, 0x0D, 0x16, (stroke_a * 255.0) as u8)
        };
        push_rect(&mut verts, cx - ext - u, cy - arm - u, cx + ext + u, cy + arm + u, outline_c, mag);
        push_rect(&mut verts, cx - arm - u, cy - ext - u, cx + arm + u, cy + ext + u, outline_c, mag);

        // Cross base body fill
        let base_c = (0x16, 0x1F, 0x30, (fill_a * 255.0) as u8);
        push_rect(&mut verts, cx - ext, cy - arm, cx + ext, cy + arm, base_c, mag);
        push_rect(&mut verts, cx - arm, cy - ext, cx + arm, cy + ext, base_c, mag);

        // Lit warm amber fills for active arm(s)
        let active_arm_c = (0x4D, 0x33, 0x16, (fill_a * 255.0).min(240.0) as u8);
        if left_active {
            push_rect(&mut verts, cx - ext, cy - arm, cx - arm * 0.4, cy + arm, active_arm_c, mag);
        }
        if right_active {
            push_rect(&mut verts, cx + arm * 0.4, cy - arm, cx + ext, cy + arm, active_arm_c, mag);
        }
        if up_active {
            push_rect(&mut verts, cx - arm, cy - ext, cx + arm, cy - arm * 0.4, active_arm_c, mag);
        }
        if down_active {
            push_rect(&mut verts, cx - arm, cy + arm * 0.4, cx + arm, cy + ext, active_arm_c, mag);
        }

        // Crisp 3D pixel bevels on the cross edges
        let hi_c = if highlighted {
            (0xFF, 0xE2, 0xA4, (stroke_a * 235.0) as u8)
        } else {
            (0xD8, 0xD0, 0xBC, (stroke_a * 210.0) as u8)
        };
        let sh_c = (0x0A, 0x0E, 0x18, (stroke_a * 225.0) as u8);

        // Top bevels
        push_rect(&mut verts, cx - arm, cy - ext, cx + arm, cy - ext + u, hi_c, mag);
        push_rect(&mut verts, cx - ext, cy - arm, cx - arm, cy - arm + u, hi_c, mag);
        push_rect(&mut verts, cx + arm, cy - arm, cx + ext, cy - arm + u, hi_c, mag);
        // Left bevels
        push_rect(&mut verts, cx - ext, cy - arm, cx - ext + u, cy + arm, hi_c, mag);
        push_rect(&mut verts, cx - arm, cy - ext, cx - arm + u, cy - arm, hi_c, mag);
        push_rect(&mut verts, cx - arm, cy + arm, cx - arm + u, cy + ext, hi_c, mag);
        // Bottom bevels
        push_rect(&mut verts, cx - arm, cy + ext - u, cx + arm, cy + ext, sh_c, mag);
        push_rect(&mut verts, cx - ext, cy + arm - u, cx - arm, cy + arm, sh_c, mag);
        push_rect(&mut verts, cx + arm, cy + arm - u, cx + ext, cy + arm, sh_c, mag);
        // Right bevels
        push_rect(&mut verts, cx + ext - u, cy - arm, cx + ext, cy + arm, sh_c, mag);
        push_rect(&mut verts, cx + arm - u, cy - ext, cx + arm, cy - arm, sh_c, mag);
        push_rect(&mut verts, cx + arm - u, cy + arm, cx + arm, cy + ext, sh_c, mag);

        // Center pixel dimple
        let dimple_r = (arm * 0.42 / u).round().max(1.0) * u;
        push_rect(
            &mut verts,
            cx - dimple_r,
            cy - dimple_r,
            cx + dimple_r,
            cy + dimple_r,
            (0x0B, 0x10, 0x1B, (fill_a * 230.0) as u8),
            mag,
        );

        // Pixel directional arrows on each arm
        let idle_arrow = (0xF6, 0xEE, 0xDC, (icon_a * 255.0) as u8);
        let active_arrow = (0xFF, 0xEA, 0xB4, 255);
        let arm_mid = (arm + ext) * 0.5;

        push_pixel_arrow(&mut verts, cx - arm_mid, cy, u, 1, if left_active { active_arrow } else { idle_arrow }, mag);
        push_pixel_arrow(&mut verts, cx + arm_mid, cy, u, 2, if right_active { active_arrow } else { idle_arrow }, mag);
        push_pixel_arrow(&mut verts, cx, cy - arm_mid, u, 3, if up_active { active_arrow } else { idle_arrow }, mag);
        if !self.interact_icon {
            push_pixel_arrow(&mut verts, cx, cy + arm_mid, u, 4, if down_active { active_arrow } else { idle_arrow }, mag);
        }

        graphics::draw_triangles(ctx, &verts, None, BackendShader::Fill)?;

        // When standing in front of a door/NPC/chest, show the crisp pixel interact icon on the down arm
        if self.interact_icon {
            let batch = texture_set.get_or_load_batch(ctx, constants, "builtin/touch")?;
            let icon = (arm * 1.15).round();
            let s = icon / 32.0;
            let c = if down_active { active_arrow } else { idle_arrow };
            batch.add_rect_scaled_tinted(
                (cx - icon * 0.5).round(),
                (cy + arm_mid - icon * 0.5).round(),
                c,
                s,
                s,
                &Rect::new_size(3 * 32, 2 * 32, 32, 32),
            );
            batch.draw(ctx)?;
        }

        Ok(())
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
