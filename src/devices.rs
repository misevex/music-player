//! Read-only Windows audio/device information, outside the UI and decoder threads.
use eframe::egui::{ColorImage, Context};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Output {
    pub id: String,
    pub name: String,
    pub default: bool,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum DeviceKind {
    AirPods,
    Earbuds,
    Headphones,
    Display,
    #[default]
    Speakers,
}
#[derive(Clone, Default)]
pub struct DeviceState {
    pub outputs: Vec<Output>,
    pub current: Output,
    pub transport: String,
    pub battery: Option<u8>,
    pub kind: DeviceKind,
    pub image: Option<Arc<ColorImage>>,
    pub image_key: String,
    pub image_source: String,
    pub generation: u64,
    pub error: Option<String>,
}
enum Request {
    Refresh,
    Select(String),
    Image(String, PathBuf),
    Stop,
}
pub struct DeviceMonitor {
    sender: mpsc::Sender<Request>,
    snapshot: Arc<Mutex<DeviceState>>,
    pub state: DeviceState,
}
impl DeviceMonitor {
    pub fn new(ctx: Context, images: HashMap<String, PathBuf>) -> Self {
        let (sender, receiver) = mpsc::channel();
        let snapshot = Arc::new(Mutex::new(DeviceState::default()));
        let shared = snapshot.clone();
        let events = sender.clone();
        std::thread::Builder::new()
            .name("luma-output-devices".into())
            .spawn(move || {
                #[cfg(windows)]
                let _com = platform::ComSession::new();
                #[cfg(windows)]
                let _notifications = platform::notifications(events);
                #[cfg(not(windows))]
                let _ = events;
                let mut selected = "auto".to_owned();
                let mut images = images;
                let mut image_revision = 0_u64;
                let mut image_cache: HashMap<String, Option<Arc<ColorImage>>> = HashMap::new();
                let mut previous = DeviceState::default();
                loop {
                    let mut next = platform::query(&selected);
                    let image_key = images.get(&next.current.id).map_or_else(
                        || next.current.id.clone(),
                        |p| format!("{}:{}", next.current.id, p.display()),
                    );
                    if !next.current.id.is_empty() {
                        let image = image_cache
                            .entry(image_key.clone())
                            .or_insert_with(|| {
                                if let Some(path) = images.get(&next.current.id) {
                                    std::fs::read(path).ok().and_then(|b| decode_image(&b))
                                } else {
                                    platform::thumbnail(&next.current.id)
                                        .and_then(|b| decode_image(&b))
                                }
                            })
                            .clone();
                        next.image = image;
                        next.image_key = format!("{image_key}:{image_revision}");
                        next.image_source = if images.contains_key(&next.current.id) {
                            "Your device image"
                        } else {
                            "Device image from Windows"
                        }
                        .into();
                    }
                    let changed = next.outputs != previous.outputs
                        || next.current != previous.current
                        || next.battery != previous.battery
                        || next.transport != previous.transport
                        || next.image_key != previous.image_key
                        || next.error != previous.error;
                    if changed {
                        next.generation = previous.generation + 1;
                        if let Ok(mut state) = shared.lock() {
                            *state = next.clone();
                        }
                        ctx.request_repaint();
                        previous = next;
                    }
                    match receiver.recv_timeout(Duration::from_secs(30)) {
                        Ok(Request::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Ok(Request::Select(id)) => selected = id,
                        Ok(Request::Image(id, path)) => {
                            image_cache.retain(|key, _| !key.starts_with(&id));
                            images.insert(id, path);
                            image_revision += 1;
                        }
                        Ok(Request::Refresh) | Err(mpsc::RecvTimeoutError::Timeout) => {}
                    }
                }
            })
            .expect("device monitor thread");
        Self {
            sender,
            snapshot,
            state: DeviceState::default(),
        }
    }
    pub fn poll(&mut self) -> bool {
        if let Ok(state) = self.snapshot.lock()
            && state.generation != self.state.generation
        {
            self.state = state.clone();
            return true;
        }
        false
    }
    pub fn select(&self, id: String) {
        let _ = self.sender.send(Request::Select(id));
    }
    pub fn refresh(&self) {
        let _ = self.sender.send(Request::Refresh);
    }
    pub fn set_image(&self, id: String, path: PathBuf) {
        let _ = self.sender.send(Request::Image(id, path));
    }
}
impl Drop for DeviceMonitor {
    fn drop(&mut self) {
        let _ = self.sender.send(Request::Stop);
    }
}
fn decode_image(bytes: &[u8]) -> Option<Arc<ColorImage>> {
    if bytes.len() > 16_000_000 {
        return None;
    }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(64_000_000);
    reader.limits(limits);
    let image = reader.decode().ok()?.thumbnail(320, 320).into_rgba8();
    Some(Arc::new(ColorImage::from_rgba_unmultiplied(
        [image.width() as usize, image.height() as usize],
        image.as_raw(),
    )))
}
fn device_kind(name: &str, form: u32) -> DeviceKind {
    let name = name.to_lowercase();
    if name.contains("airpods") {
        DeviceKind::AirPods
    } else if name.contains("buds") || name.contains("earbud") || name.contains("wf-") {
        DeviceKind::Earbuds
    } else if form == 9 {
        DeviceKind::Display
    } else if form == 3 || form == 5 || name.contains("headphone") || name.contains("headset") {
        DeviceKind::Headphones
    } else {
        DeviceKind::Speakers
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use windows::{
        Devices::Enumeration::{DeviceClass, DeviceInformation},
        Storage::Streams::DataReader,
        Win32::{
            Devices::FunctionDiscovery::{PKEY_Device_ContainerId, PKEY_Device_FriendlyName},
            Foundation::PROPERTYKEY,
            Media::Audio::*,
            System::Com::{StructuredStorage::*, *},
        },
        core::{GUID, PCWSTR},
    };
    pub struct ComSession(bool);
    impl ComSession {
        pub fn new() -> Self {
            Self(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
        }
    }
    impl Drop for ComSession {
        fn drop(&mut self) {
            if self.0 {
                unsafe {
                    CoUninitialize();
                }
            }
        }
    }
    struct Registration {
        enumerator: IMMDeviceEnumerator,
        client: IMMNotificationClient,
    }
    impl Drop for Registration {
        fn drop(&mut self) {
            let _ = unsafe {
                self.enumerator
                    .UnregisterEndpointNotificationCallback(&self.client)
            };
        }
    }
    #[windows::core::implement(IMMNotificationClient)]
    struct Listener {
        sender: mpsc::Sender<Request>,
    }
    impl IMMNotificationClient_Impl for Listener_Impl {
        fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> windows::core::Result<()> {
            let _ = self.sender.send(Request::Refresh);
            Ok(())
        }
        fn OnDeviceAdded(&self, _: &PCWSTR) -> windows::core::Result<()> {
            let _ = self.sender.send(Request::Refresh);
            Ok(())
        }
        fn OnDeviceRemoved(&self, _: &PCWSTR) -> windows::core::Result<()> {
            let _ = self.sender.send(Request::Refresh);
            Ok(())
        }
        fn OnDefaultDeviceChanged(
            &self,
            flow: EDataFlow,
            _: ERole,
            _: &PCWSTR,
        ) -> windows::core::Result<()> {
            if flow == eRender {
                let _ = self.sender.send(Request::Refresh);
            }
            Ok(())
        }
        fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> windows::core::Result<()> {
            let _ = self.sender.send(Request::Refresh);
            Ok(())
        }
    }
    pub fn notifications(sender: mpsc::Sender<Request>) -> Option<impl Drop> {
        let enumerator: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.ok()?;
        let client: IMMNotificationClient = Listener { sender }.into();
        unsafe { enumerator.RegisterEndpointNotificationCallback(&client) }.ok()?;
        Some(Registration { enumerator, client })
    }
    fn endpoint_id(device: &IMMDevice) -> String {
        unsafe {
            let Ok(value) = device.GetId() else {
                return String::new();
            };
            let result = value.to_string().unwrap_or_default();
            CoTaskMemFree(Some(value.0.cast()));
            result
        }
    }
    pub fn query(selected: &str) -> DeviceState {
        match query_inner(selected) {
            Ok(state) => state,
            Err(error) => DeviceState {
                error: Some(error.to_string()),
                ..Default::default()
            },
        }
    }
    fn query_inner(selected: &str) -> windows::core::Result<DeviceState> {
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let default = enumerator
                .GetDefaultAudioEndpoint(eRender, eMultimedia)
                .ok()
                .map(|d| endpoint_id(&d))
                .unwrap_or_default();
            let collection = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
            let mut state = DeviceState::default();
            let selected = selected.strip_prefix("wasapi/").unwrap_or(selected);
            for index in 0..collection.GetCount()? {
                let device = collection.Item(index)?;
                let id = endpoint_id(&device);
                let store = device.OpenPropertyStore(STGM_READ)?;
                let mut value = store.GetValue(&PKEY_Device_FriendlyName)?;
                let name = if let Ok(text) = PropVariantToStringAlloc(&value) {
                    let name = text.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(text.0.cast()));
                    name
                } else {
                    String::from("Audio device")
                };
                let _ = PropVariantClear(&mut value);
                let output = Output {
                    id: id.clone(),
                    name,
                    default: id.eq_ignore_ascii_case(&default),
                };
                let active = if selected == "auto" || selected.is_empty() {
                    output.default
                } else {
                    id.eq_ignore_ascii_case(selected)
                };
                if active {
                    let form = store
                        .GetValue(&PKEY_AudioEndpoint_FormFactor)
                        .ok()
                        .map(|mut p| {
                            let v = PropVariantToUInt32(&p).unwrap_or(1);
                            let _ = PropVariantClear(&mut p);
                            v
                        })
                        .unwrap_or(1);
                    let container =
                        store
                            .GetValue(&PKEY_Device_ContainerId)
                            .ok()
                            .and_then(|mut p| {
                                let id = PropVariantToGUID(&p).ok();
                                let _ = PropVariantClear(&mut p);
                                id
                            });
                    let (transport, battery) =
                        container.map_or((String::new(), None), battery_for_container);
                    state.kind = device_kind(&output.name, form);
                    state.transport = if !transport.is_empty() {
                        transport
                    } else if form == 9 {
                        "HDMI / DisplayPort".into()
                    } else {
                        "System audio".into()
                    };
                    state.battery = battery;
                    state.current = output.clone();
                }
                state.outputs.push(output);
            }
            if state.current.id.is_empty() {
                state.current.name = "No active audio output".into();
            }
            Ok(state)
        }
    }
    fn battery_for_container(container: GUID) -> (String, Option<u8>) {
        // Internal motherboard functions share the Computer container with the
        // Bluetooth radio. That radio does not make onboard audio Bluetooth.
        if container == GUID::zeroed()
            || container == GUID::from_u128(0x00000000_0000_0000_ffff_ffffffffffff)
        {
            return (String::new(), None);
        }
        use windows_sys::Win32::{
            Devices::{DeviceAndDriverInstallation::*, Properties::*},
            Foundation::DEVPROPKEY,
        };
        let container_key = DEVPROPKEY {
            fmtid: windows_sys::core::GUID::from_u128(0x8c7ed206_3f8a_4827_b3ab_ae9e1faefc6c),
            pid: 2,
        };
        let battery_key = DEVPROPKEY {
            fmtid: windows_sys::core::GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
            pid: 2,
        };
        let expected =
            unsafe { std::slice::from_raw_parts((&container as *const GUID).cast::<u8>(), 16) };
        let mut length = 0;
        let mut bluetooth = false;
        let mut usb = false;
        let mut battery = None;
        unsafe {
            if CM_Get_Device_ID_List_SizeW(
                &mut length,
                std::ptr::null(),
                CM_GETIDLIST_FILTER_PRESENT,
            ) != 0
                || length > 2_000_000
            {
                return (String::new(), None);
            }
            let mut ids = vec![0_u16; length as usize + 2];
            if CM_Get_Device_ID_ListW(
                std::ptr::null(),
                ids.as_mut_ptr(),
                ids.len() as u32,
                CM_GETIDLIST_FILTER_PRESENT,
            ) != 0
            {
                return (String::new(), None);
            }
            for id in ids.split(|c| *c == 0).filter(|s| !s.is_empty()) {
                let mut instance = 0;
                if CM_Locate_DevNodeW(&mut instance, id.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) != 0 {
                    continue;
                }
                let mut data = [0_u8; 16];
                let mut bytes = 16_u32;
                let mut kind = 0;
                if CM_Get_DevNode_PropertyW(
                    instance,
                    &container_key,
                    &mut kind,
                    data.as_mut_ptr(),
                    &mut bytes,
                    0,
                ) != 0
                    || kind != DEVPROP_TYPE_GUID
                    || bytes != 16
                    || data != expected
                {
                    continue;
                }
                let name = String::from_utf16_lossy(id).to_uppercase();
                bluetooth |= name.starts_with("BTH");
                usb |= name.starts_with("USB");
                let mut data = [0_u8; 8];
                let mut bytes = 8_u32;
                if CM_Get_DevNode_PropertyW(
                    instance,
                    &battery_key,
                    &mut kind,
                    data.as_mut_ptr(),
                    &mut bytes,
                    0,
                ) == 0
                {
                    let value = if kind == DEVPROP_TYPE_BYTE {
                        Some(data[0] as u32)
                    } else if kind == DEVPROP_TYPE_UINT32 {
                        Some(u32::from_le_bytes(data[..4].try_into().unwrap()))
                    } else {
                        None
                    };
                    if let Some(value) = value
                        && value <= 100
                    {
                        battery = Some(value as u8);
                    }
                }
            }
        }
        (
            if bluetooth {
                "Bluetooth".into()
            } else if usb {
                "USB".into()
            } else {
                String::new()
            },
            battery,
        )
    }
    #[test]
    fn computer_container_is_not_a_bluetooth_peripheral() {
        assert_eq!(battery_for_container(GUID::zeroed()), (String::new(), None));
        assert_eq!(
            battery_for_container(GUID::from_u128(0x00000000_0000_0000_ffff_ffffffffffff)),
            (String::new(), None)
        );
    }
    pub fn thumbnail(id: &str) -> Option<Vec<u8>> {
        let devices = DeviceInformation::FindAllAsyncDeviceClass(DeviceClass::AudioRender)
            .ok()?
            .get()
            .ok()?;
        let needle = id.to_lowercase();
        for index in 0..devices.Size().ok()? {
            let device = devices.GetAt(index).ok()?;
            if !device
                .Id()
                .ok()?
                .to_string()
                .to_lowercase()
                .contains(&needle)
            {
                continue;
            }
            let image = device.GetThumbnailAsync().ok()?.get().ok()?;
            let size = image.Size().ok()?;
            if size == 0 || size > 4_000_000 {
                return None;
            }
            let reader = DataReader::CreateDataReader(&image.GetInputStreamAt(0).ok()?).ok()?;
            let loaded = reader.LoadAsync(size as u32).ok()?.get().ok()?;
            let mut bytes = vec![0_u8; loaded as usize];
            reader.ReadBytes(&mut bytes).ok()?;
            let _ = reader.Close();
            return Some(bytes);
        }
        None
    }
}
#[cfg(not(windows))]
mod platform {
    use super::*;
    pub fn query(_: &str) -> DeviceState {
        DeviceState {
            error: Some("Windows audio endpoints are unavailable".into()),
            ..Default::default()
        }
    }
    pub fn thumbnail(_: &str) -> Option<Vec<u8>> {
        None
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known_device_art_does_not_invent_a_battery() {
        assert_eq!(device_kind("AirPods Pro", 3), DeviceKind::AirPods);
        assert_eq!(device_kind("Galaxy Buds", 3), DeviceKind::Earbuds);
        assert_eq!(DeviceState::default().battery, None);
    }
}
