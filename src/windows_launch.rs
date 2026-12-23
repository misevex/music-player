use std::{
    ffi::OsString,
    fs::{File, OpenOptions},
    hash::{DefaultHasher, Hash, Hasher},
    io::{self, Read, Write},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle},
    },
    path::{PathBuf, absolute},
    ptr,
    sync::mpsc,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{
        ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED,
        INVALID_HANDLE_VALUE,
    },
    Storage::FileSystem::{
        FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION,
    },
    System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeServerProcessId,
        PIPE_REJECT_REMOTE_CLIENTS,
    },
    UI::WindowsAndMessaging::AllowSetForegroundWindow,
};

const MAX_REQUEST: usize = 256 * 1024;
const ACCEPTED: [u8; 1] = [1];

pub fn start(paths: &[PathBuf]) -> io::Result<Option<File>> {
    let mut profile = DefaultHasher::new();
    absolute(crate::model::config_path())?
        .to_string_lossy()
        .replace('/', "\\")
        .to_lowercase()
        .hash(&mut profile);
    let name = format!(
        r"\\.\pipe\Xdia.MusicPlayer.Open.v1.{:016x}",
        profile.finish()
    );
    let wide: Vec<_> = OsString::from(&name).encode_wide().chain([0]).collect();
    let deadline = Instant::now() + Duration::from_secs(5);

    loop {
        // Creating the first pipe instance also elects the process that owns the window.
        let server = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_REJECT_REMOTE_CLIENTS,
                1,
                4096,
                4096,
                0,
                ptr::null(),
            )
        };
        if server != INVALID_HANDLE_VALUE {
            return Ok(Some(unsafe { File::from_raw_handle(server) }));
        }
        let error = io::Error::last_os_error();
        if !matches!(
            error.raw_os_error().map(|code| code as u32),
            Some(ERROR_ACCESS_DENIED | ERROR_PIPE_BUSY)
        ) {
            return Err(error);
        }
        match OpenOptions::new()
            .read(true)
            .write(true)
            .security_qos_flags(SECURITY_IDENTIFICATION)
            .open(&name)
        {
            Ok(client) => {
                forward(client, paths)?;
                return Ok(None);
            }
            Err(error)
                if matches!(
                    error.raw_os_error().map(|code| code as u32),
                    Some(ERROR_FILE_NOT_FOUND | ERROR_PIPE_BUSY)
                ) && Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(error) => return Err(error),
        }
    }
}

fn forward(mut pipe: File, paths: &[PathBuf]) -> io::Result<()> {
    let paths: Vec<Vec<u16>> = paths
        .iter()
        .map(|path| path.as_os_str().encode_wide().collect())
        .collect();
    let payload = serde_json::to_vec(&paths)?;
    if payload.len() > MAX_REQUEST {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Too many files to open at once",
        ));
    }
    let mut pid = 0;
    unsafe {
        if GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut pid) != 0 {
            AllowSetForegroundWindow(pid);
        }
    }
    pipe.write_all(&(payload.len() as u32).to_le_bytes())?;
    pipe.write_all(&payload)?;
    let mut reply = [0];
    pipe.read_exact(&mut reply)?;
    if reply != ACCEPTED {
        return Err(io::Error::other(
            "The running player could not accept the files",
        ));
    }
    Ok(())
}

pub fn listen(mut pipe: File, ctx: eframe::egui::Context) -> mpsc::Receiver<Vec<PathBuf>> {
    let (sender, receiver) = mpsc::sync_channel(32);
    std::thread::spawn(move || {
        let handle = pipe.as_raw_handle();
        loop {
            let connected = unsafe { ConnectNamedPipe(handle, ptr::null_mut()) };
            if connected == 0
                && io::Error::last_os_error().raw_os_error() != Some(ERROR_PIPE_CONNECTED as i32)
            {
                break;
            }
            if let Ok(paths) = read_request(&mut pipe)
                && sender.send(paths).is_ok()
            {
                ctx.request_repaint();
                if pipe.write_all(&ACCEPTED).is_ok() {
                    // Finish sending the reply before disconnecting this client.
                    let _ = pipe.sync_all();
                }
            }
            unsafe { DisconnectNamedPipe(handle) };
        }
    });
    receiver
}

fn read_request(pipe: &mut File) -> io::Result<Vec<PathBuf>> {
    let mut length = [0; 4];
    pipe.read_exact(&mut length)?;
    let length = u32::from_le_bytes(length) as usize;
    if length > MAX_REQUEST {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Open request is too large",
        ));
    }
    let mut payload = vec![0; length];
    pipe.read_exact(&mut payload)?;
    let paths: Vec<Vec<u16>> = serde_json::from_slice(&payload)?;
    let paths: Vec<_> = paths
        .into_iter()
        .map(|path| PathBuf::from(OsString::from_wide(&path)))
        .collect();
    if paths.iter().any(|path| !path.is_absolute()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Open requests require absolute paths",
        ));
    }
    Ok(paths)
}
