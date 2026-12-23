$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
foreach ($module in @('Microsoft.PowerShell.Management', 'Microsoft.PowerShell.Utility', 'Microsoft.PowerShell.Security')) {
    Import-Module (Join-Path $PSHOME ('Modules/' + $module + '/' + $module + '.psd1'))
}

$exe = $env:MUSIC_PLAYER_UPDATE_EXE
$installRoot = [IO.Path]::GetDirectoryName($exe)
$stage = $env:MUSIC_PLAYER_UPDATE_FOLDER
$payload = Join-Path $stage 'payload'
$backup = Join-Path $stage 'backup'
$files = [ordered]@{
    'libmpv-2.dll' = 'libmpv-2.dll'
    'RUNTIME-NOTICES.md' = 'RUNTIME-NOTICES.md'
    'licenses/Fluent-Emoji-LICENSE.txt' = 'licenses/Fluent-Emoji-LICENSE.txt'
    'licenses/Vazirmatn-OFL.txt' = 'licenses/Vazirmatn-OFL.txt'
    'vcruntime140.dll' = 'vcruntime140.dll'
    'Music Player.exe' = [IO.Path]::GetFileName($exe)
}

function Assert-RegularPath([string]$path) {
    if (Test-Path -LiteralPath $path) {
        $attributes = [IO.File]::GetAttributes($path)
        if ($attributes -band [IO.FileAttributes]::ReparsePoint) {
            throw ('The update cannot replace a link: ' + $path)
        }
    }
}

function Open-Player {
    $start = New-Object Diagnostics.ProcessStartInfo
    $start.FileName = $exe
    $start.WorkingDirectory = $installRoot
    $start.UseShellExecute = $true
    [void][Diagnostics.Process]::Start($start)
}

if ($env:MUSIC_PLAYER_UPDATE_PHASE -eq 'stage') {
    try {
        $zip = Join-Path $stage 'update.zip'
        [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
        $request = [Net.HttpWebRequest]::Create($env:MUSIC_PLAYER_UPDATE_URL)
        $request.Timeout = 30000
        $request.ReadWriteTimeout = 30000
        $request.MaximumAutomaticRedirections = 4
        $expected = [long]$env:MUSIC_PLAYER_UPDATE_SIZE
        $response = $request.GetResponse()
        try {
            if ($response.ResponseUri.Scheme -ne 'https' -or
                $response.ContentLength -ge 0 -and $response.ContentLength -ne $expected) {
                throw 'GitHub returned an unexpected response.'
            }
            $inputStream = $response.GetResponseStream()
            $outputStream = [IO.File]::Create($zip)
            try {
                $buffer = New-Object byte[] 65536
                $remaining = $expected
                while (($count = $inputStream.Read($buffer, 0, $buffer.Length)) -gt 0) {
                    $remaining -= $count
                    if ($remaining -lt 0) { throw 'The downloaded file is larger than expected.' }
                    $outputStream.Write($buffer, 0, $count)
                }
                if ($remaining -ne 0) { throw 'The download is incomplete.' }
            } finally {
                $outputStream.Dispose()
                $inputStream.Dispose()
            }
        } finally {
            $response.Dispose()
        }
        if ((Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash -ne $env:MUSIC_PLAYER_UPDATE_DIGEST) {
            throw 'The package SHA-256 does not match the GitHub release.'
        }

        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $archive = [IO.Compression.ZipFile]::OpenRead($zip)
        try {
            $total = 0L
            foreach ($entry in $archive.Entries) {
                $name = $entry.FullName.Replace('\', '/')
                if ($name.EndsWith('/')) { continue }
                if (!$files.Contains($name)) { throw ('Unexpected file in package: ' + $name) }
                $total += $entry.Length
                if ($total -gt 512MB) { throw 'The extracted package is too large.' }
                $destination = Join-Path $payload $files[$name]
                [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($destination))
                [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $destination, $false)
            }
        } finally {
            $archive.Dispose()
        }
        foreach ($name in $files.Keys) {
            if ($name -ne 'vcruntime140.dll' -and ![IO.File]::Exists((Join-Path $payload $files[$name]))) {
                throw ('Missing file in package: ' + $name)
            }
        }

        $stagedExe = Join-Path $payload $files['Music Player.exe']
        $stagedVersion = [Diagnostics.FileVersionInfo]::GetVersionInfo($stagedExe).ProductVersion
        if ($stagedVersion -cne $env:MUSIC_PLAYER_UPDATE_VERSION) {
            throw 'The downloaded executable does not match the release version.'
        }
        $oldSignature = Get-AuthenticodeSignature -LiteralPath $exe
        if ($oldSignature.Status -eq 'Valid') {
            $signature = Get-AuthenticodeSignature -LiteralPath $stagedExe
            if ($signature.Status -ne 'Valid' -or
                $signature.SignerCertificate.Subject -cne $oldSignature.SignerCertificate.Subject) {
                throw 'The update is missing a trusted signature from the current publisher.'
            }
        }
        Set-Content -LiteralPath $stagedExe -Stream Zone.Identifier -Encoding Ascii -Value @(
            '[ZoneTransfer]', 'ZoneId=3'
        )
        [IO.File]::Delete($zip)
        exit 0
    } catch {
        [Console]::Error.WriteLine($_.Exception.Message)
        exit 1
    }
}

if ($env:MUSIC_PLAYER_UPDATE_PHASE -ne 'install') { exit 1 }
$changed = New-Object 'System.Collections.Generic.List[string]'
$playerExited = $false
$keepBackup = $false
try {
    $player = Get-Process -Id ([int]$env:MUSIC_PLAYER_UPDATE_PARENT) -ErrorAction SilentlyContinue
    if ($player -and !$player.WaitForExit(30000)) {
        throw 'Music Player did not close in time.'
    }
    $playerExited = $true
    Assert-RegularPath (Join-Path $installRoot 'licenses')
    foreach ($relative in $files.Values) {
        $source = Join-Path $payload $relative
        if (![IO.File]::Exists($source)) { continue }
        $destination = Join-Path $installRoot $relative
        Assert-RegularPath $destination
        [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($destination))
        if ([IO.File]::Exists($destination)) {
            $saved = Join-Path $backup $relative
            [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($saved))
            [IO.File]::Replace($source, $destination, $saved, $false)
        } else {
            [IO.File]::Move($source, $destination)
        }
        $changed.Add($relative)
    }
    Open-Player
} catch {
    $failure = $_.Exception.Message
    for ($i = $changed.Count - 1; $i -ge 0; $i--) {
        try {
            $relative = $changed[$i]
            $destination = Join-Path $installRoot $relative
            $saved = Join-Path $backup $relative
            if ([IO.File]::Exists($saved)) {
                [IO.File]::Replace($saved, $destination, [NullString]::Value, $false)
            } else {
                [IO.File]::Delete($destination)
            }
        } catch {
            $keepBackup = $true
            $failure += [Environment]::NewLine + 'Could not restore ' + $relative + ': ' + $_.Exception.Message
        }
    }
    if ($keepBackup) { $failure += [Environment]::NewLine + 'The backup is in ' + $backup }
    Add-Type -AssemblyName System.Windows.Forms
    [void][Windows.Forms.MessageBox]::Show($failure, 'Music Player update failed')
    if ($playerExited -and !$keepBackup) { Open-Player }
    exit 1
} finally {
    if (!$keepBackup) { Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue }
}
