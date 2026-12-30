use crate::graphics::font::Font;
use crate::common::{Color, Rect};
use crate::framework::context::Context;
use crate::framework::error::GameResult;
use crate::framework::graphics::{self, BlendMode};
use crate::game::shared_game_state::SharedGameState;
use crate::input::touch_layout::{
    self, TouchElementId, TouchLayoutCustom, MAX_OPACITY, MAX_SCALE, MIN_OPACITY, MIN_SCALE,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CustomizerOutcome {
    Continue,
    Saved,
    Canceled,
}

#[derive(Clone, Copy, Debug)]
enum ActiveTouch {
    Dragging {
        finger_id: u64,
        elem: TouchElementId,
        grab_dx: f32,
        grab_dy: f32,
    },
    Toolbar {
        finger_id: u64,
    },
}

struct Pill {
    rect: Rect<f32>,
    label: String,
    accent: bool,
}

impl Pill {
    fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.rect.left && x <= self.rect.right && y >= self.rect.top && y <= self.rect.bottom
    }
}

struct ToolbarLayout {
    panel: Rect<f32>,
    scale_minus: Pill,
    scale_plus: Pill,
    opacity_minus: Pill,
    opacity_plus: Pill,
    haptic_toggle: Pill,
    reset: Pill,
    cancel: Pill,
    save: Pill,
    scale_text_x: f32,
    opacity_text_x: f32,
    row1_y: f32,
    row2_y: f32,
}

pub struct TouchCustomizer {
    working: TouchLayoutCustom,
    snapshot: TouchLayoutCustom,
    selected: TouchElementId,
    active_touch: Option<ActiveTouch>,
    enter_guard_ticks: u8,
}

impl TouchCustomizer {
    pub fn new() -> Self {
        Self {
            working: TouchLayoutCustom::default(),
            snapshot: TouchLayoutCustom::default(),
            selected: TouchElementId::Jump,
            active_touch: None,
            enter_guard_ticks: 0,
        }
    }

    pub fn open(&mut self, state: &mut SharedGameState) {
        self.working = state.touch_custom.clone();
        self.snapshot = state.touch_custom.clone();
        self.selected = TouchElementId::Jump;
        self.active_touch = None;
        self.enter_guard_ticks = 6;
        state.touch_controls.clear_touches();
    }

    fn build_toolbar(&self, canvas: (f32, f32)) -> ToolbarLayout {
        let bar_w = 252.0_f32.min((canvas.0 - 16.0).max(200.0));
        let bar_h = 58.0_f32;
        let x0 = ((canvas.0 - bar_w) * 0.5).floor();
        let y0 = 6.0_f32;
        let panel = Rect::new(x0, y0, x0 + bar_w, y0 + bar_h);

        let row1_y = y0 + 4.0;
        let row2_y = y0 + 20.0;
        let row3_y = y0 + 38.0;
        let pill_h = 15.0_f32;

        // Row 2: [大小] [-] 100% [+]   [透明] [-] 100% [+]
        let half = bar_w * 0.5;
        let sm_x = x0 + 30.0;
        let scale_minus = Pill {
            rect: Rect::new(sm_x, row2_y, sm_x + 18.0, row2_y + pill_h),
            label: "-".to_owned(),
            accent: false,
        };
        let scale_text_x = sm_x + 21.0;
        let sp_x = sm_x + 54.0;
        let scale_plus = Pill {
            rect: Rect::new(sp_x, row2_y, sp_x + 18.0, row2_y + pill_h),
            label: "+".to_owned(),
            accent: false,
        };

        let om_x = x0 + half + 30.0;
        let opacity_minus = Pill {
            rect: Rect::new(om_x, row2_y, om_x + 18.0, row2_y + pill_h),
            label: "-".to_owned(),
            accent: false,
        };
        let opacity_text_x = om_x + 21.0;
        let op_x = om_x + 54.0;
        let opacity_plus = Pill {
            rect: Rect::new(op_x, row2_y, op_x + 18.0, row2_y + pill_h),
            label: "+".to_owned(),
            accent: false,
        };

        // Row 3: [震动：开/关] [重置] [取消] [保存]
        let gap = 5.0_f32;
        let pad = 6.0_f32;
        let inner_w = bar_w - pad * 2.0 - gap * 3.0;
        let w_hap = (inner_w * 0.34).floor();
        let w_rst = (inner_w * 0.20).floor();
        let w_can = (inner_w * 0.22).floor();
        let w_sav = (inner_w - w_hap - w_rst - w_can).max(34.0);

        let mut cx = x0 + pad;
        let haptic_toggle = Pill {
            rect: Rect::new(cx, row3_y, cx + w_hap, row3_y + pill_h),
            label: if self.working.haptic_enabled {
                "震动：开".to_owned()
            } else {
                "震动：关".to_owned()
            },
            accent: false,
        };
        cx += w_hap + gap;

        let reset = Pill {
            rect: Rect::new(cx, row3_y, cx + w_rst, row3_y + pill_h),
            label: "重置".to_owned(),
            accent: false,
        };
        cx += w_rst + gap;

        let cancel = Pill {
            rect: Rect::new(cx, row3_y, cx + w_can, row3_y + pill_h),
            label: "取消".to_owned(),
            accent: false,
        };
        cx += w_can + gap;

        let save = Pill {
            rect: Rect::new(cx, row3_y, cx + w_sav, row3_y + pill_h),
            label: "保存".to_owned(),
            accent: true,
        };

        ToolbarLayout {
            panel,
            scale_minus,
            scale_plus,
            opacity_minus,
            opacity_plus,
            haptic_toggle,
            reset,
            cancel,
            save,
            scale_text_x,
            opacity_text_x,
            row1_y,
            row2_y,
        }
    }

