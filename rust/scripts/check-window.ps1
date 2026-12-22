# Opens the built player on the test clip and takes pictures of the screen, for the GitHub check.
param([string]$Player, [string]$Pictures)
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
New-Item -ItemType Directory -Force $Pictures | Out-Null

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

function Try-Player($name, $video) {
  $env:BACKROW_MPV = "ao=null"
  $env:BACKROW_LOG = "1"
  $env:BACKROW_VIDEO = $video
  $clip = Resolve-Path "$PSScriptRoot\..\testdata\clip.mkv"
  $app = Start-Process $Player -ArgumentList "`"$clip`"" -PassThru -RedirectStandardError "$Pictures\$name.log" -RedirectStandardOutput "$Pictures\$name.out"
  Start-Sleep 8
  Picture "$name-paused"
  (New-Object -ComObject WScript.Shell).AppActivate($app.Id) | Out-Null
  Start-Sleep 1
  [System.Windows.Forms.SendKeys]::SendWait(" ")
  Start-Sleep 6
  Picture "$name-playing"
  if ($app.HasExited) { throw "The player closed by itself ($name), code $($app.ExitCode)" }
  $app.CloseMainWindow() | Out-Null
  if (-not $app.WaitForExit(8000)) { $app.Kill(); throw "The player didn't close ($name)" }
  Get-Content "$Pictures\$name.log" | Select-String 'vo/|d3d11|hwdec|rune|error|Couldn' | Select-Object -First 60 | ForEach-Object { Write-Host "$name $_" }
}

Try-Player "layer" ""
Try-Player "software" "software"
