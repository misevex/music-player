use std::sync::{Arc, mpsc};
use windows::{
    Foundation::TypedEventHandler,
    Media::{
        MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls,
        SystemMediaTransportControlsButton as Button,
        SystemMediaTransportControlsButtonPressedEventArgs,
    },
    Storage::Streams::{IRandomAccessStream, RandomAccessStreamReference},
    Win32::{
        Foundation::HWND,
        System::WinRT::{
            BSOS_DEFAULT, CreateRandomAccessStreamOverStream, ISystemMediaTransportControlsInterop,
            RO_INIT_SINGLETHREADED, RoInitialize, RoUninitialize,
        },
        UI::Shell::SHCreateMemStream,
    },
    core::{HRESULT, HSTRING, Result, factory},
};

#[derive(Clone, Copy)]
pub enum Action {
    Play,
    Pause,
    Stop,
    Previous,
    Next,
}

#[derive(PartialEq)]
pub struct Item {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub path: std::path::PathBuf,
    pub picture: Option<Arc<Vec<u8>>>,
    pub video: bool,
}

pub struct Session {
    controls: SystemMediaTransportControls,
    _apartment: Apartment,
    token: i64,
    incoming: mpsc::Receiver<Action>,
    item: Option<Item>,
    state: MediaPlaybackStatus,
}

struct Apartment(bool);

impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            // Paired with initialization on the same eframe window thread.
            unsafe { RoUninitialize() };
        }
    }
}

impl Session {
    pub fn new(window: HWND, ctx: eframe::egui::Context) -> Result<Self> {
        let init = unsafe { RoInitialize(RO_INIT_SINGLETHREADED) };
        let apartment = match init {
            Ok(()) => Apartment(true),
            // A host may have already created a multithreaded COM apartment.
            Err(error) if error.code() == HRESULT(0x80010106u32 as i32) => Apartment(false),
            Err(error) => return Err(error),
        };
        let interop =
            factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
        let controls: SystemMediaTransportControls = unsafe { interop.GetForWindow(window)? };
        controls.SetIsPlayEnabled(true)?;
        controls.SetIsPauseEnabled(true)?;
        controls.SetIsStopEnabled(true)?;
        controls.SetIsPreviousEnabled(true)?;
        controls.SetIsNextEnabled(true)?;
        let (send, incoming) = mpsc::channel();
        let token = controls.ButtonPressed(&TypedEventHandler::<
            SystemMediaTransportControls,
            SystemMediaTransportControlsButtonPressedEventArgs,
        >::new(move |_, args| {
            if let Some(args) = args.as_ref() {
                let action = match args.Button()? {
                    Button::Play => Action::Play,
                    Button::Pause => Action::Pause,
                    Button::Stop => Action::Stop,
                    Button::Previous => Action::Previous,
                    Button::Next => Action::Next,
                    _ => return Ok(()),
                };
                if send.send(action).is_ok() {
                    ctx.request_repaint();
                }
            }
            Ok(())
        }))?;
        Ok(Self {
            controls,
            _apartment: apartment,
            token,
            incoming,
            item: None,
            state: MediaPlaybackStatus::Closed,
        })
    }

    pub fn receive(&self) -> impl Iterator<Item = Action> + '_ {
        self.incoming.try_iter()
    }

    pub fn publish(&mut self, item: Option<Item>, playing: bool) -> Result<()> {
        if self.item != item {
            let display = self.controls.DisplayUpdater()?;
            display.ClearAll()?;
            if let Some(item) = &item {
                if item.video {
                    display.SetType(MediaPlaybackType::Video)?;
                    display
                        .VideoProperties()?
                        .SetTitle(&HSTRING::from(&item.title))?;
                } else {
                    display.SetType(MediaPlaybackType::Music)?;
                    let music = display.MusicProperties()?;
                    music.SetTitle(&HSTRING::from(&item.title))?;
                    music.SetArtist(&HSTRING::from(&item.artist))?;
                    music.SetAlbumTitle(&HSTRING::from(&item.album))?;
                }
                if let Some(jpeg) = item.picture.as_deref()
                    && let Some(stream) = unsafe { SHCreateMemStream(Some(jpeg)) }
                    && let Ok(stream) = unsafe {
                        CreateRandomAccessStreamOverStream::<_, IRandomAccessStream>(
                            &stream,
                            BSOS_DEFAULT,
                        )
                    }
                    && let Ok(thumbnail) = RandomAccessStreamReference::CreateFromStream(&stream)
                {
                    display.SetThumbnail(&thumbnail)?;
                }
            }
            display.Update()?;
            self.controls.SetIsEnabled(item.is_some())?;
            self.item = item;
        }
        let state = if self.item.is_none() {
            MediaPlaybackStatus::Closed
        } else if playing {
            MediaPlaybackStatus::Playing
        } else {
            MediaPlaybackStatus::Paused
        };
        if self.state != state {
            self.controls.SetPlaybackStatus(state)?;
            self.state = state;
        }
        Ok(())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.controls.RemoveButtonPressed(self.token);
        let _ = self.controls.SetIsEnabled(false);
    }
}

#[cfg(test)]
#[test]
#[ignore = "requires the local Windows app to be playing the catalog fixture"]
fn windows_media_panel_updates_artwork_and_handles_pause_next() {
    use std::{
        thread,
        time::{Duration, Instant},
    };
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    };
    let manager = Manager::RequestAsync().unwrap().get().unwrap();
    let session = manager
        .GetSessions()
        .unwrap()
        .into_iter()
        .find(|session| {
            session
                .TryGetMediaPropertiesAsync()
                .ok()
                .and_then(|op| op.get().ok())
                .and_then(|props| props.Title().ok())
                .is_some_and(|title| title == "Catalog Demo With Cover")
        })
        .expect("Music Player test session");
    assert_eq!(session.SourceAppUserModelId().unwrap(), "Xdia.MusicPlayer");
    let props = session.TryGetMediaPropertiesAsync().unwrap().get().unwrap();
    assert_eq!(props.AlbumTitle().unwrap(), "Catalog Demo Album");
    assert!(props.Thumbnail().is_ok());
    assert!(session.TryPauseAsync().unwrap().get().unwrap());
    let deadline = Instant::now() + Duration::from_secs(8);
    while session.GetPlaybackInfo().unwrap().PlaybackStatus().unwrap() != Status::Paused {
        assert!(
            Instant::now() < deadline,
            "Windows pause did not reach the player"
        );
        thread::sleep(Duration::from_millis(100));
    }
    assert!(session.TrySkipNextAsync().unwrap().get().unwrap());
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let props = session.TryGetMediaPropertiesAsync().unwrap().get().unwrap();
        if props.Title().unwrap() == "Catalog Demo No Cover" {
            assert!(
                props.Thumbnail().is_err(),
                "previous artwork remained in Windows"
            );
            break;
        }
        assert!(
            Instant::now() < deadline,
            "Windows Next did not reach the player"
        );
        thread::sleep(Duration::from_millis(100));
    }
}
