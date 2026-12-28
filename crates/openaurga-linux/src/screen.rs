//! Draws decoded pictures with OpenGL.

use crate::decoder::{Layout, Picture};
use egui_glow::glow::{self, HasContext};
use openaurga_client::bars::Area;
use openaurga_ui::shape::{fit, shape};
use std::sync::Arc;

const VERTEX: &str = "
out vec2 at;
void main() {
    vec2 t = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);
    gl_Position = vec4(t * vec2(2, -2) + vec2(-1, 1), 0, 1);
    at = t;
}";

const FRAGMENT: &str = "
in vec2 at;
out vec4 color;
uniform sampler2D plane0, plane1, plane2;
uniform bool two_planes;
uniform vec4 source, limits, black, red, green, blue;
void main() {
    vec2 p = clamp(source.xy + at * source.zw, limits.xy, limits.zw);
    vec2 uv = two_planes ? texture(plane1, p).rg : vec2(texture(plane1, p).r, texture(plane2, p).r);
    vec3 c = vec3(texture(plane0, p).r, uv) - black.xyy;
    color = vec4(clamp(vec3(dot(c, red.xyz), dot(c, green.xyz), dot(c, blue.xyz)), 0.0, 1.0), 1);
}";

pub struct Screen {
    gl: Arc<glow::Context>,
    program: glow::Program,
    vertices: glow::VertexArray,
    textures: [glow::Texture; 3],
    /// The layout that the textures were made for.
    made_for: Option<Layout>,
    /// The part to show, if there is a picture.
    pub area: Option<Area>,
}

/// Rows that turn (Y, U, V) into R, G and B, and what to subtract first.
fn colours(l: &Layout) -> [[f32; 4]; 4] {
    let (kr, kb) = if l.bt601 { (0.299, 0.114) } else { (0.2126, 0.0722) };
    let kg = 1.0 - kr - kb;
    let (black, ys, cs) = if l.full_range { (0.0, 1.0, 1.0) } else { (16.0 / 255.0, 255.0 / 219.0, 255.0 / 224.0) };
    let (rv, bu) = (2.0 * (1.0 - kr) * cs, 2.0 * (1.0 - kb) * cs);
    [
        [black, 128.0 / 255.0, 0.0, 0.0],
        [ys, 0.0, rv, 0.0],
        [ys, -bu * kb / kg, -rv * kr / kg, 0.0],
        [ys, bu, 0.0, 0.0],
    ]
}

