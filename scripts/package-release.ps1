param(
    [Parameter(Mandatory)]
    [ValidatePattern('^\d+\.\d+\.\d+$')]
    [string]$Version
)

$ErrorActionPreference = 'Stop'
$dist = Join-Path (Split-Path -Parent $PSScriptRoot) 'dist'
$release = Join-Path $dist "Music Player $Version"
$exe = Get-Item -LiteralPath (Join-Path $release 'Music Player.exe')
if ($exe.VersionInfo.ProductVersion -ne $Version) {
    throw "The executable does not match version $Version."
}

$signature = Get-AuthenticodeSignature -FilePath $exe.FullName
if ($signature.Status -ne 'Valid') {
    throw "The executable must have a trusted Authenticode signature (status: $($signature.Status))."
}
$publisher = $signature.SignerCertificate.GetNameInfo(
    [System.Security.Cryptography.X509Certificates.X509NameType]::SimpleName,
    $false
)
if ($publisher -ne 'Medlin Team') {
    throw "Expected a Medlin Team signing certificate. Found: $publisher"
}
if (!$signature.TimeStamperCertificate) {
    throw 'The executable must have a trusted signing timestamp.'
}

$packageFiles = @('Music Player.exe', 'libmpv-2.dll', 'RUNTIME-NOTICES.md', 'licenses')
if (Test-Path -LiteralPath (Join-Path $release 'vcruntime140.dll')) {
    $packageFiles += 'vcruntime140.dll'
}
$inputs = $packageFiles | ForEach-Object { (Get-Item -LiteralPath (Join-Path $release $_)).FullName }
$zip = Join-Path $dist "Music-Player-$Version-Windows-x64.zip"
Compress-Archive -LiteralPath $inputs -DestinationPath $zip
$checksum = Get-FileHash -LiteralPath $zip -Algorithm SHA256
"$($checksum.Hash.ToLowerInvariant())  $([IO.Path]::GetFileName($zip))" |
    Set-Content -LiteralPath "$zip.sha256" -Encoding ascii
Get-Item -LiteralPath $zip,"$zip.sha256"