    pub fn tick(&mut self, state: &mut SharedGameState, ctx: &mut Context) -> GameResult<CustomizerOutcome> {
        if self.enter_guard_ticks > 0 {
            self.enter_guard_ticks -= 1;
            state.touch_controls.clicks.clear();
            return Ok(CustomizerOutcome::Continue);
        }

        let toolbar = self.build_toolbar(state.canvas_size);
        let (base_layout, safe) = touch_layout::compute_base(state, ctx);
        self.working.rebase_from_legacy_default(state.canvas_size, base_layout.lx_per_dp, base_layout.ly_per_dp, safe);
        self.snapshot.rebase_from_legacy_default(state.canvas_size, base_layout.lx_per_dp, base_layout.ly_per_dp, safe);
        let current_layout = touch_layout::compute_with_custom(state, ctx, &self.working);

        // If our active finger lifted, release it.
        if let Some(active) = self.active_touch {
            let fid = match active {
                ActiveTouch::Dragging { finger_id, .. } | ActiveTouch::Toolbar { finger_id } => finger_id,
            };
            if !state.touch_controls.points.iter().any(|p| p.id == fid) {
                self.active_touch = None;
            }
        }

        // Check newly-down touches when no finger is active.
        if self.active_touch.is_none() {
            if let Some(point) = state.touch_controls.points.first().copied() {
                let px = point.position.0 as f32;
                let py = point.position.1 as f32;

                // Toolbar takes priority if tapped inside the panel.
                if px >= toolbar.panel.left
                    && px <= toolbar.panel.right
                    && py >= toolbar.panel.top
                    && py <= toolbar.panel.bottom
                {
                    self.active_touch = Some(ActiveTouch::Toolbar { finger_id: point.id });
                    if toolbar.scale_minus.contains(px, py) {
                        let ov = self.working.get_mut(self.selected);
                        ov.scale = ((ov.scale - 0.05) * 100.0).round() / 100.0;
                        ov.scale = ov.scale.clamp(MIN_SCALE, MAX_SCALE);
                        state.sound_manager.play_sfx(1);
                        if self.working.haptic_enabled {
                            touch_layout::trigger_touch_haptic(10);
                        }
                    } else if toolbar.scale_plus.contains(px, py) {
                        let ov = self.working.get_mut(self.selected);
                        ov.scale = ((ov.scale + 0.05) * 100.0).round() / 100.0;
                        ov.scale = ov.scale.clamp(MIN_SCALE, MAX_SCALE);
                        state.sound_manager.play_sfx(1);
                        if self.working.haptic_enabled {
                            touch_layout::trigger_touch_haptic(10);
                        }
                    } else if toolbar.opacity_minus.contains(px, py) {
                        self.working.opacity = (((self.working.opacity - 0.10) * 100.0).round() / 100.0)
                            .clamp(MIN_OPACITY, MAX_OPACITY);
                        state.sound_manager.play_sfx(1);
                        if self.working.haptic_enabled {
                            touch_layout::trigger_touch_haptic(10);
                        }
                    } else if toolbar.opacity_plus.contains(px, py) {
                        self.working.opacity = (((self.working.opacity + 0.10) * 100.0).round() / 100.0)
                            .clamp(MIN_OPACITY, MAX_OPACITY);
                        state.sound_manager.play_sfx(1);
                        if self.working.haptic_enabled {
                            touch_layout::trigger_touch_haptic(10);
                        }
                    } else if toolbar.haptic_toggle.contains(px, py) {
                        self.working.haptic_enabled = !self.working.haptic_enabled;
                        state.sound_manager.play_sfx(1);
                        if self.working.haptic_enabled {
                            touch_layout::trigger_touch_haptic(14);
                        }
                    } else if toolbar.reset.contains(px, py) {
                        self.working = TouchLayoutCustom::default();
                        state.sound_manager.play_sfx(5);
                        if self.working.haptic_enabled {
                            touch_layout::trigger_touch_haptic(12);
                        }
                    } else if toolbar.cancel.contains(px, py) {
                        self.working = self.snapshot.clone();
                        state.sound_manager.play_sfx(5);
                        state.touch_controls.clear_touches();
                        return Ok(CustomizerOutcome::Canceled);
                    } else if toolbar.save.contains(px, py) {
                        self.working.clamp_all();
                        if let Err(e) = self.working.save(ctx) {
                            log::warn!("Failed to save touch_layout_custom.json: {}", e);
                        }
                        state.touch_custom = self.working.clone();
                        state.sound_manager.play_sfx(18);
                        if self.working.haptic_enabled {
                            touch_layout::trigger_touch_haptic(14);
                        }
                        state.touch_controls.clear_touches();
                        return Ok(CustomizerOutcome::Saved);
                    }
                } else {
                    // Find closest button hit by this touch.
                    let mut best: Option<(TouchElementId, f32)> = None;
                    for id in TouchElementId::ALL {
                        let btn = current_layout.button_by_id(id);
                        let grab_r = (btn.hit_r * 1.15).max(16.0);
                        if btn.contains(px, py, grab_r) {
                            let d2 = btn.dist2(px, py);
                            if best.map_or(true, |(_, bd)| d2 < bd) {
                                best = Some((id, d2));
                            }
                        }
                    }
                    if let Some((elem, _)) = best {
                        let btn = current_layout.button_by_id(elem);
                        self.selected = elem;
                        self.active_touch = Some(ActiveTouch::Dragging {
                            finger_id: point.id,
                            elem,
                            grab_dx: btn.cx - px,
                            grab_dy: btn.cy - py,
                        });
                        if self.working.haptic_enabled {
                            touch_layout::trigger_touch_haptic(10);
                        }
                    }
                }
            }
        }

        // Apply live drag movement.
        if let Some(ActiveTouch::Dragging { finger_id, elem, grab_dx, grab_dy }) = self.active_touch {
            if let Some(point) = state.touch_controls.points.iter().find(|p| p.id == finger_id) {
                let target_cx = point.position.0 as f32 + grab_dx;
                let target_cy = point.position.1 as f32 + grab_dy;
                let base_btn = base_layout.button_by_id(elem);
                let lx = base_layout.lx_per_dp.max(0.01);
                let ly = base_layout.ly_per_dp.max(0.01);
                let ov = self.working.get_mut(elem);
                ov.offset_x_dp = (target_cx - base_btn.cx) / lx;
                ov.offset_y_dp = (target_cy - base_btn.cy) / ly;
                ov.clamp();
            }
        }

        state.touch_controls.clicks.clear();
        Ok(CustomizerOutcome::Continue)
    }

