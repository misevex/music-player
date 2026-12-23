param(
    [ValidateSet('run', 'check', 'test', 'build', 'lint', 'fmt')]
    [string]$Task = 'run',
    [string]$ProjectRoot = (Split-Path -Parent $PSScriptRoot)
)
$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath $projectRoot
$localCargo = Join-Path $projectRoot '.tools\cargo\bin'
if (Test-Path -LiteralPath (Join-Path $localCargo 'cargo.exe')) {
    $env:CARGO_HOME = Join-Path $projectRoot '.tools\cargo'
    $env:RUSTUP_HOME = Join-Path $projectRoot '.tools\rustup'
    $env:PATH = "$localCargo;$env:PATH"
}
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    throw 'Rust is required. Install it from https://rustup.rs, then reopen PowerShell.'
}
$sysroot = (rustc --print sysroot).Trim()
$hostLine = rustc -vV | Select-String '^host: '
$hostTriple = ($hostLine.ToString() -replace '^host: ', '').Trim()
$bundledTools = Join-Path $sysroot "lib\rustlib\$hostTriple\bin\self-contained"
if (Test-Path -LiteralPath $bundledTools) {
    $env:PATH = "$bundledTools;$env:PATH"
}
$portableMingw = Join-Path $projectRoot '.tools\w64devkit\bin'
if (Test-Path -LiteralPath $portableMingw) {
    $env:PATH = "$portableMingw;$env:PATH"
    # w64devkit folds exception helpers into libgcc; Rust also requests gcc_eh.
    # Use the matching Rust-distributed import/static libraries as a fallback.
    $rustNativeLibraries = Join-Path $sysroot "lib\rustlib\$hostTriple\lib\self-contained"
    $env:LIBRARY_PATH = "$rustNativeLibraries;$env:LIBRARY_PATH"
}
switch ($Task) {
    'run' {
        cargo build --locked --release
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
        Copy-Item -LiteralPath 'runtime\libmpv-2.dll' -Destination 'target\release\libmpv-2.dll' -Force
        & '.\target\release\luma-player.exe'
    }
    'build' {
        cargo build --locked --release
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

        $targetRoot = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
        if ($env:CARGO_BUILD_TARGET) {
            $targetRoot = Join-Path $targetRoot $env:CARGO_BUILD_TARGET
        }
        $exe = Get-Item -LiteralPath (Join-Path $targetRoot 'release\luma-player.exe')
        $version = $exe.VersionInfo.ProductVersion
        if (-not $version -or $version -notmatch '^\d+\.\d+\.\d+(?:[-+][\w.-]+)?$') {
            throw 'The Windows executable is missing a valid product version.'
        }
        $release = Join-Path $projectRoot "dist\Music Player $version"
        $licenses = Join-Path $release 'licenses'
        New-Item -ItemType Directory -Force -Path $licenses | Out-Null
        Copy-Item -LiteralPath $exe.FullName -Destination (Join-Path $release 'Music Player.exe') -Force
        Copy-Item -LiteralPath 'runtime\libmpv-2.dll' -Destination $release -Force
        Copy-Item -LiteralPath 'runtime\README.md' -Destination (Join-Path $release 'RUNTIME-NOTICES.md') -Force
        Copy-Item -LiteralPath 'assets\lyrics\Fluent-Emoji-LICENSE.txt','assets\lyrics\Vazirmatn-OFL.txt' -Destination $licenses -Force
        if ($hostTriple -eq 'x86_64-pc-windows-msvc' -and $env:VCToolsRedistDir) {
            $crt = Join-Path $env:VCToolsRedistDir 'x64\Microsoft.VC143.CRT\vcruntime140.dll'
            if (Test-Path -LiteralPath $crt) {
                Copy-Item -LiteralPath $crt -Destination $release -Force
            }
        }
        Write-Output $release
    }
    'check' { cargo check --locked }
    'test' { cargo test --locked }
    'lint' { cargo clippy --locked --all-targets -- -D warnings }
    'fmt' {
        cargo fmt --all -- --check
        if ($LASTEXITCODE -eq 0) { rustfmt --edition 2024 --check src/design.rs }
        if ($LASTEXITCODE -eq 0) { rustfmt --edition 2024 --check src/surface.rs }
        if ($LASTEXITCODE -eq 0) { rustfmt --edition 2024 --check src/experience.rs }
        if ($LASTEXITCODE -eq 0) { rustfmt --edition 2024 --check src/focus.rs }
        if ($LASTEXITCODE -eq 0) { rustfmt --edition 2024 --check src/home.rs }
    }
}
exit $LASTEXITCODE
