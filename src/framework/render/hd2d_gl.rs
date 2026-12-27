use glow::HasContext;
use glow::PixelUnpackData;

use crate::graphics::hd2d::{HD2D_MAX_LIGHTS, HD2D_MAX_SHADOWS, Hd2dFrameParams, Hd2dQuality};

struct OffscreenTarget {
    fbo: glow::Framebuffer,
    tex: glow::Texture,
    width: u32,
    height: u32,
}

impl OffscreenTarget {
    unsafe fn new(gl: &glow::Context, width: u32, height: u32) -> Result<Self, String> {
        let w = width.max(1);
        let h = height.max(1);
        let tex = gl.create_texture().map_err(|e| format!("create_texture: {e}"))?;
        gl.bind_texture(glow::TEXTURE_2D, Some(tex));
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::RGBA8 as i32,
            w as i32,
            h as i32,
            0,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            PixelUnpackData::Slice(None),
        );

        let fbo = gl.create_framebuffer().map_err(|e| format!("create_framebuffer: {e}"))?;
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
        gl.framebuffer_texture_2d(
            glow::FRAMEBUFFER,
            glow::COLOR_ATTACHMENT0,
            glow::TEXTURE_2D,
            Some(tex),
            0,
        );
        let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
        gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        gl.bind_texture(glow::TEXTURE_2D, None);

        if status != glow::FRAMEBUFFER_COMPLETE {
            gl.delete_framebuffer(fbo);
            gl.delete_texture(tex);
            return Err(format!("FBO incomplete (status=0x{status:x}) for {w}x{h}"));
        }

        Ok(Self { fbo, tex, width: w, height: h })
    }

    unsafe fn destroy(self, gl: &glow::Context) {
        gl.delete_framebuffer(self.fbo);
        gl.delete_texture(self.tex);
    }
}

struct GlProgram {
    id: glow::Program,
}

impl GlProgram {
    unsafe fn compile(gl: &glow::Context, is_es: bool, name: &str, frag_body: &str) -> Result<Self, String> {
        let header = if is_es {
            "#version 300 es\nprecision highp float;\nprecision highp int;\n"
        } else {
            "#version 330 core\n"
        };

        let vert_src = format!("{header}{FULLSCREEN_VERT_BODY}");
        let frag_src = format!("{header}{frag_body}");

        let vs = gl.create_shader(glow::VERTEX_SHADER).map_err(|e| format!("{name} vs: {e}"))?;
        gl.shader_source(vs, &vert_src);
        gl.compile_shader(vs);
        if !gl.get_shader_compile_status(vs) {
            let log = gl.get_shader_info_log(vs);
            gl.delete_shader(vs);
            return Err(format!("{name} vertex shader compile failed: {log}"));
        }

        let fs = gl.create_shader(glow::FRAGMENT_SHADER).map_err(|e| format!("{name} fs: {e}"))?;
        gl.shader_source(fs, &frag_src);
        gl.compile_shader(fs);
        if !gl.get_shader_compile_status(fs) {
            let log = gl.get_shader_info_log(fs);
            gl.delete_shader(vs);
            gl.delete_shader(fs);
            return Err(format!("{name} fragment shader compile failed: {log}"));
        }

        let prog = gl.create_program().map_err(|e| format!("{name} prog: {e}"))?;
        gl.attach_shader(prog, vs);
        gl.attach_shader(prog, fs);
        gl.link_program(prog);
        gl.delete_shader(vs);
        gl.delete_shader(fs);

        if !gl.get_program_link_status(prog) {
            let log = gl.get_program_info_log(prog);
            gl.delete_program(prog);
            return Err(format!("{name} program link failed: {log}"));
        }

        Ok(Self { id: prog })
    }
}

struct FboPool {
    post_w: u32,
    post_h: u32,
    quality: Hd2dQuality,
    post_a: OffscreenTarget,
    bloom_0: OffscreenTarget,
    bloom_1: OffscreenTarget,
    bloom_2: Option<OffscreenTarget>,
}