    pub fn draw(&self, state: &mut SharedGameState, ctx: &mut Context) -> GameResult {
        let scale = state.scale;
        let canvas = state.canvas_size;
        let toolbar = self.build_toolbar(canvas);
        let preview_layout = touch_layout::compute_with_custom(state, ctx, &self.working);

        graphics::set_blend_mode(ctx, BlendMode::Alpha)?;

        // Subtle full-screen dim so the draggable buttons pop cleanly over the paused game.
        graphics::draw_rect(
            ctx,
            Rect::new(0, 0, state.screen_size.0 as isize, state.screen_size.1 as isize),
            Color::new(0.02, 0.04, 0.08, 0.45),
        )?;

        // Draw all 8 buttons at their live custom positions/scales/opacity.
        let dragging_elem = match self.active_touch {
            Some(ActiveTouch::Dragging { elem, .. }) => Some(elem),
            _ => None,
        };
        state.touch_controls.draw_customizer_preview(
            &preview_layout,
            self.selected,
            dragging_elem,
            self.working.opacity,
            &state.constants,
            &mut state.texture_set,
            ctx,
        )?;

        // Draw short Chinese label below/above each button for clarity.
        for id in TouchElementId::ALL {
            let btn = preview_layout.button_by_id(id);
            let label = id.label_zh();
            let tw = state.font.builder().compute_width(label);
            let lx = (btn.cx - tw * 0.5).clamp(2.0, (canvas.0 - tw - 2.0).max(2.0));
            let ly = if btn.cy + btn.visual_r + 12.0 < canvas.1 {
                btn.cy + btn.visual_r + 2.0
            } else {
                (btn.cy - btn.visual_r - 11.0).max(2.0)
            };
            let color = if id == self.selected {
                (0x7A, 0xE5, 0xFF, 0xFF)
            } else {
                (0xF2, 0xE6, 0xCC, 0xDD)
            };
            state.font.builder().position(lx, ly).shadow(true).color(color).draw(
                label,
                ctx,
                &state.constants,
                &mut state.texture_set,
            )?;
        }

        // Draw translucent toolbar panel.
        draw_panel(ctx, toolbar.panel, Color::new(0.05, 0.08, 0.14, 0.88), Color::new(0.95, 0.90, 0.80, 0.55), scale)?;

        // Row 1: title + selected button
        let header = format!("拖动按键调整位置  已选：{}", self.selected.label_zh());
        let hw = state.font.builder().compute_width(&header);
        let hx = toolbar.panel.left + ((toolbar.panel.right - toolbar.panel.left) - hw) * 0.5;
        state.font.builder().position(hx, toolbar.row1_y).shadow(true).color((0xFF, 0xD4, 0x8A, 0xFF)).draw(
            &header,
            ctx,
            &state.constants,
            &mut state.texture_set,
        )?;

        // Row 2: Scale & Opacity labels + values + +/- pills
        let half = (toolbar.panel.right - toolbar.panel.left) * 0.5;
        state.font.builder().position(toolbar.panel.left + 6.0, toolbar.row2_y + 2.0).shadow(true).draw(
            "大小",
            ctx,
            &state.constants,
            &mut state.texture_set,
        )?;
        let scale_pct = format!("{}%", (self.working.get(self.selected).scale * 100.0).round() as i32);
        state.font.builder().position(toolbar.scale_text_x, toolbar.row2_y + 2.0).shadow(true).draw(
            &scale_pct,
            ctx,
            &state.constants,
            &mut state.texture_set,
        )?;

        state.font.builder().position(toolbar.panel.left + half + 6.0, toolbar.row2_y + 2.0).shadow(true).draw(
            "透明",
            ctx,
            &state.constants,
            &mut state.texture_set,
        )?;
        let op_pct = format!("{}%", (self.working.opacity * 100.0).round() as i32);
        state.font.builder().position(toolbar.opacity_text_x, toolbar.row2_y + 2.0).shadow(true).draw(
            &op_pct,
            ctx,
            &state.constants,
            &mut state.texture_set,
        )?;

        for pill in [
            &toolbar.scale_minus,
            &toolbar.scale_plus,
            &toolbar.opacity_minus,
            &toolbar.opacity_plus,
            &toolbar.haptic_toggle,
            &toolbar.reset,
            &toolbar.cancel,
            &toolbar.save,
        ] {
            draw_pill(ctx, state, pill, scale)?;
        }

        Ok(())
    }
}

