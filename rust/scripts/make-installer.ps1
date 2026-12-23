# Makes BackRow-Setup.exe, with latest.yml and the blockmap that updates go by, in the folder To.
# Player is the folder with backrow-player.exe and libmpv-2.dll. It needs Node.
param(
  [string]$Player = "$PSScriptRoot\..\package",
  [string]$To = "$PSScriptRoot\..\setup"
)
$ErrorActionPreference = "Stop"
# The one that made BackRow 0.2.0's installer.
$builder = "electron-builder@26.18.0"
$rust = Split-Path $PSScriptRoot
$metadata = cargo metadata --format-version 1 --locked --filter-platform x86_64-pc-windows-msvc --manifest-path "$rust\Cargo.toml" | ConvertFrom-Json
$version = ($metadata.packages | Where-Object { $_.id -eq $metadata.resolve.root }).version

$work = Join-Path ([IO.Path]::GetTempPath()) "backrow-installer"
if (Test-Path $work) { Remove-Item $work -Recurse -Force }
$app = "$work\app"
New-Item -ItemType Directory -Force "$app\licenses", $To | Out-Null

Copy-Item "$Player\backrow-player.exe" "$app\BackRow.exe"
Copy-Item "$Player\libmpv-2.dll" $app
Copy-Item "$rust\installer\licenses\*", "$rust\fonts\*-OFL.txt" "$app\licenses"
$used = [Collections.Generic.HashSet[string]]@($metadata.resolve.nodes.id)
$libraries = $metadata.packages | Where-Object { $used.Contains($_.id) -and $_.name -ne "backrow-player" } | Sort-Object name, version |
  ForEach-Object { "- $($_.name) $($_.version), $(if ($_.license) { $_.license } else { 'see its source' }): $(if ($_.repository) { $_.repository } else { "https://crates.io/crates/$($_.name)" })" }
$about = (Get-Content "$rust\installer\THIRD-PARTY.md" -Raw) + ($libraries -join "`n") + "`n"
[IO.File]::WriteAllText("$app\licenses\THIRD-PARTY.md", $about)

# The name decides the folder it installs in, so it stays the one BackRow 0.2.0 had.
$project = [ordered]@{
  name = "@backrow/desktop"
  productName = "BackRow"
  version = $version
  description = "Watch movies with friends, in sync."
  author = "Omar"
  private = $true
}
[IO.File]::WriteAllText("$work\package.json", ($project | ConvertTo-Json))
Copy-Item "$rust\installer\electron-builder.yml", "$rust\installer\installer.nsh", "$rust\installer\icon.ico" $work

Push-Location $work
try {
  npx --yes $builder --win nsis --x64 --prepackaged app --config electron-builder.yml --publish never
  if ($LASTEXITCODE -ne 0) { throw "electron-builder stopped with $LASTEXITCODE" }
} finally {
  Pop-Location
}
foreach ($file in "BackRow-Setup.exe", "BackRow-Setup.exe.blockmap", "latest.yml") {
  Copy-Item "$work\out\$file" $To
}
Get-Content "$To\latest.yml"
Get-ChildItem $To | Format-Table Name, Length
