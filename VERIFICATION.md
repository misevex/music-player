# Verification — Luma 0.4

Native Rust GNU release built on Windows 11, 2026-12-21 (local date).

Passed automated checks:

- Rustfmt for modules and all four included view files.
- Clippy across all targets with warnings denied.
- 16 offline tests: library import/durations, runtime loading, stream labels,
  Persian and LRC parsing, bounded untrusted timestamp expansion, device
  classification, shared Computer-container regression, URL escaping, lyric
  version/duration matching, ambiguous artist rejection, full-query cache
  validation/persistence, latest-job cancellation, and Retry-After seconds/date.
- Both ignored integration tests were explicitly run: native playback and the
  live LRCLIB HTTPS API. The latter returned 47 timed lines; no lyric text was
  printed. Native playback covered H.264 video, two audio streams, Persian
  subtitles, stream selection, delay, speed and MP3 embedded cover/tags.
- Optimized 0.4 release build with thin LTO. The native playback DLL remains a
  required sibling of Luma.exe. The HTTP client adds no third-party Rust library;
  it uses Windows WinHTTP with certificate validation and system proxy support.

Observed in the native 0.3 online-lyrics UI and playback diagnostics:

- Generated silent MP3, known example song metadata, no LRC: automatic online
  lookup completed, 47 timed lines, LRCLIB source, playback continued.
- Lyrics UI exposed timestamp jump controls and Search again. With playback
  paused, Search again completed, incremented lyric revision and left playback
  paused. This exercises the cross-thread wakeup path without continuous redraws.
- After fully closing/restarting and replaying, the same 47 lines loaded from
  LRCLIB / saved offline, exercising the disk cache through the actual player.
- Test profiles are isolated under .local. Service lyric text is not reproduced
  in screenshots or verification logs. The test MP3 is generated silence; this
  verifies integration and timing plumbing, not subjective sound quality.

Previously verified native playback/UI retained in this update: upright video
rendering and Persian subtitles inside the picture; Light/Dark themes; custom
Windows-style maximize, restore and close controls; F11/Escape; real embedded
covers; local lyric click-to-seek reaching exactly 80.0 seconds; three real audio
endpoints, Windows device images, acknowledged WASAPI output switching, and
onboard Realtek no longer being labelled Bluetooth. The normal user library is
preserved when replacing the executable.

## Resource baseline

These earlier 0.2 samples predate online lookup and are not a new 0.3 benchmark.
Low power on, i5-13420H (12 logical CPUs), RTX 4050 Laptop GPU, 1280x820 window,
generated media, optional diagnostic JSON/mpv logging enabled.

| State | Interval | Total process CPU | Approx. total-machine CPU | Working set | Private bytes |
| --- | ---: | ---: | ---: | ---: | ---: |
| Music, cover visible | 10.07 s | 1703 ms | 1.41% | 232 MiB | 335 MiB |
| Paused, settled Lyrics | 10.04 s | 328 ms | 0.27% | 255 MiB | 365 MiB |
| 960x540 30fps video | 10.01 s | 3359 ms | 2.80% | 303 MiB | 464 MiB |

Video used d3d11va-copy. Frame-drop count stayed at 1 (no new drops) during that
sample, decoder drops were 0. These short measurements exclude GPU/compositor
allocations and establish no advantage over Windows Media Player or universal
frame-rate/power/codec coverage. Idle CPU is low, not claimed to be zero.

Online work is triggered per active song, not by scanning a library. A sleeping
worker holds at most one pending job and one result. Responses are capped at 2 MB,
cache at 128 records / 32 MiB. HTTP operations have timeouts and Retry-After is
honoured. Cache TTL is 30 days for matches, six hours for misses; transient network
failures are not cached as misses. Manual retry bypasses cache, not server cooldowns.

## Limits

LRCLIB coverage and record quality vary. Correct artist/title and matching
version/duration are needed for trustworthy sync. Plain text remains unsynced;
there is no automatic transcription, generated timing or word-level karaoke.
The app sends only track title, artist, album and duration; no audio or file paths.
Local/embedded timed lyrics take priority. Online lyrics can be disabled in Settings.
The client identifies this unpublished local build in its User-Agent; set a real
project homepage/contact there before publishing it as a public application.

Physical Bluetooth/AirPods battery reporting, left/right/case charge, hot-disconnect
switching, 4K/HDR, all codecs and uncommon subtitle encodings are not comprehensively
tested. Device photos depend on Windows metadata or a chosen local image.