impl FboPool {
    unsafe fn new(gl: &glow::Context, post_w: u32, post_h: u32, quality: Hd2dQuality) -> Result<Self, String> {
        let b0_w = (post_w / 2).max(1);
        let b0_h = (post_h / 2).max(1);
        let b1_w = (post_w / 4).max(1);
        let b1_h = (post_h / 4).max(1);
        let b2_w = (post_w / 8).max(1);
        let b2_h = (post_h / 8).max(1);

        let post_a = OffscreenTarget::new(gl, post_w, post_h)?;
        let bloom_0 = OffscreenTarget::new(gl, b0_w, b0_h)?;
        let bloom_1 = OffscreenTarget::new(gl, b1_w, b1_h)?;
        let bloom_2 = if quality == Hd2dQuality::High {
            Some(OffscreenTarget::new(gl, b2_w, b2_h)?)
        } else {
            None
        };

        Ok(Self { post_w, post_h, quality, post_a, bloom_0, bloom_1, bloom_2 })
    }

    unsafe fn destroy(self, gl: &glow::Context) {
        self.post_a.destroy(gl);
        self.bloom_0.destroy(gl);
        self.bloom_1.destroy(gl);
        if let Some(b2) = self.bloom_2 {
            b2.destroy(gl);
        }
    }
}

pub struct Hd2dGlPipeline {
    vao: glow::VertexArray,
    pass1_light_fog: GlProgram,
    pass2_bloom_extract: GlProgram,
    pass3_kawase_down: GlProgram,
    pass4_kawase_up: GlProgram,
    pass6_composite: GlProgram,
    pool: Option<FboPool>,
}

impl Hd2dGlPipeline {
    pub unsafe fn new(gl: &glow::Context) -> Result<Self, String> {
        let is_es = gl.version().is_embedded;
        let vao = gl.create_vertex_array().map_err(|e| format!("create_vertex_array: {e}"))?;

        let pass1_light_fog = GlProgram::compile(gl, is_es, "hd2d_pass1_light_fog", PASS1_LIGHT_FOG_FRAG)?;
        let pass2_bloom_extract = GlProgram::compile(gl, is_es, "hd2d_pass2_bloom_extract", PASS2_BLOOM_EXTRACT_FRAG)?;
        let pass3_kawase_down = GlProgram::compile(gl, is_es, "hd2d_pass3_kawase_down", PASS3_KAWASE_DOWN_FRAG)?;
        let pass4_kawase_up = GlProgram::compile(gl, is_es, "hd2d_pass4_kawase_up", PASS4_KAWASE_UP_FRAG)?;
        let pass6_composite = GlProgram::compile(gl, is_es, "hd2d_pass6_composite", PASS6_COMPOSITE_FRAG)?;

        log::info!("HD-2D GLES 3.0 Step 2.6 pipeline initialized (lighting + bloom, no god-rays, no tilt-shift).");

        Ok(Self {
            vao,
            pass1_light_fog,
            pass2_bloom_extract,
            pass3_kawase_down,
            pass4_kawase_up,
            pass6_composite,
            pool: None,
        })
    }

    pub unsafe fn destroy(&mut self, gl: &glow::Context) {
        if let Some(pool) = self.pool.take() {
            pool.destroy(gl);
        }
        gl.delete_vertex_array(self.vao);
        gl.delete_program(self.pass1_light_fog.id);
        gl.delete_program(self.pass2_bloom_extract.id);
        gl.delete_program(self.pass3_kawase_down.id);
        gl.delete_program(self.pass4_kawase_up.id);
        gl.delete_program(self.pass6_composite.id);
    }

    unsafe fn ensure_pool(
        &mut self,
        gl: &glow::Context,
        vp_w: u32,
        vp_h: u32,
        quality: Hd2dQuality,
    ) -> Result<&FboPool, String> {
        let target_h = match quality {
            Hd2dQuality::High => vp_h.min(1080).max(1),
            Hd2dQuality::Medium => ((vp_h * 3) / 4).min(810).max(1),
            Hd2dQuality::Off => vp_h.max(1),
        };
        let target_w = ((vp_w as u64 * target_h as u64) / (vp_h.max(1) as u64)).max(1) as u32;

        let needs_rebuild = match &self.pool {
            Some(p) => p.post_w != target_w || p.post_h != target_h || p.quality != quality,
            None => true,
        };

        if needs_rebuild {
            if let Some(old) = self.pool.take() {
                old.destroy(gl);
            }
            let new_pool = FboPool::new(gl, target_w, target_h, quality)?;
            log::info!(
                "HD-2D: allocated dynamic widescreen FBO pool {}x{} (quality={:?})",
                target_w,
                target_h,
                quality
            );
            self.pool = Some(new_pool);
        }

        Ok(self.pool.as_ref().unwrap())
    }

