#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod catalog;
mod devices;
mod lyric_accents;
mod lyrics;
#[cfg(windows)]
mod media_session;
mod model;
mod mpv;
mod online_artwork;
mod online_lyrics;
mod recognition;
mod theme;
mod translation;
mod ui;
#[cfg(all(windows, target_arch = "x86_64"))]
mod updates;
mod video;
#[cfg(windows)]
mod windows_identity;
#[cfg(windows)]
mod windows_launch;
mod word_wall;

fn main() {
    if let Err(error) = run() {
        rfd::MessageDialog::new()
            .set_title("Music Player could not start")
            .set_description(error.to_string())
            .set_level(rfd::MessageLevel::Error)
            .show();
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let paths = std::env::args_os()
        .skip(1)
        .map(std::path::absolute)
        .collect::<std::io::Result<Vec<_>>>()?;
    #[cfg(windows)]
    let Some(launch_pipe) = windows_launch::start(&paths)? else {
        return Ok(());
    };
    #[cfg(windows)]
    if let Err(error) = windows_identity::set_process_id() {
        eprintln!("Windows process identity: {error}");
    }
    let startup = std::thread::spawn(|| {
        let library = model::Library::load();
        let core = mpv::Core::new(library.volume, false)?;
        Ok::<_, String>((library, core))
    });
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Music Player")
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([1024.0, 700.0])
            .with_decorations(false)
            .with_transparent(false)
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!(
                    "../assets/brand/music-player.png"
                ))
                .expect("bundled Music Player icon"),
            ),
        renderer: eframe::Renderer::Glow,
        vsync: true,
        multisampling: 0,
        ..Default::default()
    };
    eframe::run_native(
        "Music Player",
        options,
        Box::new(move |cc| {
            // Keep the UI at the Windows display scale instead of applying browser-style zoom.
            cc.egui_ctx
                .options_mut(|options| options.zoom_with_keyboard = false);
            cc.egui_ctx.tessellation_options_mut(|options| {
                options.feathering_size_in_pixels = 1.25;
            });
            let (library, core) = startup.join().map_err(|_| "Playback startup failed")??;
            let app = ui::Luma::new(
                cc,
                library,
                core,
                paths,
                #[cfg(windows)]
                windows_launch::listen(launch_pipe, cc.egui_ctx.clone()),
            )?;
            // Explorer registration is independent of drawing the first frame and loading media.
            #[cfg(windows)]
            std::thread::spawn(|| {
                if let Err(error) = windows_identity::register() {
                    eprintln!("Windows app registration: {error}");
                }
            });
            Ok(Box::new(app))
        }),
    )?;
    Ok(())
}
