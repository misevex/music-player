use std::{ffi::OsString, path::PathBuf};
use windows::{
    Win32::{
        Foundation::PROPERTYKEY,
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoTaskMemFree, CoUninitialize, IPersistFile, STGM_READWRITE,
                StructuredStorage::{
                    PROPVARIANT, PROPVARIANT_0_0, PROPVARIANT_0_0_0, PropVariantClear,
                    PropVariantToString,
                },
            },
            Registry::{HKEY_CURRENT_USER, REG_NONE, REG_SZ, RegSetKeyValueW},
            Variant::VT_LPWSTR,
        },
        UI::Shell::{
            FOLDERID_Programs, IShellLinkW, KNOWN_FOLDER_FLAG, PropertiesSystem::IPropertyStore,
            SHCNE_ASSOCCHANGED, SHCNE_CREATE, SHCNE_UPDATEITEM, SHCNF_IDLIST, SHCNF_PATHW,
            SHChangeNotify, SHGetKnownFolderPath, SHStrDupW,
            SetCurrentProcessExplicitAppUserModelID, ShellExecuteW, ShellLink,
        },
        UI::WindowsAndMessaging::SW_SHOWNORMAL,
    },
    core::{GUID, HSTRING, Interface, PCWSTR, Result, w},
};

pub const APP_ID: PCWSTR = w!("Xdia.MusicPlayer");
const APP_ID_KEY: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
    pid: 5,
};

pub fn set_process_id() -> Result<()> {
    unsafe { SetCurrentProcessExplicitAppUserModelID(APP_ID) }
}

pub fn register() -> Result<()> {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let result = register_shortcut();
    unsafe { CoUninitialize() };
    let associations = register_file_associations();
    result.and(associations)
}

fn register_file_associations() -> Result<()> {
    let executable = std::env::current_exe()?;
    if executable.file_name().and_then(|name| name.to_str()) != Some("Music Player.exe") {
        return Ok(());
    }
    const FILE_CLASS: &str = r"Software\Classes\Xdia.MusicPlayer.Media";
    const APPLICATION: &str = r"Software\Classes\Applications\Music Player.exe";
    const CAPABILITIES: &str = r"Software\Xdia\Music Player\Capabilities";
    const PROG_ID: &str = "Xdia.MusicPlayer.Media";
    const DISPLAY_NAME: &str = "Music Player (Xdia)";
    set_registry_string(FILE_CLASS, "", "Music Player media file")?;
    let mut command = OsString::from("\"");
    command.push(executable.as_os_str());
    command.push("\" \"%1\"");
    set_registry_string(&format!(r"{FILE_CLASS}\shell\open\command"), "", &command)?;
    let mut icon = OsString::from("\"");
    icon.push(executable.as_os_str());
    icon.push("\",0");
    set_registry_string(&format!(r"{FILE_CLASS}\DefaultIcon"), "", &icon)?;
    set_registry_string(APPLICATION, "FriendlyAppName", DISPLAY_NAME)?;
    set_registry_string(&format!(r"{APPLICATION}\shell\open\command"), "", &command)?;
    set_registry_string(&format!(r"{APPLICATION}\DefaultIcon"), "", &icon)?;
    set_registry_string(CAPABILITIES, "ApplicationName", DISPLAY_NAME)?;
    set_registry_string(
        CAPABILITIES,
        "ApplicationDescription",
        "Play music and video with Music Player by Xdia.",
    )?;
    set_registry_string(CAPABILITIES, "ApplicationIcon", &icon)?;
    for extension in crate::model::EXTENSIONS {
        let file_type = format!(".{extension}");
        set_registry_string(
            &format!(r"{CAPABILITIES}\FileAssociations"),
            &file_type,
            PROG_ID,
        )?;
        set_registry_string(&format!(r"{APPLICATION}\SupportedTypes"), &file_type, "")?;
        let open_with = HSTRING::from(format!(r"Software\Classes\.{extension}\OpenWithProgids"));
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                &open_with,
                w!("Xdia.MusicPlayer.Media"),
                REG_NONE.0,
                None,
                0,
            )
            .ok()?;
        }
    }
    set_registry_string(
        r"Software\RegisteredApplications",
        "Xdia.MusicPlayer",
        CAPABILITIES,
    )?;
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    Ok(())
}

fn set_registry_string(key: &str, name: &str, value: impl AsRef<std::ffi::OsStr>) -> Result<()> {
    let key = HSTRING::from(key);
    let name = HSTRING::from(name);
    let value = HSTRING::from(value.as_ref());
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            &key,
            &name,
            REG_SZ.0,
            Some(value.as_ptr().cast()),
            ((value.len() + 1) * 2) as u32,
        )
        .ok()
    }
}

pub fn open_default_apps() -> bool {
    unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            w!("ms-settings:defaultapps?registeredAppUser=Xdia.MusicPlayer"),
            None,
            None,
            SW_SHOWNORMAL,
        )
        .0 as isize
            > 32
    }
}

fn register_shortcut() -> Result<()> {
    let programs = unsafe { SHGetKnownFolderPath(&FOLDERID_Programs, KNOWN_FOLDER_FLAG(0), None)? };
    // The known-folder string belongs to the task allocator.
    let folder = unsafe {
        use std::os::windows::ffi::OsStringExt;
        let folder = PathBuf::from(OsString::from_wide(programs.as_wide()));
        CoTaskMemFree(Some(programs.0.cast()));
        folder.join("Xdia")
    };
    std::fs::create_dir_all(&folder)?;
    let shortcut = folder.join("Music Player.lnk");
    let destination = HSTRING::from(shortcut.as_os_str());
    let executable = std::env::current_exe()?;
    let target = HSTRING::from(executable.as_os_str());
    let link: IShellLinkW = unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)? };
    let file: IPersistFile = link.cast()?;
    let properties: IPropertyStore = link.cast()?;
    let exists = shortcut.try_exists()?;
    if exists {
        unsafe {
            file.Load(&destination, STGM_READWRITE)?;
            let mut value = properties.GetValue(&APP_ID_KEY)?;
            let mut id = [0; 128];
            let read = PropVariantToString(&value, &mut id);
            let _ = PropVariantClear(&mut value);
            read?;
            if cut_at_nul(&id) != APP_ID.as_wide() {
                return Ok(());
            }
            let mut previous = vec![0; 32_768];
            link.GetPath(&mut previous, std::ptr::null_mut(), 0)?;
            if cut_at_nul(&previous) == &*target {
                return Ok(());
            }
        }
    }

    unsafe {
        link.SetPath(&target)?;
        link.SetDescription(w!("Music Player"))?;
        link.SetIconLocation(&target, 0)?;
        let mut value = PROPVARIANT::default();
        value.Anonymous.Anonymous = std::mem::ManuallyDrop::new(PROPVARIANT_0_0 {
            vt: VT_LPWSTR,
            Anonymous: PROPVARIANT_0_0_0 {
                pwszVal: SHStrDupW(APP_ID)?,
            },
            ..Default::default()
        });
        let written = properties.SetValue(&APP_ID_KEY, &value);
        let _ = PropVariantClear(&mut value);
        written?;
        properties.Commit()?;
        file.Save(&destination, true)?;
        SHChangeNotify(
            if exists {
                SHCNE_UPDATEITEM
            } else {
                SHCNE_CREATE
            },
            SHCNF_PATHW,
            Some(destination.as_ptr().cast()),
            None,
        );
    }
    Ok(())
}

fn cut_at_nul(text: &[u16]) -> &[u16] {
    &text[..text
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(text.len())]
}