    pub unsafe fn render(
        &mut self,
        gl: &glow::Context,
        surf_texture: glow::Texture,
        surf_size: (u32, u32),
        render_fbo: Option<glow::Framebuffer>,
        window_size: (u32, u32),
        output_viewport: (i32, i32, i32, i32),
        params: &Hd2dFrameParams,
    ) -> Result<(), String> {
        let (vx, vy, vw, vh) = output_viewport;
        if vw <= 0 || vh <= 0 {
            return Ok(());
        }

        let aspect = (vw as f32) / (vh.max(1) as f32);
        let quality = params.quality;
        let preset = &params.preset;
        let is_high = quality == Hd2dQuality::High;

        self.ensure_pool(gl, vw as u32, vh as u32, quality)?;
        let pool = self.pool.as_ref().unwrap();

        gl.disable(glow::SCISSOR_TEST);
        gl.disable(glow::BLEND);
        gl.disable(glow::DEPTH_TEST);
        gl.bind_vertex_array(Some(self.vao));

        // Pass 1: sharp pixels + dynamic lights + subtle contact shadows + cave fog.
        // Narrow-stage margins are already a clean matte frame in the scene texture.
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(pool.post_a.fbo));
        gl.viewport(0, 0, pool.post_a.width as i32, pool.post_a.height as i32);
        gl.use_program(Some(self.pass1_light_fog.id));

        gl.active_texture(glow::TEXTURE0);
        gl.bind_texture(glow::TEXTURE_2D, Some(surf_texture));
        if let Some(loc) = gl.get_uniform_location(self.pass1_light_fog.id, "u_scene") {
            gl.uniform_1_i32(Some(&loc), 0);
        }
        if let Some(loc) = gl.get_uniform_location(self.pass1_light_fog.id, "u_scene_size") {
            gl.uniform_2_f32(Some(&loc), surf_size.0.max(1) as f32, surf_size.1.max(1) as f32);
        }
        if let Some(loc) = gl.get_uniform_location(self.pass1_light_fog.id, "u_aspect") {
            gl.uniform_1_f32(Some(&loc), aspect);
        }
        if let Some(loc) = gl.get_uniform_location(self.pass1_light_fog.id, "u_time") {
            gl.uniform_1_f32(Some(&loc), params.time_sec);
        }
        if let Some(loc) = gl.get_uniform_location(self.pass1_light_fog.id, "u_stage_uv_rect") {
            let r = params.stage_uv_rect;
            gl.uniform_4_f32(Some(&loc), r[0], r[1], r[2], r[3]);
        }
        if let Some(loc) = gl.get_uniform_location(self.pass1_light_fog.id, "u_ambient_rgb") {
            gl.uniform_3_f32(Some(&loc), preset.ambient_rgb[0], preset.ambient_rgb[1], preset.ambient_rgb[2]);
        }
        if let Some(loc) = gl.get_uniform_location(self.pass1_light_fog.id, "u_min_light_floor") {
            gl.uniform_1_f32(Some(&loc), preset.min_light_floor);
        }
        if let Some(loc) = gl.get_uniform_location(self.pass1_light_fog.id, "u_fog_rgb") {
            gl.uniform_3_f32(Some(&loc), preset.fog_rgb[0], preset.fog_rgb[1], preset.fog_rgb[2]);
        }
        if let Some(loc) = gl.get_uniform_location(self.pass1_light_fog.id, "u_fog_params") {
            gl.uniform_3_f32(Some(&loc), preset.fog_density, preset.fog_top, preset.fog_bottom);
        }
        if let Some(loc) = gl.get_uniform_location(self.pass1_light_fog.id, "u_light_scale") {
            gl.uniform_1_f32(Some(&loc), if is_high { 1.0 } else { 0.72 });
        }

