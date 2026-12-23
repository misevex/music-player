# Playback runtime

Place `libmpv-2.dll` here. `scripts/dev.ps1 build` copies it beside the executable.
No codec pack or external video-player process is used.

This workspace uses the non-v3 x86-64 build from:
https://github.com/shinchiro/mpv-winbuild-cmake/releases/tag/20261210

Archive: `mpv-dev-x86_64-20261210-git-afd386480c.7z`.
The DLL is a native runtime containing mpv, FFmpeg and subtitle dependencies.
It is ignored by Git because of its size. Keep it with the app when copying it.

Upstream source and licensing:

- mpv: https://github.com/mpv-player/mpv
- Build scripts: https://github.com/shinchiro/mpv-winbuild-cmake
- mpv license information: https://github.com/mpv-player/mpv/blob/master/Copyright
- FFmpeg legal and source information: https://ffmpeg.org/legal.html

The mpv client headers are ISC licensed; the core and bundled dependency
licenses apply separately to the runtime. Retain upstream notices and satisfy
their source obligations when distributing a packaged release.
