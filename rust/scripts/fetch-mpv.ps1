# Downloads libmpv-2.dll, which the player loads, into the folder given (vendor by default).
# It takes zhongfly's newest LGPL build: https://github.com/zhongfly/mpv-winbuild
param([string]$To = "$PSScriptRoot\..\vendor")
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

$headers = @{ "User-Agent" = "mpv-download" }
if ($env:GITHUB_TOKEN) { $headers["Authorization"] = "Bearer $env:GITHUB_TOKEN" }
$release = Invoke-RestMethod "https://api.github.com/repos/zhongfly/mpv-winbuild/releases/latest" -Headers $headers
# Not the -v3 build, which needs a processor from about 2015 or later.
$asset = $release.assets | Where-Object { $_.name -match '^mpv-dev-lgpl-x86_64-\d+.*\.7z$' } | Select-Object -First 1
if (-not $asset) { throw "Release $($release.tag_name) has no LGPL libmpv for x86_64" }

New-Item -ItemType Directory -Force $To | Out-Null
$archive = Join-Path ([IO.Path]::GetTempPath()) $asset.name
Invoke-WebRequest $asset.browser_download_url -OutFile $archive
$hash = "sha256:" + (Get-FileHash $archive -Algorithm SHA256).Hash.ToLower()
if ($asset.digest -and $asset.digest -ne $hash) { throw "$($asset.name) doesn't match the checksum GitHub gives for it" }

$sevenZip = @("7z", "$env:ProgramFiles\7-Zip\7z.exe") | Where-Object { Get-Command $_ -ErrorAction SilentlyContinue } | Select-Object -First 1
if ($sevenZip) { & $sevenZip e $archive "-o$To" libmpv-2.dll -y | Out-Null } else { tar -xf $archive -C $To libmpv-2.dll }
Remove-Item $archive
if (-not (Test-Path "$To\libmpv-2.dll")) { throw "Couldn't unpack libmpv-2.dll. Installing 7-Zip helps." }
Write-Host "libmpv-2.dll from $($asset.name)"