## Reference-based listening view (0.4)

Replaced the boxed music stage and full-width floating dock with one continuous
canvas: large cover/transport left and centered lyrics right. Inspected Dark and
Light at 1280x820 with original English/Persian LRC fixtures. Verified the new
seek bar reaching the Persian line at 32 seconds while paused, the artwork
expansion/return, and opening the queue as an overlay without shifting the cover.
The active lyric follows the middle of its column, surrounding lines fade at the
viewport edges, and only visible rows are laid out. Windows caption controls and
online lyric lookup remain in place. The GPU cover surface remains 640x640 during
zoom; there is no continuous full-window blur or background animation. Optional
text softening is disabled in Low power and Reduce motion modes.

Clippy passed; 16 offline tests passed. Existing playback and HTTPS integrations
were not re-run for this view-only update. The earlier CPU/RAM samples above are
historical baselines, not fresh 0.4 measurements.

The 0.4 artwork theme was checked in the Release app using two distinct embedded
covers. Switching songs changed the background from warm copper to cool teal.
Persian lyrics were right aligned, the active line followed a click to 32 seconds,
and both Light and Dark rendered the same cover with different background intensity.

## Music Player | Xdia 0.5

The start page, two-tab navigation, playback dock, Up next and Settings were
checked in the desktop app. Two separate controls entered fullscreen for music
and video. The music toolbar button restored its previous window size and Escape
restored the video window. The lyric parser test covers mixed Persian and English,
letter-boundary spacing and safe highlight spans. Timed examples exercised both
languages and two paragraphs at one timestamp. The generated examples are silent.
17 unit tests passed. Two opt-in integration checks were skipped by the default
suite. No new resource benchmark was run for this visual update.

## Music Player | Xdia 0.5.2

The Windows app reproduced a 48-pixel black strip after entering fullscreen from
a maximized 1920 × 1032 window. The revised transition restores the window
before entering fullscreen and returns to maximized on exit. On the same
1920 × 1080 display, lyrics and 16:9 video reached the bottom edge. Escape
returned to 1920 × 1032. Settings opened the audio output picker, and the
Now playing view omitted queue, audio output, lyric timing and manual lyric
search controls. The automated equalizer check uses the bundled mpv runtime
to apply the configured filter and remove it when switched off.

## Music Player | Xdia 0.5.3

The desktop test switched from Lines to Word Wall in Settings and kept playing
the current song. An enhanced LRC fixture displayed only the first three
Persian words after seeking to six seconds. Later cues filled the same fixed
positions. English and mixed Persian-English phrases displayed in reading order.
The mixed line used estimated word timing and showed that label in Now playing.
Twenty automated tests passed. The two opt-in integrations were skipped.

## Music Player | Xdia 0.5.4

The Windows HTTPS client received a word-synchronized Lyricsfile from LRCLIB
for Blinding Lights. The integration test required parsed word cues on at least
one complete line. Fixture tests verify that absolute word times take priority
over legacy line times and that malformed Lyricsfile data falls back to LRC.
The standard suite passed 21 tests.

## Music Player | Xdia 0.5.5

The standard suite passed 24 tests. New coverage checks common English
inflections, Persian spelling and suffix variants, and multiple distinct
accents in a mixed-language Word Wall phrase.
Desktop checks showed distinct icons for Persian words and for an English
phrase containing mountains, quiet and lake.

## Music Player | Xdia 0.5.6

The Windows app displayed white Vazirmatn ExtraBold lyrics and the full-color
3D bell for the Persian cue, then rendered English text, bell and moon over
three rows. The design was checked in Dark and Light. The release includes the
font and all 34 images along with both licenses. Twenty-four tests passed.

## Music Player | Xdia 0.5.8

The standard suite passed 25 tests. A mixed-language regression test covers
words that use color alone and words that show both color and an emoji.

## Music Player | Xdia 0.5.9

The Windows app displayed the new Lines font and full-color emoji. Library
showed a tagged album, its artwork and both tracks in order. The Windows
media-session integration test confirmed album metadata and thumbnail,
sent Pause and Next through Windows, and verified that the second track
had no inherited thumbnail. Now playing and Library also showed the
coverless track without artwork despite a shared cover.jpg in the folder.
The standard suite passed 25 tests. The opt-in Persian subtitle/video
check also passed.
