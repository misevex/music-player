//! Dynamically loaded libmpv boundary. Arguments never go through a shell.
use libloading::Library;
use serde_json::{Map, Value};
use std::{
    ffi::{CStr, CString, c_char, c_int, c_void},
    path::PathBuf,
    ptr,
};

#[repr(C)]
pub struct Event {
    pub id: c_int,
    pub error: c_int,
    pub reply: u64,
    pub data: *mut c_void,
}
#[repr(C)]
pub struct EndFile {
    pub reason: c_int,
    pub error: c_int,
    pub playlist_id: i64,
}
#[repr(C)]
pub struct RenderParam {
    pub kind: c_int,
    pub data: *mut c_void,
}
#[repr(C)]
pub struct GlInit {
    pub get_proc: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
    pub context: *mut c_void,
}
#[repr(C)]
pub struct GlFbo {
    pub fbo: c_int,
    pub width: c_int,
    pub height: c_int,
    pub format: c_int,
}
#[repr(C)]
#[derive(Clone, Copy)]
union NodeData {
    string: *mut c_char,
    flag: c_int,
    integer: i64,
    number: f64,
    list: *mut NodeList,
}
#[repr(C)]
pub struct Node {
    data: NodeData,
    format: c_int,
}
#[repr(C)]
struct NodeList {
    count: c_int,
    values: *mut Node,
    keys: *mut *mut c_char,
}

macro_rules! api {
    ($($field:ident : $symbol:literal => $signature:ty),* $(,)?) => {
        pub struct Api { $(pub $field:$signature,)* _library:Library }
        impl Api {
            pub fn load()->Result<Self,String>{
                let exe=std::env::current_exe().map_err(|e|e.to_string())?;
                let paths=[exe.with_file_name("libmpv-2.dll"),PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("runtime/libmpv-2.dll")];
                let path=paths.iter().find(|p|p.is_file()).ok_or("Playback runtime missing. Keep libmpv-2.dll beside Luma.exe.")?;
                // Load the bundled absolute path, never a working-directory DLL.
                let library=unsafe{Library::new(path)}.map_err(|e|format!("Cannot load playback runtime: {e}"))?;
                unsafe { Ok(Self{$($field:*library.get::<$signature>(concat!($symbol,"\0").as_bytes()).map_err(|e|e.to_string())?,)* _library:library}) }
            }
        }
    }
}
api! {
    create:"mpv_create"=>unsafe extern "C" fn()->*mut c_void,
    initialize:"mpv_initialize"=>unsafe extern "C" fn(*mut c_void)->c_int,
    destroy:"mpv_terminate_destroy"=>unsafe extern "C" fn(*mut c_void),
    option:"mpv_set_option_string"=>unsafe extern "C" fn(*mut c_void,*const c_char,*const c_char)->c_int,
    set:"mpv_set_property_string"=>unsafe extern "C" fn(*mut c_void,*const c_char,*const c_char)->c_int,
    get:"mpv_get_property"=>unsafe extern "C" fn(*mut c_void,*const c_char,c_int,*mut c_void)->c_int,
    get_string:"mpv_get_property_string"=>unsafe extern "C" fn(*mut c_void,*const c_char)->*mut c_char,
    free:"mpv_free"=>unsafe extern "C" fn(*mut c_void),
    free_node:"mpv_free_node_contents"=>unsafe extern "C" fn(*mut Node),
    command:"mpv_command"=>unsafe extern "C" fn(*mut c_void,*const *const c_char)->c_int,
    wait:"mpv_wait_event"=>unsafe extern "C" fn(*mut c_void,f64)->*const Event,
    wakeup:"mpv_wakeup"=>unsafe extern "C" fn(*mut c_void),
    observe:"mpv_observe_property"=>unsafe extern "C" fn(*mut c_void,u64,*const c_char,c_int)->c_int,
    error:"mpv_error_string"=>unsafe extern "C" fn(c_int)->*const c_char,
    render_create:"mpv_render_context_create"=>unsafe extern "C" fn(*mut *mut c_void,*mut c_void,*mut RenderParam)->c_int,
    render_update:"mpv_render_context_update"=>unsafe extern "C" fn(*mut c_void)->u64,
    render_callback:"mpv_render_context_set_update_callback"=>unsafe extern "C" fn(*mut c_void,Option<unsafe extern "C" fn(*mut c_void)>,*mut c_void),
    render:"mpv_render_context_render"=>unsafe extern "C" fn(*mut c_void,*mut RenderParam)->c_int,
    render_free:"mpv_render_context_free"=>unsafe extern "C" fn(*mut c_void),
}
pub struct Core {
    pub api: Api,
    pub handle: *mut c_void,
}
// libmpv permits client API calls from different threads. Render calls are
// separately confined to the eframe OpenGL thread in video.rs.
unsafe impl Send for Core {}
unsafe impl Sync for Core {}
impl Core {
    fn create() -> Result<Self, String> {
        let api = Api::load()?;
        let handle = unsafe { (api.create)() };
        if handle.is_null() {
            return Err("Could not create the playback engine".into());
        }
        Ok(Self { api, handle })
    }