impl Screen {
    /// Needs the window's OpenGL context to be current, as do all other functions here.
    pub fn new(gl: Arc<glow::Context>) -> Result<Self, String> {
        unsafe {
            let version = if gl.version().is_embedded { "#version 300 es\nprecision highp float;" } else { "#version 330 core" };
            let program = gl.create_program()?;
            for (kind, source) in [(glow::VERTEX_SHADER, VERTEX), (glow::FRAGMENT_SHADER, FRAGMENT)] {
                let s = gl.create_shader(kind)?;
                gl.shader_source(s, &format!("{version}{source}"));
                gl.compile_shader(s);
                if !gl.get_shader_compile_status(s) {
                    return Err(gl.get_shader_info_log(s));
                }
                gl.attach_shader(program, s);
                gl.delete_shader(s);
            }
            gl.link_program(program);
            if !gl.get_program_link_status(program) {
                return Err(gl.get_program_info_log(program));
            }
            let vertices = gl.create_vertex_array()?;
            let textures = [gl.create_texture()?, gl.create_texture()?, gl.create_texture()?];
            for t in textures {
                gl.bind_texture(glow::TEXTURE_2D, Some(t));
                for (what, value) in [
                    (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
                    (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                    (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                    (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
                    (glow::TEXTURE_MAX_LEVEL, 0),
                ] {
                    gl.tex_parameter_i32(glow::TEXTURE_2D, what, value as i32);
                }
            }
            Ok(Self { gl, program, vertices, textures, made_for: None, area: None })
        }
    }

    pub fn load(&mut self, p: &Picture) {
        let gl = &self.gl;
        let l = p.layout;
        let remake = self.made_for.is_none_or(|m| (m.width, m.height, m.two_planes) != (l.width, l.height, l.two_planes));
        unsafe {
            gl.bind_buffer(glow::PIXEL_UNPACK_BUFFER, None);
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            for (i, (data, stride)) in p.planes().enumerate() {
                let (w, h) = if i == 0 { (l.width, l.height) } else { (l.width.div_ceil(2), l.height.div_ceil(2)) };
                let (inner, format, bytes) =
                    if i == 1 && l.two_planes { (glow::RG8, glow::RG, 2) } else { (glow::R8, glow::RED, 1) };
                gl.bind_texture(glow::TEXTURE_2D, Some(self.textures[i]));
                if remake {
                    let none = glow::PixelUnpackData::Slice(None);
                    gl.tex_image_2d(glow::TEXTURE_2D, 0, inner as i32, w as i32, h as i32, 0, format, glow::UNSIGNED_BYTE, none);
                }
                gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, stride / bytes);
                // The last row may end right after its last pixel.
                let size = stride as usize * (h as usize - 1) + w as usize * bytes as usize;
                let data = glow::PixelUnpackData::Slice(Some(std::slice::from_raw_parts(data, size)));
                gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, w as i32, h as i32, format, glow::UNSIGNED_BYTE, data);
            }
            // Others that use this context expect the usual value.
            gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, 0);
        }
        self.made_for = Some(l);
        self.area = Some(p.area);
    }

    /// Draws the picture in its shape onto black, in a window of this size.
    pub fn draw(&self, shape_choice: u32, size: (u32, u32)) {
        let gl = &self.gl;
        unsafe {
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::BLEND);
            gl.viewport(0, 0, size.0 as i32, size.1 as i32);
            gl.clear_color(0.0, 0.0, 0.0, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
            let (Some(l), Some(a)) = (self.made_for, self.area) else { return };
            let (x, y, w, h) = fit(shape(shape_choice as usize, (a.w as u32, a.h as u32)), size);
            // OpenGL counts rows from the bottom.
            gl.viewport(x as i32, (size.1 as f32 - y - h) as i32, w as i32, h as i32);
            gl.use_program(Some(self.program));
            gl.bind_vertex_array(Some(self.vertices));
            for (i, t) in self.textures.iter().enumerate() {
                gl.active_texture(glow::TEXTURE0 + i as u32);
                gl.bind_texture(glow::TEXTURE_2D, Some(*t));
                gl.uniform_1_i32(gl.get_uniform_location(self.program, &format!("plane{i}")).as_ref(), i as i32);
            }
            gl.active_texture(glow::TEXTURE0);
            gl.uniform_1_i32(gl.get_uniform_location(self.program, "two_planes").as_ref(), l.two_planes.into());
            let (pw, ph) = (l.width as f32, l.height as f32);
            let (ax, ay, aw, ah) = (a.x as f32, a.y as f32, a.w as f32, a.h as f32);
            let source = [ax / pw, ay / ph, aw / pw, ah / ph];
            // The limits keep smoothing from mixing in what lies outside the area.
            let limits = [(ax + 1.0) / pw, (ay + 1.0) / ph, (ax + aw - 1.0) / pw, (ay + ah - 1.0) / ph];
            let [black, red, green, blue] = colours(&l);
            for (name, v) in
                [("source", source), ("limits", limits), ("black", black), ("red", red), ("green", green), ("blue", blue)]
            {
                gl.uniform_4_f32_slice(gl.get_uniform_location(self.program, name).as_ref(), &v);
            }
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_vertex_array(None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn white_and_black() {
        for bt601 in [false, true] {
            let c = colours(&Layout { bt601, ..Default::default() });
            for (y, want) in [(235.0 / 255.0, 1.0), (16.0 / 255.0, 0.0)] {
                for row in &c[1..] {
                    assert!((row[0] * (y - c[0][0]) - want as f32).abs() < 1e-5);
                }
            }
        }
    }

    /// Draws without a display. Skipped where not even that works.
    #[test]
    fn both_arrangements_show_the_right_colours() {
        use sdl3_sys::everything::*;
        unsafe {
            SDL_SetHint(SDL_HINT_VIDEO_DRIVER, c"offscreen".as_ptr());
            SDL_GL_SetAttribute(SDL_GL_CONTEXT_PROFILE_MASK, SDL_GL_CONTEXT_PROFILE_CORE.0 as i32);
            SDL_GL_SetAttribute(SDL_GL_CONTEXT_MAJOR_VERSION, 3);
            SDL_GL_SetAttribute(SDL_GL_CONTEXT_MINOR_VERSION, 3);
            SDL_Init(SDL_INIT_VIDEO);
            let window = SDL_CreateWindow(c"test".as_ptr(), 100, 100, SDL_WINDOW_OPENGL);
            if window.is_null() || SDL_GL_CreateContext(window).is_null() {
                return eprintln!("skipped: {}", crate::sdl_error());
            }
            let find = |name: &std::ffi::CStr| SDL_GL_GetProcAddress(name.as_ptr()).map_or(std::ptr::null(), |f| f as *const _);
            let gl = Arc::new(glow::Context::from_loader_function_cstr(find));
            let mut screen = Screen::new(gl.clone()).unwrap();
            for two_planes in [true, false, true] {
                // Pure red, green and blue in BT.709.
                for (yuv, rgb) in [((63, 102, 240), [255, 0, 0]), ((173, 42, 26), [0, 255, 0]), ((32, 240, 118), [0, 0, 255])] {
                    let size = if two_planes { (64, 32) } else { (128, 64) };
                    screen.load(&Picture::of_one_colour(size.0, size.1, two_planes, yuv));
                    screen.draw(0, (100, 100));
                    let read = |x, y| {
                        let mut p = [0u8; 4];
                        let to = glow::PixelPackData::Slice(Some(&mut p));
                        gl.read_pixels(x, y, 1, 1, glow::RGBA, glow::UNSIGNED_BYTE, to);
                        [p[0], p[1], p[2]]
                    };
                    for at in [(1, 50), (50, 50), (98, 50), (50, 27), (50, 72)] {
                        let got = read(at.0, at.1);
                        let close = got.iter().zip(rgb).all(|(a, b): (&u8, u8)| a.abs_diff(b) <= 4);
                        assert!(close, "{got:?} instead of {rgb:?} at {at:?}, two planes: {two_planes}");
                    }
                    assert_eq!(read(50, 10), [0, 0, 0]);
                    assert_eq!(read(50, 90), [0, 0, 0]);
                }
            }
        }
    }
}