        let shadow_count = params.shadows.len().min(HD2D_MAX_SHADOWS);
        let mut shadow_arr = [0.0f32; HD2D_MAX_SHADOWS * 4];
        for (i, s) in params.shadows.iter().take(shadow_count).enumerate() {
            shadow_arr[i * 4] = s[0];
            shadow_arr[i * 4 + 1] = s[1];
            shadow_arr[i * 4 + 2] = s[2];
            shadow_arr[i * 4 + 3] = s[3] * 0.72;
        }
        if let Some(loc) = gl.get_uniform_location(self.pass1_light_fog.id, "u_shadow_count") {
            gl.uniform_1_i32(Some(&loc), shadow_count as i32);
        }
        if let Some(loc) = gl.get_uniform_location(self.pass1_light_fog.id, "u_shadows") {
            gl.uniform_4_f32_slice(Some(&loc), &shadow_arr);
        }

        let light_count = params.lights.len().min(HD2D_MAX_LIGHTS);
        let mut pos_rad = [0.0f32; HD2D_MAX_LIGHTS * 4];
        let mut col_int = [0.0f32; HD2D_MAX_LIGHTS * 4];
        for (i, l) in params.lights.iter().take(light_count).enumerate() {
            pos_rad[i * 4] = l.uv[0];
            pos_rad[i * 4 + 1] = l.uv[1];
            pos_rad[i * 4 + 2] = l.radius_uv_y.max(0.01);
            pos_rad[i * 4 + 3] = 0.0;
            col_int[i * 4] = l.color[0];
            col_int[i * 4 + 1] = l.color[1];
            col_int[i * 4 + 2] = l.color[2];
            col_int[i * 4 + 3] = l.intensity;
        }
        if let Some(loc) = gl.get_uniform_location(self.pass1_light_fog.id, "u_light_count") {
            gl.uniform_1_i32(Some(&loc), light_count as i32);
        }
        if let Some(loc) = gl.get_uniform_location(self.pass1_light_fog.id, "u_light_pos_rad") {
            gl.uniform_4_f32_slice(Some(&loc), &pos_rad);
        }
        if let Some(loc) = gl.get_uniform_location(self.pass1_light_fog.id, "u_light_col_int") {
            gl.uniform_4_f32_slice(Some(&loc), &col_int);
        }
        gl.draw_arrays(glow::TRIANGLES, 0, 3);