    pub fn new(volume: f32, headless: bool) -> Result<Self, String> {
        let core = Self::create()?;
        for (name, value) in [
            ("vo", if headless { "null" } else { "libmpv" }),
            ("config", "no"),
            ("terminal", "no"),
            ("idle", "yes"),
            ("keep-open", "yes"),
            ("input-default-bindings", "no"),
            ("input-vo-keyboard", "no"),
            ("hwdec", "auto-copy"),
            ("audio-display", "embedded-first"),
            ("audio-pitch-correction", "yes"),
            ("sub-auto", "fuzzy"),
            ("sub-font", "Segoe UI"),
            ("sub-font-size", "42"),
            ("sub-border-size", "2"),
            ("sub-shadow-offset", "1"),
            ("demuxer-max-bytes", "33554432"),
            ("demuxer-max-back-bytes", "8388608"),
            ("scale", "bilinear"),
            ("cscale", "bilinear"),
            ("dscale", "bilinear"),
            ("interpolation", "no"),
            ("osc", "no"),
            ("osd-level", "0"),
        ] {
            core.set_option(name, value)?;
        }
        core.set_option("volume", &(volume * 100.0).to_string())?;
        if headless {
            core.set_option("ao", "null")?;
        }
        if let Some(log) = std::env::var_os("LUMA_MPV_LOG") {
            core.set_option("log-file", &log.to_string_lossy())?;
        }
        core.check(unsafe { (core.api.initialize)(core.handle) })?;
        for (index, name) in [
            "pause",
            "eof-reached",
            "duration",
            "track-list",
            "metadata",
            "video-params",
            "aid",
            "sid",
            "sub-delay",
            "hwdec-current",
            "idle-active",
            "audio-device",
        ]
        .iter()
        .enumerate()
        {
            let name = CString::new(*name).unwrap();
            core.check(unsafe { (core.api.observe)(core.handle, index as u64, name.as_ptr(), 0) })?;
        }
        Ok(core)
    }

