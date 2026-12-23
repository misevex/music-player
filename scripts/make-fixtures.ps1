$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath (Split-Path -Parent $PSScriptRoot)
$ffmpegTool = Get-ChildItem '.tools\ffmpeg' -Recurse -Filter ffmpeg.exe | Select-Object -First 1 -ExpandProperty FullName
if (-not $ffmpegTool) { throw 'Project-local FFmpeg not found.' }
New-Item -ItemType Directory -Force -Path '.local\fixtures\music' | Out-Null
@'
1
00:00:00,000 --> 00:03:00,000
زیرنویس فارسی — آزمون پخش داخل برنامه
Luma subtitle & frame orientation check
'@ | Set-Content -LiteralPath '.local\fixtures\Engine check.fa.srt' -Encoding utf8
@'
[00:00.00]A quiet room, an open window
[00:08.00]The city moves beneath the rain
[00:16.00]We let the passing hours wander
[00:24.00]And find our way back home again
[00:32.00]سلام به شب، به نور پنجره
[00:40.00]صدای دور، هوای خاطره
[00:48.00]The music stays a little longer
[00:56.00]A little light before the day
[01:04.00]A quiet room, an open window
[01:12.00]The city moves beneath the rain
[01:20.00]We let the passing hours wander
[01:28.00]And find our way back home again
'@ | Set-Content -LiteralPath '.local\fixtures\music\Tagged cover test.lrc' -Encoding utf8
Copy-Item -LiteralPath 'C:\Windows\Fonts\segoeuib.ttf' -Destination '.tools\test-font.ttf' -Force
& $ffmpegTool -hide_banner -loglevel error -y -f lavfi -i 'gradients=s=800x800:c0=0x1d3b67:c1=0xec996e:x0=0:y0=0:x1=800:y1=800' -vf "drawbox=x=105:y=105:w=590:h=590:color=white@0.2:t=2,drawtext=fontfile=.tools/test-font.ttf:text=LUMA:x=98:y=485:fontsize=106:fontcolor=white,drawtext=fontfile=.tools/test-font.ttf:text=COVER TEST:x=108:y=620:fontsize=26:fontcolor=white" -frames:v 1 '.local\fixtures\music\cover.jpg'
if ($LASTEXITCODE -ne 0) { throw 'Cover fixture failed' }
& $ffmpegTool -hide_banner -loglevel error -y -f lavfi -i 'anullsrc=r=48000:cl=stereo' -i '.local\fixtures\music\cover.jpg' -map 0:a -map 1:v -t 180 -c:a libmp3lame -q:a 5 -c:v copy -id3v2_version 3 -metadata title='Midnight in motion' -metadata artist='Luma Test Studio' -metadata album='The glass sessions' -metadata:s:v title='Album cover' -metadata:s:v comment='Cover (front)' -disposition:v attached_pic '.local\fixtures\music\Tagged cover test.mp3'
if ($LASTEXITCODE -ne 0) { throw 'Tagged music fixture failed' }
& $ffmpegTool -hide_banner -loglevel error -y -f lavfi -i 'testsrc2=size=960x540:rate=30:duration=180' -f lavfi -i 'anullsrc=r=48000:cl=stereo' -f lavfi -i 'anullsrc=r=48000:cl=stereo' -i '.local\fixtures\Engine check.fa.srt' -map 0:v -map 1:a -map 2:a -map 3:s -vf 'drawtext=fontfile=.tools/test-font.ttf:text=TOP LEFT:x=24:y=20:fontsize=40:fontcolor=white:box=1:boxcolor=black@0.7' -t 180 -c:v libx264 -preset ultrafast -crf 28 -threads 2 -c:a aac -b:a 64k -c:s srt -metadata title='Luma video engine check' -metadata:s:a:0 title='Reference audio' -metadata:s:a:0 language=eng -metadata:s:a:1 title='Second audio track' -metadata:s:a:1 language=fas -metadata:s:s:0 language=fas -metadata:s:s:0 title='Persian subtitles' -disposition:s:0 default '.local\fixtures\Engine check.mkv'
if ($LASTEXITCODE -ne 0) { throw 'Video fixture failed' }
Get-ChildItem '.local\fixtures' -Recurse -File | Select-Object Name,Length