        // Bloom extract
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(pool.bloom_0.fbo));
        gl.viewport(0, 0, pool.bloom_0.width as i32, pool.bloom_0.height as i32);
        gl.use_program(Some(self.pass2_bloom_extract.id));
        gl.active_texture(glow::TEXTURE0);
        gl.bind_texture(glow::TEXTURE_2D, Some(pool.post_a.tex));
        if let Some(loc) = gl.get_uniform_location(self.pass2_bloom_extract.id, "u_src") {
            gl.uniform_1_i32(Some(&loc), 0);
        }
        if let Some(loc) = gl.get_uniform_location(self.pass2_bloom_extract.id, "u_threshold") {
            gl.uniform_1_f32(Some(&loc), 0.90);
        }
        gl.draw_arrays(glow::TRIANGLES, 0, 3);

        gl.use_program(Some(self.pass3_kawase_down.id));
        self.run_kawase(gl, self.pass3_kawase_down.id, &pool.bloom_0, &pool.bloom_1, 1.15);
        if let Some(b2) = &pool.bloom_2 {
            self.run_kawase(gl, self.pass3_kawase_down.id, &pool.bloom_1, b2, 1.15);
        }

        gl.use_program(Some(self.pass4_kawase_up.id));
        if let Some(b2) = &pool.bloom_2 {
            self.run_kawase(gl, self.pass4_kawase_up.id, b2, &pool.bloom_1, 1.15);
        }
        self.run_kawase(gl, self.pass4_kawase_up.id, &pool.bloom_1, &pool.bloom_0, 1.15);

        // Composite: sharp scene + bloom + grading. No tilt-shift.
        gl.bind_framebuffer(glow::FRAMEBUFFER, render_fbo);
        gl.viewport(0, 0, window_size.0 as i32, window_size.1 as i32);
        gl.clear_color(0.0, 0.0, 0.0, 1.0);
        gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);

        gl.viewport(vx, vy, vw, vh);
        gl.use_program(Some(self.pass6_composite.id));

        gl.active_texture(glow::TEXTURE0);
        gl.bind_texture(glow::TEXTURE_2D, Some(pool.post_a.tex));
        gl.active_texture(glow::TEXTURE1);
        gl.bind_texture(glow::TEXTURE_2D, Some(pool.bloom_0.tex));

        if let Some(loc) = gl.get_uniform_location(self.pass6_composite.id, "u_sharp") {
            gl.uniform_1_i32(Some(&loc), 0);
        }
        if let Some(loc) = gl.get_uniform_location(self.pass6_composite.id, "u_bloom") {
            gl.uniform_1_i32(Some(&loc), 1);
        }
        if let Some(loc) = gl.get_uniform_location(self.pass6_composite.id, "u_stage_uv_rect") {
            let r = params.stage_uv_rect;
            gl.uniform_4_f32(Some(&loc), r[0], r[1], r[2], r[3]);
        }
        if let Some(loc) = gl.get_uniform_location(self.pass6_composite.id, "u_bloom_intensity") {
            let bi = if is_high { 0.26 } else { 0.15 };
            gl.uniform_1_f32(Some(&loc), bi);
        }
        if let Some(loc) = gl.get_uniform_location(self.pass6_composite.id, "u_shadow_tint") {
            gl.uniform_3_f32(Some(&loc), preset.shadow_tint[0], preset.shadow_tint[1], preset.shadow_tint[2]);
        }
        if let Some(loc) = gl.get_uniform_location(self.pass6_composite.id, "u_highlight_tint") {
            gl.uniform_3_f32(
                Some(&loc),
                preset.highlight_tint[0],
                preset.highlight_tint[1],
                preset.highlight_tint[2],
            );
        }
        if let Some(loc) = gl.get_uniform_location(self.pass6_composite.id, "u_grade_vignette") {
            gl.uniform_2_f32(Some(&loc), preset.split_strength * 0.18, (preset.vignette * 0.18).min(0.08));
        }
        gl.draw_arrays(glow::TRIANGLES, 0, 3);

        gl.active_texture(glow::TEXTURE1);
        gl.bind_texture(glow::TEXTURE_2D, None);
        gl.active_texture(glow::TEXTURE0);
        gl.bind_texture(glow::TEXTURE_2D, None);
        gl.bind_vertex_array(None);
        gl.enable(glow::BLEND);
        gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);

        Ok(())
    }

    unsafe fn run_kawase(
        &self,
        gl: &glow::Context,
        prog: glow::Program,
        src: &OffscreenTarget,
        dst: &OffscreenTarget,
        offset: f32,
    ) {
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(dst.fbo));
        gl.viewport(0, 0, dst.width as i32, dst.height as i32);
        gl.active_texture(glow::TEXTURE0);
        gl.bind_texture(glow::TEXTURE_2D, Some(src.tex));
        if let Some(loc) = gl.get_uniform_location(prog, "u_src") {
            gl.uniform_1_i32(Some(&loc), 0);
        }
        if let Some(loc) = gl.get_uniform_location(prog, "u_halfpixel") {
            gl.uniform_2_f32(Some(&loc), 0.5 / (src.width as f32), 0.5 / (src.height as f32));
        }
        if let Some(loc) = gl.get_uniform_location(prog, "u_offset") {
            gl.uniform_1_f32(Some(&loc), offset);
        }
        gl.draw_arrays(glow::TRIANGLES, 0, 3);
    }
}

pub const FULLSCREEN_VERT_BODY: &str = r#"
out vec2 v_uv;

void main() {
    vec2 pos = vec2(
        (gl_VertexID == 1) ? 3.0 : -1.0,
        (gl_VertexID == 2) ? 3.0 : -1.0
    );
    v_uv = pos * 0.5 + 0.5;
    gl_Position = vec4(pos, 0.0, 1.0);
}
"#;

pub const PASS1_LIGHT_FOG_FRAG: &str = r#"
in vec2 v_uv;
out vec4 fragColor;

uniform sampler2D u_scene;
uniform vec2 u_scene_size;
uniform float u_aspect;
uniform float u_time;
uniform vec4 u_stage_uv_rect;
uniform vec3 u_ambient_rgb;
uniform float u_min_light_floor;
uniform vec3 u_fog_rgb;
uniform vec3 u_fog_params;
uniform float u_light_scale;

