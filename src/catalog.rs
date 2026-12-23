use crate::model::{Track, is_video, normalize_metadata};
use crate::online_artwork::{
    CoverLookup, CoverQuery, CoverSearch, CoverSource, art_track_id, cover_diagnostic,
};
use eframe::egui;
use lofty::{
    config::ParseOptions,
    file::TaggedFileExt,
    picture::PictureType,
    probe::Probe,
    tag::{Accessor, ItemKey},
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

const COVER_LIMIT: u64 = 20 * 1024 * 1024;
const CACHE_SIZE: usize = 32;
const COVER_RETRY_DELAY: Duration = Duration::from_secs(90);
const MAX_VISIBLE_SEARCHES: usize = 2;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ArtworkRequest {
    Local,
    Visible,
    Playing,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct ArtworkKey {
    path: PathBuf,
    custom: Option<PathBuf>,
}

struct Tags {
    title: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    album_artist: Option<String>,
    disc: Option<u32>,
    number: Option<u32>,
}

struct ArtworkImage {
    pixels: egui::ColorImage,
    colors: [egui::Color32; 4],
    jpeg: Arc<Vec<u8>>,
}

struct Job {
    key: ArtworkKey,
    art: bool,
    cached_cover: Option<CoverQuery>,
}

struct Result {
    job: Job,
    tags: Option<Tags>,
    artwork: Option<ArtworkImage>,
    art_track: Option<String>,
}

#[derive(Clone)]
struct OnlineJob {
    key: ArtworkKey,
    query: CoverQuery,
    art_track: Option<String>,
}

struct OnlineResult {
    job: OnlineJob,
    artwork: Option<ArtworkImage>,
    retry: bool,
}

struct OnlineSearch {
    job: OnlineJob,
    finished: AtomicBool,
    remaining: AtomicUsize,
    retry: AtomicBool,
}

impl OnlineSearch {
    fn finish(&self, artwork: Option<ArtworkImage>, retry: bool) -> Option<OnlineResult> {
        if retry {
            self.retry.store(true, Ordering::Release);
        }
        let last = artwork.is_none() && self.remaining.fetch_sub(1, Ordering::AcqRel) == 1;
        if !(artwork.is_some() || last) || self.finished.swap(true, Ordering::AcqRel) {
            return None;
        }
        Some(OnlineResult {
            job: self.job.clone(),
            artwork,
            retry: last && self.retry.load(Ordering::Acquire),
        })
    }
}

fn online_workers(
    ctx: egui::Context,
) -> (mpsc::SyncSender<OnlineJob>, mpsc::Receiver<OnlineResult>) {
    let (requests, jobs) = mpsc::sync_channel::<OnlineJob>(MAX_VISIBLE_SEARCHES + 1);
    let (answers, results) = mpsc::channel::<OnlineResult>();
    let cache = Arc::new(CoverLookup::new());
    let workers = CoverSource::ALL.map(|source| {
        let (send, receive) = mpsc::channel::<Arc<OnlineSearch>>();
        let answers = answers.clone();
        let ctx = ctx.clone();
        let cache = Arc::clone(&cache);
        std::thread::Builder::new()
            .name("music-cover-provider".into())
            .spawn(move || {
                let mut provider = CoverSearch::new(source);
                for search in receive {
                    if search.finished.load(Ordering::Acquire) {
                        continue;
                    }
                    let result = provider.download(
                        &search.job.query,
                        search.job.art_track.as_deref(),
                        &|| search.finished.load(Ordering::Acquire),
                    );
                    if search.finished.load(Ordering::Acquire) {
                        continue;
                    }
                    let retry = result.is_err();
                    let artwork = result
                        .ok()
                        .flatten()
                        .as_deref()
                        .and_then(decode_image)
                        .and_then(prepare_artwork);
                    if let Some(result) = search.finish(artwork, retry) {
                        if let Some(artwork) = &result.artwork {
                            cache.save(&result.job.query, &artwork.jpeg);
                        }
                        send_online_result(&answers, &ctx, result);
                    }
                }
            })
            .expect("online cover provider");
        send
    });
    std::thread::Builder::new()
        .name("music-cover-dispatch".into())
        .spawn(move || {
            for job in jobs {
                cover_diagnostic("checking for a front cover");
                if let Some(artwork) = cache
                    .cached(&job.query)
                    .as_deref()
                    .and_then(decode_image)
                    .and_then(prepare_artwork)
                {
                    send_online_result(
                        &answers,
                        &ctx,
                        OnlineResult {
                            job,
                            artwork: Some(artwork),
                            retry: false,
                        },
                    );
                    continue;
                }
                let search = Arc::new(OnlineSearch {
                    job,
                    finished: AtomicBool::new(false),
                    remaining: AtomicUsize::new(workers.len()),
                    retry: AtomicBool::new(false),
                });
                for worker in &workers {
                    if worker.send(Arc::clone(&search)).is_err()
                        && let Some(result) = search.finish(None, true)
                    {
                        send_online_result(&answers, &ctx, result);
                    }
                }
            }
        })
        .expect("online cover dispatcher");
    (requests, results)
}

fn send_online_result(
    answers: &mpsc::Sender<OnlineResult>,
    ctx: &egui::Context,
    result: OnlineResult,
) {
    cover_diagnostic(if result.artwork.is_some() {
        "cover ready"
    } else if result.retry {
        "cover service unavailable, will retry"
    } else {
        "no matching cover available"
    });
    if answers.send(result).is_ok() {
        ctx.request_repaint();
    }
}

struct OnlineAttempt {
    query: CoverQuery,
    retry_at: Option<Instant>,
}

struct ArtworkEntry {
    last_seen: u64,
    artwork: Option<Artwork>,
    art_track: Option<String>,
}

#[derive(Clone)]
pub struct Artwork {
    pub texture: egui::TextureHandle,
    pub colors: [egui::Color32; 4],
    pub jpeg: Arc<Vec<u8>>,
}

impl Artwork {
    pub fn paint(&self, ui: &egui::Ui, rect: egui::Rect, radius: u8) {
        let size = self.texture.size_vec2();
        let aspect = size.x / size.y;
        let target = rect.width() / rect.height();
        let uv_size = if aspect > target {
            egui::vec2(target / aspect, 1.0)
        } else {
            egui::vec2(1.0, aspect / target)
        };
        egui::Image::new((self.texture.id(), rect.size()))
            .uv(egui::Rect::from_center_size(egui::pos2(0.5, 0.5), uv_size))
            .corner_radius(radius)
            .paint_at(ui, rect);
    }
}

pub struct Catalog {
    requests: mpsc::Sender<Job>,
    returned: mpsc::Receiver<Result>,
    priorities: VecDeque<Job>,
    scan: VecDeque<PathBuf>,
    scheduled: HashSet<ArtworkKey>,
    running: bool,
    artwork: HashMap<ArtworkKey, ArtworkEntry>,
    online_requests: mpsc::SyncSender<OnlineJob>,
    online_results: mpsc::Receiver<OnlineResult>,
    online_attempts: HashMap<ArtworkKey, OnlineAttempt>,
    online_running: usize,
    clock: u64,
}

impl Catalog {
    pub fn apply_recognized_cover(
        &mut self,
        ctx: &egui::Context,
        track: &Track,
        bytes: &[u8],
    ) -> bool {
        let Some(query) = CoverQuery::for_track(track) else {
            return false;
        };
        let Some(artwork) = decode_image(bytes).and_then(prepare_artwork) else {
            return false;
        };
        CoverLookup::new().save(&query, &artwork.jpeg);
        let key = ArtworkKey {
            path: track.path.clone(),
            custom: track.cover.clone(),
        };
        if track.cover.is_none()
            && let Some(entry) = self.artwork.get_mut(&key)
        {
            entry.last_seen = self.clock;
            entry.artwork = Some(upload_artwork(ctx, artwork));
        }
        true
    }

    pub fn new(ctx: egui::Context, tracks: &[Track]) -> Self {
        let (requests, jobs) = mpsc::channel::<Job>();
        let (answers, returned) = mpsc::channel();
        let (online_requests, online_results) = online_workers(ctx.clone());
        std::thread::Builder::new()
            .name("music-library-tags".into())
            .spawn(move || {
                let cached_covers = CoverLookup::new();
                for job in jobs {
                    let tagged = if is_video(&job.key.path) {
                        None
                    } else {
                        let options = ParseOptions::new()
                            .read_properties(false)
                            .read_cover_art(job.art);
                        Probe::open(&job.key.path)
                            .ok()
                            .and_then(|probe| probe.guess_file_type().ok())
                            .and_then(|probe| probe.options(options).read().ok())
                    };
                    let tags = tagged
                        .as_ref()
                        .and_then(|file| file.primary_tag().or_else(|| file.first_tag()));
                    let artwork = job
                        .art
                        .then(|| read_artwork(&job.key, tags))
                        .flatten()
                        .or_else(|| {
                            let bytes = cached_covers.cached(job.cached_cover.as_ref()?)?;
                            prepare_artwork(decode_image(&bytes)?)
                        });
                    let art_track = if job.art && artwork.is_none() {
                        tags.and_then(|tag| {
                            let url = tag.get_string(&ItemKey::Comment)?;
                            [ItemKey::Description, ItemKey::PodcastDescription]
                                .iter()
                                .find_map(|field| {
                                    art_track_id(url, tag.get_string(field)?).map(str::to_owned)
                                })
                        })
                    } else {
                        None
                    };
                    let tags = tags.map(|tag| Tags {
                        title: tag.title().map(|value| value.trim().to_owned()),
                        artist: tag.artist().map(|value| value.trim().to_owned()),
                        album: tag.album().map(|value| value.trim().to_owned()),
                        album_artist: tag
                            .get_string(&ItemKey::AlbumArtist)
                            .map(|value| value.trim().to_owned()),
                        disc: tag.disk(),
                        number: tag.track(),
                    });
                    if answers
                        .send(Result {
                            job,
                            tags,
                            artwork,
                            art_track,
                        })
                        .is_err()
                    {
                        return;
                    }
                    ctx.request_repaint();
                }
            })
            .expect("library metadata worker");
        let mut catalog = Self {
            requests,
            returned,
            priorities: VecDeque::new(),
            scan: VecDeque::new(),
            scheduled: HashSet::new(),
            running: false,
            artwork: HashMap::new(),
            online_requests,
            online_results,
            online_attempts: HashMap::new(),
            online_running: 0,
            clock: 0,
        };
        catalog.scan(tracks);
        catalog
    }

    pub fn scan(&mut self, tracks: &[Track]) {
        self.scan.extend(
            tracks
                .iter()
                .filter(|track| !track.indexed && !is_video(&track.path))
                .map(|track| track.path.clone()),
        );
        self.dispatch();
    }

    fn dispatch(&mut self) {
        if self.running {
            return;
        }
        let job = self.priorities.pop_front().or_else(|| {
            self.scan.pop_front().map(|path| Job {
                key: ArtworkKey { path, custom: None },
                art: false,
                cached_cover: None,
            })
        });
        if let Some(job) = job {
            self.running = self.requests.send(job).is_ok();
        }
    }

    pub fn get(&mut self, track: &Track, request: ArtworkRequest) -> Option<&Artwork> {
        let key = ArtworkKey {
            path: track.path.clone(),
            custom: track.cover.clone(),
        };
        self.clock += 1;
        if !self.artwork.contains_key(&key) && self.scheduled.insert(key.clone()) {
            let job = Job {
                key: key.clone(),
                art: true,
                cached_cover: CoverQuery::for_track(track),
            };
            if request == ArtworkRequest::Playing {
                self.priorities.push_front(job);
            } else {
                self.priorities.push_back(job);
            }
            self.dispatch();
        }
        let online_limit = MAX_VISIBLE_SEARCHES + usize::from(request == ArtworkRequest::Playing);
        if request != ArtworkRequest::Local
            && self.online_running < online_limit
            && track.indexed
            && !is_video(&track.path)
            && let Some(entry) = self.artwork.get(&key)
            && entry.artwork.is_none()
            && let Some(query) = CoverQuery::for_track(track)
            && self.online_attempts.get(&key).is_none_or(|attempt| {
                attempt.query != query
                    || attempt.retry_at.is_some_and(|time| Instant::now() >= time)
            })
            && self
                .online_requests
                .try_send(OnlineJob {
                    key: key.clone(),
                    query: query.clone(),
                    art_track: entry.art_track.clone(),
                })
                .is_ok()
        {
            self.online_attempts.insert(
                key.clone(),
                OnlineAttempt {
                    query,
                    retry_at: None,
                },
            );
            self.online_running += 1;
        }
        let entry = self.artwork.get_mut(&key)?;
        entry.last_seen = self.clock;
        entry.artwork.as_ref()
    }

    pub fn poll(&mut self, ctx: &egui::Context, tracks: &mut [Track]) -> bool {
        while let Ok(result) = self.online_results.try_recv() {
            self.online_running -= 1;
            let key = result.job.key;
            if result.retry
                && let Some(attempt) = self.online_attempts.get_mut(&key)
                && attempt.query == result.job.query
            {
                attempt.retry_at = Some(Instant::now() + COVER_RETRY_DELAY);
                ctx.request_repaint_after(COVER_RETRY_DELAY);
            }
            if let Some(artwork) = result.artwork
                && tracks.iter().any(|track| {
                    track.path == key.path
                        && track.cover == key.custom
                        && CoverQuery::for_track(track).as_ref() == Some(&result.job.query)
                })
                && let Some(entry) = self.artwork.get_mut(&key)
                && entry.artwork.is_none()
            {
                entry.last_seen = self.clock;
                entry.artwork = Some(upload_artwork(ctx, artwork));
            }
        }
        let Ok(result) = self.returned.try_recv() else {
            return false;
        };
        self.running = false;
        let track = tracks
            .iter_mut()
            .find(|track| track.path == result.job.key.path);
        let mut updated = false;
        if let Some(track) = track {
            if !track.indexed && !is_video(&track.path) {
                track.indexed = true;
                updated = true;
                if let Some(tags) = result.tags {
                    if let Some(title) = tags.title.filter(|value| !value.is_empty()) {
                        track.title = title;
                    }
                    if let Some(artist) = tags.artist.filter(|value| !value.is_empty()) {
                        track.artist = artist;
                    }
                    if let Some(album) = tags.album.filter(|value| !value.is_empty()) {
                        track.album = album;
                    }
                    track.album_artist = tags.album_artist.unwrap_or_default();
                    track.disc = tags.disc.unwrap_or_default();
                    track.number = tags.number.unwrap_or_default();
                }
            }
            if result.job.art && track.cover == result.job.key.custom {
                let artwork = result.artwork.map(|image| upload_artwork(ctx, image));
                self.artwork.insert(
                    result.job.key.clone(),
                    ArtworkEntry {
                        last_seen: self.clock,
                        artwork,
                        art_track: result.art_track,
                    },
                );
                if self.artwork.len() > CACHE_SIZE
                    && let Some(key) = self
                        .artwork
                        .iter()
                        .min_by_key(|(_, entry)| entry.last_seen)
                        .map(|(key, _)| key.clone())
                {
                    self.artwork.remove(&key);
                    self.online_attempts.remove(&key);
                }
            }
        }
        self.scheduled.remove(&result.job.key);
        self.dispatch();
        updated
    }
}

fn upload_artwork(ctx: &egui::Context, image: ArtworkImage) -> Artwork {
    Artwork {
        texture: ctx.load_texture("album-art", image.pixels, egui::TextureOptions::LINEAR),
        colors: image.colors,
        jpeg: image.jpeg,
    }
}

fn decode_image(bytes: &[u8]) -> Option<image::DynamicImage> {
    if bytes.len() as u64 > COVER_LIMIT {
        return None;
    }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    reader.decode().ok()
}

fn read_artwork(key: &ArtworkKey, tag: Option<&lofty::tag::Tag>) -> Option<ArtworkImage> {
    const IMAGE_EXTENSIONS: [&str; 5] = ["jpg", "jpeg", "png", "bmp", "webp"];
    let read = |path: &Path| {
        (std::fs::metadata(path).ok()?.len() <= COVER_LIMIT)
            .then(|| std::fs::read(path).ok())
            .flatten()
    };
    let image = key
        .custom
        .as_deref()
        .and_then(read)
        .as_deref()
        .and_then(decode_image)
        .or_else(|| {
            let pictures = tag?.pictures();
            pictures
                .iter()
                .find(|picture| picture.pic_type() == PictureType::CoverFront)
                .or_else(|| pictures.first())
                .and_then(|picture| decode_image(picture.data()))
        })
        .or_else(|| {
            IMAGE_EXTENSIONS.into_iter().find_map(|ext| {
                read(&key.path.with_extension(ext))
                    .as_deref()
                    .and_then(decode_image)
            })
        })
        .or_else(|| {
            let album = normalize_metadata(&tag?.album()?);
            let folder = key.path.parent()?;
            let folder_name = folder.file_name()?.to_str()?;
            if album.is_empty() || normalize_metadata(folder_name) != album {
                return None;
            }
            ["cover", "folder", "front", "album"]
                .into_iter()
                .find_map(|name| {
                    IMAGE_EXTENSIONS.into_iter().find_map(|ext| {
                        read(&folder.join(name).with_extension(ext))
                            .as_deref()
                            .and_then(decode_image)
                    })
                })
        })?;
    prepare_artwork(image)
}

fn prepare_artwork(image: image::DynamicImage) -> Option<ArtworkImage> {
    let palette = image.thumbnail_exact(2, 2).into_rgb8();
    let colors = std::array::from_fn(|i| {
        let [red, green, blue] = palette.get_pixel((i % 2) as u32, (i / 2) as u32).0;
        egui::Color32::from_rgb(red, green, blue)
    });
    let image = image.thumbnail(512, 512);
    let mut jpeg = Vec::new();
    let rgb = image.to_rgb8();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 84)
        .encode(
            rgb.as_raw(),
            rgb.width(),
            rgb.height(),
            image::ExtendedColorType::Rgb8,
        )
        .ok()?;
    let rgba = image.into_rgba8();
    let pixels = egui::ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    );
    Some(ArtworkImage {
        pixels,
        colors,
        jpeg: Arc::new(jpeg),
    })
}