    pub fn write_recognition_clip(
        input: &std::path::Path,
        output: &std::path::Path,
    ) -> Result<(), String> {
        let input = input
            .to_str()
            .filter(|_| input.is_absolute() && input.is_file())
            .ok_or("The audio file is unavailable.")?;
        let output = output
            .to_str()
            .ok_or("Could not open the temporary sample.")?;
        let core = Self::create()?;
        for (name, value) in [
            ("config", "no"),
            ("load-scripts", "no"),
            ("terminal", "no"),
            ("idle", "yes"),
            ("ytdl", "no"),
            ("vid", "no"),
            ("sid", "no"),
            ("audio-file-auto", "no"),
            ("start", "20%"),
            ("length", "7.5"),
            ("audio-channels", "mono"),
            ("audio-samplerate", "22050"),
            ("o", output),
            ("of", "wav"),
            ("oac", "pcm_s16le"),
        ] {
            core.set_option(name, value)?;
        }
        core.check(unsafe { (core.api.initialize)(core.handle) })?;
        core.command(&["loadfile", input, "replace"])?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(12);
        while std::time::Instant::now() < deadline {
            let event = unsafe { &*(core.api.wait)(core.handle, 0.1) };
            if event.id == 7 {
                let end = unsafe { &*event.data.cast::<EndFile>() };
                return core.check(end.error);
            }
            if event.id == 1 {
                break;
            }
        }
        Err("Could not prepare an eight-second sample.".into())
    }
    fn set_option(&self, name: &str, value: &str) -> Result<(), String> {
        let name = CString::new(name).map_err(|e| e.to_string())?;
        let value = CString::new(value).map_err(|e| e.to_string())?;
        self.check(unsafe { (self.api.option)(self.handle, name.as_ptr(), value.as_ptr()) })
    }
    pub fn check(&self, code: c_int) -> Result<(), String> {
        if code >= 0 {
            Ok(())
        } else {
            Err(unsafe { CStr::from_ptr((self.api.error)(code)) }
                .to_string_lossy()
                .into_owned())
        }
    }
    pub fn set(&self, name: &str, value: &str) -> Result<(), String> {
        let name = CString::new(name).map_err(|e| e.to_string())?;
        let value = CString::new(value).map_err(|e| e.to_string())?;
        self.check(unsafe { (self.api.set)(self.handle, name.as_ptr(), value.as_ptr()) })
    }
    pub fn command(&self, args: &[&str]) -> Result<(), String> {
        let args: Vec<_> = args
            .iter()
            .map(|s| CString::new(*s).map_err(|e| e.to_string()))
            .collect::<Result<_, _>>()?;
        let mut pointers: Vec<_> = args.iter().map(|s| s.as_ptr()).collect();
        pointers.push(ptr::null());
        self.check(unsafe { (self.api.command)(self.handle, pointers.as_ptr()) })
    }
    pub fn string(&self, name: &str) -> String {
        let Ok(name) = CString::new(name) else {
            return String::new();
        };
        let value = unsafe { (self.api.get_string)(self.handle, name.as_ptr()) };
        if value.is_null() {
            return String::new();
        }
        let result = unsafe { CStr::from_ptr(value) }
            .to_string_lossy()
            .into_owned();
        unsafe {
            (self.api.free)(value.cast());
        }
        result
    }
    pub fn number(&self, name: &str) -> f64 {
        self.string(name)
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
            .unwrap_or(0.0)
    }
    pub fn flag(&self, name: &str) -> bool {
        self.string(name) == "yes"
    }
    pub fn node(&self, name: &str) -> Value {
        let Ok(name) = CString::new(name) else {
            return Value::Null;
        };
        let mut node = Node {
            data: NodeData { integer: 0 },
            format: 0,
        };
        if unsafe {
            (self.api.get)(
                self.handle,
                name.as_ptr(),
                6,
                (&mut node as *mut Node).cast(),
            )
        } < 0
        {
            return Value::Null;
        }
        let value = unsafe { node_value(&node, 0) };
        unsafe {
            (self.api.free_node)(&mut node);
        }
        value
    }
}
impl Drop for Core {
    fn drop(&mut self) {
        unsafe {
            (self.api.destroy)(self.handle);
        }
    }
}
unsafe fn node_value(node: &Node, depth: usize) -> Value {
    if depth > 12 {
        return Value::Null;
    }
    // Copy libmpv-owned counted nodes before mpv_free_node_contents releases them.
    unsafe {
        match node.format {
            1 => {
                if node.data.string.is_null() {
                    Value::Null
                } else {
                    Value::String(
                        CStr::from_ptr(node.data.string)
                            .to_string_lossy()
                            .into_owned(),
                    )
                }
            }
            3 => Value::Bool(node.data.flag != 0),
            4 => Value::from(node.data.integer),
            5 => Value::from(node.data.number),
            7 | 8 => {
                let list = node.data.list;
                if list.is_null() {
                    return Value::Null;
                }
                let list = &*list;
                if list.count < 0 || list.count > 100_000 || list.values.is_null() {
                    return Value::Null;
                }
                let values = std::slice::from_raw_parts(list.values, list.count as usize);
                if node.format == 7 {
                    Value::Array(values.iter().map(|n| node_value(n, depth + 1)).collect())
                } else {
                    let mut map = Map::new();
                    if !list.keys.is_null() {
                        for (index, value) in values.iter().enumerate() {
                            let key = *list.keys.add(index);
                            if !key.is_null() {
                                map.insert(
                                    CStr::from_ptr(key).to_string_lossy().into_owned(),
                                    node_value(value, depth + 1),
                                );
                            }
                        }
                    }
                    Value::Object(map)
                }
            }
            _ => Value::Null,
        }
    }
}