uniform int u_shadow_count;
uniform vec4 u_shadows[12];

uniform int u_light_count;
uniform vec4 u_light_pos_rad[32];
uniform vec4 u_light_col_int[32];

float getLuma(vec3 c) {
    return dot(c, vec3(0.299, 0.587, 0.114));
}

vec4 sampleSharpBilinear(sampler2D tex, vec2 uv, vec2 texSize) {
    vec2 texel = uv * texSize;
    vec2 nearest = floor(texel) + 0.5;
    vec2 dist = texel - nearest;
    vec2 aa = max(fwidth(texel), vec2(0.0001));
    vec2 sharp = clamp(dist / aa, -0.5, 0.5);
    return texture(tex, (nearest + sharp) / texSize);
}

void main() {
    vec2 sMin = u_stage_uv_rect.xy;
    vec2 sMax = u_stage_uv_rect.zw;
    bool outside = v_uv.x < sMin.x || v_uv.x > sMax.x || v_uv.y < sMin.y || v_uv.y > sMax.y;
    vec4 scene = sampleSharpBilinear(u_scene, v_uv, u_scene_size);
    if (outside) {
        // Keep the CPU-drawn matte frame untouched: no lighting, no stretched edge samples.
        fragColor = vec4(scene.rgb, 1.0);
        return;
    }

    vec3 glow = vec3(0.0);
    for (int i = 0; i < 32; i++) {
        if (i >= u_light_count) {
            break;
        }
        vec4 pr = u_light_pos_rad[i];
        vec4 ci = u_light_col_int[i];
        vec2 delta = v_uv - pr.xy;
        delta.x *= u_aspect;
        float distNorm = length(delta) / max(pr.z, 0.005);
        if (distNorm < 1.0) {
            float fall = pow(clamp(1.0 - distNorm, 0.0, 1.0), 2.2);
            glow += ci.rgb * (ci.a * fall * u_light_scale);
        }
    }

    float contactShadow = 1.0;
    for (int i = 0; i < 12; i++) {
        if (i >= u_shadow_count) {
            break;
        }
        vec4 sh = u_shadows[i];
        vec2 d = v_uv - sh.xy;
        d.x *= u_aspect * 0.62;
        d.y *= 1.85;
        float dn = length(d) / max(sh.z, 0.01);
        if (dn < 1.0) {
            float s = (1.0 - dn * dn);
            contactShadow *= (1.0 - sh.w * s * s);
        }
    }

    // Base exposure stays at ~1.0 so foreground pixels match original Cave Story brightness.
    vec3 base = scene.rgb * max(u_ambient_rgb, vec3(u_min_light_floor)) * contactShadow;
    // Screen-like, energy-conserving glow: lifts dark areas, never blows bright sprites to white.
    vec3 lit = base + glow * (vec3(1.0) - base * 0.65);
    lit = clamp(lit, vec3(0.0), vec3(1.35));

    float screenY = 1.0 - v_uv.y;
    float fogDensity = u_fog_params.x * 0.28;
    float fogTop = u_fog_params.y;
    float fogBottom = max(u_fog_params.z, fogTop + 0.05);
    float drift = 0.03 * sin(v_uv.x * 7.0 + u_time * 0.35);
    float fogBand = smoothstep(fogTop, fogBottom, clamp(screenY + drift, 0.0, 1.0));
    float sceneLuma = getLuma(scene.rgb);
    float fogMask = fogBand * fogDensity * smoothstep(0.01, 0.08, sceneLuma);
    vec3 finalRgb = mix(lit, u_fog_rgb, clamp(fogMask, 0.0, 0.12));

    fragColor = vec4(finalRgb, 1.0);
}
"#;

pub const PASS2_BLOOM_EXTRACT_FRAG: &str = r#"
in vec2 v_uv;
out vec4 fragColor;

uniform sampler2D u_src;
uniform float u_threshold;

void main() {
    vec3 c = texture(u_src, v_uv).rgb;
    float luma = dot(c, vec3(0.2126, 0.7152, 0.0722));
    float knee = 0.16;
    float soft = clamp((luma - (u_threshold - knee)) / (2.0 * knee), 0.0, 1.0);
    soft = soft * soft * (3.0 - 2.0 * soft);
    float contrib = max(luma - u_threshold, 0.0) + soft * knee * 0.35;
    vec3 bloom = c * (contrib / max(luma, 0.0001));
    bloom *= vec3(1.08, 0.98, 0.86);
    fragColor = vec4(bloom, 1.0);
}
"#;

