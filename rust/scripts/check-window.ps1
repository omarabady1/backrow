# Opens the built player on the test clip and takes pictures of the screen, for the GitHub check.
param([string]$Player, [string]$Pictures)
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
New-Item -ItemType Directory -Force $Pictures | Out-Null

Add-Type -Name Window -Namespace Check -MemberDefinition '[DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr w, int x, int y, int width, int height, bool repaint);'

function Picture($name) {
  $screen = [System.Windows.Forms.SystemInformation]::VirtualScreen
  $bitmap = New-Object System.Drawing.Bitmap $screen.Width, $screen.Height
  $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
  $graphics.CopyFromScreen($screen.Location, [System.Drawing.Point]::Empty, $screen.Size)
  $bitmap.Save("$Pictures\$name.png")
  # The log gets a small copy, so the result can be seen without downloading anything.
  $small = New-Object System.Drawing.Bitmap $bitmap, 960, ([int](960 * $screen.Height / $screen.Width))
  $bytes = New-Object System.IO.MemoryStream
  $small.Save($bytes, [System.Drawing.Imaging.ImageFormat]::Jpeg)
  Write-Host "picture $name $([Convert]::ToBase64String($bytes.ToArray()))"
  $graphics.Dispose(); $bitmap.Dispose(); $small.Dispose()
}

function Try-Player($name, $video, $movie = "clip.mkv") {
  $env:BACKROW_MPV = "ao=null"
  $env:BACKROW_LOG = "1"
  $env:BACKROW_VIDEO = $video
  $clip = Resolve-Path "$PSScriptRoot\..\testdata\$movie"
  $app = Start-Process $Player -ArgumentList "`"$clip`"" -PassThru -RedirectStandardError "$Pictures\$name.log" -RedirectStandardOutput "$Pictures\$name.out"
  Start-Sleep 4
  # The whole window has to fit on the machine's small screen. It also tries a resize.
  $app.Refresh()
  [Check.Window]::MoveWindow($app.MainWindowHandle, 0, 0, 1000, 700, $true) | Out-Null
  Start-Sleep 6
  Picture "$name-paused"
  (New-Object -ComObject WScript.Shell).AppActivate($app.Id) | Out-Null
  Start-Sleep 1
  [System.Windows.Forms.SendKeys]::SendWait(" ")
  Start-Sleep 6
  Picture "$name-playing"
  if ($app.HasExited) { throw "The player closed by itself ($name), code $($app.ExitCode)" }
  $app.CloseMainWindow() | Out-Null
  if (-not $app.WaitForExit(8000)) { $app.Kill(); throw "The player didn't close ($name)" }
  Get-Content "$Pictures\$name.log" | Select-String 'rune|adapter|error|Couldn|reconfig|backrow|vo/libmpv|Set property|first video|seek|VO:' | Select-Object -Last 90 | ForEach-Object { Write-Host "$name $_" }
}

# GitHub's machines have no graphics card. "no-card" is what such a PC gets; "layer" makes Rune
# and mpv use Windows' stand-in for one, so that what other PCs get is tried too.
Try-Player "no-card" ""
Try-Player "no-card-mp4" "" "clip.mp4"
$env:WGPU_ADAPTER_NAME = "Microsoft Basic Render Driver"
$env:WGPU_DX12_PRESENTATION_SYSTEM = "visual"
$env:RUNE_CPU_FIRST = "off"
$env:RUNE_RESIZE_SYNC = "on"
$env:RUNE_GPU_LOG = "1"
Try-Player "layer" "layer"
Try-Player "layer-mp4" "layer" "clip.mp4"
Remove-Item Env:RUNE_CPU_FIRST, Env:RUNE_RESIZE_SYNC, Env:RUNE_GPU_LOG, Env:WGPU_ADAPTER_NAME, Env:WGPU_DX12_PRESENTATION_SYSTEM
Try-Player "software" "software"
