//! Libmpv video rendering on the UI's OpenGL context.
use crate::mpv::{Core, GlFbo, GlInit, RenderParam};
use eframe::{
    egui,
    glow::{self, HasContext},
};
use std::{
    ffi::{c_char, c_void},
    ptr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
struct Wake {
    ctx: egui::Context,
    dirty: Arc<AtomicBool>,
    visible: Arc<AtomicBool>,
}
pub struct Video {
    core: Arc<Core>,
    context: *mut c_void,
    texture: glow::Texture,
    fbo: glow::Framebuffer,
    size: [i32; 2],
    dirty: Arc<AtomicBool>,
    visible: Arc<AtomicBool>,
    wake: Option<Box<Wake>>,
    texture_id: Option<egui::TextureId>,
}
// Every GL/render operation is on the eframe GL thread. Mutex only satisfies
// egui's Send+Sync paint container; it never spans libmpv client API calls.
unsafe impl Send for Video {}
unsafe extern "C" fn on_frame(data: *mut c_void) {
    if data.is_null() {
        return;
    }
    let wake = unsafe { &*(data as *const Wake) };
    wake.dirty.store(true, Ordering::Release);
    if wake.visible.load(Ordering::Acquire) {
        wake.ctx.request_repaint();
    }
}
#[cfg(windows)]
unsafe extern "C" fn get_proc(_: *mut c_void, name: *const c_char) -> *mut c_void {
    use windows_sys::Win32::{
        Graphics::OpenGL::wglGetProcAddress,
        System::LibraryLoader::{GetModuleHandleW, GetProcAddress},
    };
    unsafe {
        let address = wglGetProcAddress(name.cast()).map_or(ptr::null_mut(), |p| p as *mut c_void);
        let value = address as isize;
        if !address.is_null() && ![-1, 1, 2, 3].contains(&value) {
            return address;
        }
        let library: Vec<u16> = "opengl32.dll\0".encode_utf16().collect();
        let module = GetModuleHandleW(library.as_ptr());
        if module.is_null() {
            ptr::null_mut()
        } else {
            GetProcAddress(module, name.cast()).map_or(ptr::null_mut(), |p| p as *mut c_void)
        }
    }
}
#[cfg(not(windows))]
unsafe extern "C" fn get_proc(_: *mut c_void, _: *const c_char) -> *mut c_void {
    ptr::null_mut()
}
impl Video {
    pub fn new(core: Arc<Core>, gl: &glow::Context, ctx: egui::Context) -> Result<Self, String> {
        let mut init = GlInit {
            get_proc,
            context: ptr::null_mut(),
        };
        let mut parameters = [
            RenderParam {
                kind: 1,
                data: c"opengl".as_ptr() as *mut c_void,
            },
            RenderParam {
                kind: 2,
                data: (&mut init as *mut GlInit).cast(),
            },
            RenderParam {
                kind: 0,
                data: ptr::null_mut(),
            },
        ];
        let mut context = ptr::null_mut();
        core.check(unsafe {
            (core.api.render_create)(&mut context, core.handle, parameters.as_mut_ptr())
        })?;
        let resources = unsafe { (gl.create_texture(), gl.create_framebuffer()) };
        let (texture, fbo) = match resources {
            (Ok(texture), Ok(fbo)) => (texture, fbo),
            (texture, fbo) => {
                unsafe {
                    if let Ok(texture) = texture {
                        gl.delete_texture(texture);
                    }
                    if let Ok(fbo) = fbo {
                        gl.delete_framebuffer(fbo);
                    }
                    (core.api.render_free)(context);
                }
                return Err("Could not allocate the video surface".into());
            }
        };
        let dirty = Arc::new(AtomicBool::new(true));
        let visible = Arc::new(AtomicBool::new(true));
        let mut wake = Box::new(Wake {
            ctx,
            dirty: dirty.clone(),
            visible: visible.clone(),
        });
        unsafe {
            (core.api.render_callback)(context, Some(on_frame), (&mut *wake as *mut Wake).cast());
        }
        Ok(Self {
            core,
            context,
            texture,
            fbo,
            size: [0, 0],
            dirty,
            visible,
            wake: Some(wake),
            texture_id: None,
        })
    }
    pub fn register(&mut self, frame: &mut eframe::Frame) -> egui::TextureId {
        *self
            .texture_id
            .get_or_insert_with(|| frame.register_native_glow_texture(self.texture))
    }
    pub fn set_visible(&self, visible: bool) {
        self.visible.store(visible, Ordering::Release);
    }
    pub fn skip_paint(video: &Arc<Mutex<Self>>, ui: &egui::Ui) {
        let renderer = video.clone();
        ui.painter().add(egui::PaintCallback {
            rect: ui.max_rect(),
            callback: Arc::new(eframe::egui_glow::CallbackFn::new(move |_, painter| {
                if let Ok(renderer) = renderer.lock()
                    && !renderer.context.is_null()
                    && renderer.dirty.swap(false, Ordering::AcqRel)
                {
                    let mut skip = 1_i32;
                    let mut block = 0_i32;
                    let mut params = [
                        RenderParam {
                            kind: 13,
                            data: (&mut skip as *mut i32).cast(),
                        },
                        RenderParam {
                            kind: 12,
                            data: (&mut block as *mut i32).cast(),
                        },
                        RenderParam {
                            kind: 0,
                            data: ptr::null_mut(),
                        },
                    ];
                    // Consume hidden frames on the GL thread without drawing them.
                    unsafe {
                        (renderer.core.api.render_update)(renderer.context);
                        (renderer.core.api.render)(renderer.context, params.as_mut_ptr());
                        painter
                            .gl()
                            .bind_framebuffer(glow::FRAMEBUFFER, painter.intermediate_fbo());
                    }
                }
            })),
        });
    }
    fn render(&mut self, gl: &glow::Context, size: [i32; 2], restore: Option<glow::Framebuffer>) {
        if self.context.is_null() {
            return;
        }
        let resized = self.size != size;
        let dirty = self.dirty.swap(false, Ordering::AcqRel);
        if !resized && !dirty {
            return;
        }
        // egui restores its own GL state after this callback.
        unsafe {
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::BLEND);
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::CULL_FACE);
            gl.bind_vertex_array(None);
            gl.use_program(None);
            gl.active_texture(glow::TEXTURE0);
            if resized {
                gl.bind_texture(glow::TEXTURE_2D, Some(self.texture));
                for parameter in [glow::TEXTURE_MIN_FILTER, glow::TEXTURE_MAG_FILTER] {
                    gl.tex_parameter_i32(glow::TEXTURE_2D, parameter, glow::LINEAR as i32);
                }
                for parameter in [glow::TEXTURE_WRAP_S, glow::TEXTURE_WRAP_T] {
                    gl.tex_parameter_i32(glow::TEXTURE_2D, parameter, glow::CLAMP_TO_EDGE as i32);
                }
                gl.tex_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    glow::RGBA8 as i32,
                    size[0],
                    size[1],
                    0,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    glow::PixelUnpackData::Slice(None),
                );
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.fbo));
                gl.framebuffer_texture_2d(
                    glow::FRAMEBUFFER,
                    glow::COLOR_ATTACHMENT0,
                    glow::TEXTURE_2D,
                    Some(self.texture),
                    0,
                );
                gl.bind_texture(glow::TEXTURE_2D, None);
                self.size = size;
            }
            (self.core.api.render_update)(self.context);
            let mut fbo = GlFbo {
                fbo: self.fbo.0.get() as i32,
                width: size[0],
                height: size[1],
                format: glow::RGBA8 as i32,
            };
            let mut flip = 0_i32;
            let mut block = 0_i32;
            let mut parameters = [
                RenderParam {
                    kind: 3,
                    data: (&mut fbo as *mut GlFbo).cast(),
                },
                RenderParam {
                    kind: 4,
                    data: (&mut flip as *mut i32).cast(),
                },
                RenderParam {
                    kind: 12,
                    data: (&mut block as *mut i32).cast(),
                },
                RenderParam {
                    kind: 0,
                    data: ptr::null_mut(),
                },
            ];
            (self.core.api.render)(self.context, parameters.as_mut_ptr());
            gl.bind_framebuffer(glow::FRAMEBUFFER, restore);
        }
    }
    pub fn paint(
        video: &Arc<Mutex<Self>>,
        ui: &egui::Ui,
        r: egui::Rect,
        id: egui::TextureId,
        radius: u8,
        size: [i32; 2],
    ) {
        let renderer = video.clone();
        ui.painter().add(egui::PaintCallback {
            rect: r,
            callback: Arc::new(eframe::egui_glow::CallbackFn::new(move |_, painter| {
                if let Ok(mut renderer) = renderer.lock() {
                    renderer.render(painter.gl(), size, painter.intermediate_fbo());
                }
            })),
        });
        egui::Image::new((id, r.size()))
            .corner_radius(radius)
            .paint_at(ui, r);
    }
    pub fn shutdown(&mut self, gl: &glow::Context) {
        if self.context.is_null() {
            return;
        }
        unsafe {
            (self.core.api.render_callback)(self.context, None, ptr::null_mut());
            (self.core.api.render_free)(self.context);
            gl.delete_framebuffer(self.fbo);
        }
        self.context = ptr::null_mut();
        self.wake = None;
        // eframe owns the native texture after registration.
        if self.texture_id.is_none() {
            unsafe {
                gl.delete_texture(self.texture);
            }
        }
    }
}