pub const PASS3_KAWASE_DOWN_FRAG: &str = r#"
in vec2 v_uv;
out vec4 fragColor;

uniform sampler2D u_src;
uniform vec2 u_halfpixel;
uniform float u_offset;

void main() {
    vec2 o = u_halfpixel * u_offset;
    vec3 sum = texture(u_src, v_uv).rgb * 4.0;
    sum += texture(u_src, v_uv - o).rgb;
    sum += texture(u_src, v_uv + o).rgb;
    sum += texture(u_src, v_uv + vec2(o.x, -o.y)).rgb;
    sum += texture(u_src, v_uv + vec2(-o.x, o.y)).rgb;
    fragColor = vec4(sum / 8.0, 1.0);
}
"#;

pub const PASS4_KAWASE_UP_FRAG: &str = r#"
in vec2 v_uv;
out vec4 fragColor;

uniform sampler2D u_src;
uniform vec2 u_halfpixel;
uniform float u_offset;

void main() {
    vec2 o = u_halfpixel * u_offset;
    vec3 sum = vec3(0.0);
    sum += texture(u_src, v_uv + vec2(-o.x * 2.0, 0.0)).rgb;
    sum += texture(u_src, v_uv + vec2(-o.x, o.y)).rgb * 2.0;
    sum += texture(u_src, v_uv + vec2(0.0, o.y * 2.0)).rgb;
    sum += texture(u_src, v_uv + vec2(o.x, o.y)).rgb * 2.0;
    sum += texture(u_src, v_uv + vec2(o.x * 2.0, 0.0)).rgb;
    sum += texture(u_src, v_uv + vec2(o.x, -o.y)).rgb * 2.0;
    sum += texture(u_src, v_uv + vec2(0.0, -o.y * 2.0)).rgb;
    sum += texture(u_src, v_uv + vec2(-o.x, -o.y)).rgb * 2.0;
    fragColor = vec4(sum / 12.0, 1.0);
}
"#;

pub const PASS6_COMPOSITE_FRAG: &str = r#"
in vec2 v_uv;
out vec4 fragColor;

uniform sampler2D u_sharp;
uniform sampler2D u_bloom;
uniform vec4 u_stage_uv_rect;
uniform float u_bloom_intensity;
uniform vec3 u_shadow_tint;
uniform vec3 u_highlight_tint;
uniform vec2 u_grade_vignette;

vec3 acesToneMap(vec3 x) {
    const float a = 2.51;
    const float b = 0.03;
    const float c = 2.43;
    const float d = 0.59;
    const float e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), 0.0, 1.0);
}

void main() {
    vec3 sharp = texture(u_sharp, v_uv).rgb;
    vec2 sMin = u_stage_uv_rect.xy;
    vec2 sMax = u_stage_uv_rect.zw;
    bool outside = v_uv.x < sMin.x || v_uv.x > sMax.x || v_uv.y < sMin.y || v_uv.y > sMax.y;
    if (outside) {
        fragColor = vec4(sharp, 1.0);
        return;
    }

    vec3 bloom = texture(u_bloom, v_uv).rgb;
    vec3 color = sharp + bloom * u_bloom_intensity;

    float luma = dot(color, vec3(0.2126, 0.7152, 0.0722));
    vec3 gradeTint = mix(u_shadow_tint, u_highlight_tint, smoothstep(0.18, 0.78, luma));
    color = mix(color, color * gradeTint, u_grade_vignette.x);

    // Keep normal pixel brightness 1:1; only compress HDR highlights above 0.90.
    vec3 over = max(color - vec3(0.90), vec3(0.0));
    color = min(color, vec3(0.90)) + over / (vec3(1.0) + over * 1.8);

    vec2 vigPos = (v_uv - 0.5) * vec2(1.55, 2.0);
    float vig = 1.0 - smoothstep(0.62, 1.42, length(vigPos)) * u_grade_vignette.y;
    color *= vig;

    fragColor = vec4(color, 1.0);
}
"#;