fn draw_panel(
    ctx: &mut Context,
    r: Rect<f32>,
    fill: Color,
    border: Color,
    scale: f32,
) -> GameResult {
    let px = Rect::new(
        (r.left * scale) as isize,
        (r.top * scale) as isize,
        (r.right * scale) as isize,
        (r.bottom * scale) as isize,
    );
    let bw = (1.0 * scale).max(1.0) as isize;
    graphics::draw_rect(ctx, px, fill)?;
    graphics::draw_rect(ctx, Rect::new(px.left, px.top, px.right, px.top + bw), border)?;
    graphics::draw_rect(ctx, Rect::new(px.left, px.bottom - bw, px.right, px.bottom), border)?;
    graphics::draw_rect(ctx, Rect::new(px.left, px.top, px.left + bw, px.bottom), border)?;
    graphics::draw_rect(ctx, Rect::new(px.right - bw, px.top, px.right, px.bottom), border)?;
    Ok(())
}

fn draw_pill(ctx: &mut Context, state: &mut SharedGameState, pill: &Pill, scale: f32) -> GameResult {
    let (fill, border, text_color) = if pill.accent {
        (
            Color::new(0.45, 0.30, 0.12, 0.95),
            Color::new(1.0, 0.80, 0.48, 0.95),
            (0xFF, 0xEC, 0xC4, 0xFF),
        )
    } else {
        (
            Color::new(0.14, 0.20, 0.30, 0.90),
            Color::new(0.88, 0.84, 0.74, 0.65),
            (0xF6, 0xEE, 0xDC, 0xFF),
        )
    };
    draw_panel(ctx, pill.rect, fill, border, scale)?;

    let tw = state.font.builder().compute_width(&pill.label);
    let tx = pill.rect.left + ((pill.rect.right - pill.rect.left) - tw) * 0.5;
    let ty = pill.rect.top + 2.0;
    state.font.builder().position(tx, ty).shadow(true).color(text_color).draw(
        &pill.label,
        ctx,
        &state.constants,
        &mut state.texture_set,
    )?;
    Ok(())
}
