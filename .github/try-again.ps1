# Presses "Start again" on an old party many times, to see whether BackRow ever closes by itself.
param([string]$Installer, [string]$Server, [string]$Out, [int]$Times = 14)
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -Namespace Check -Name Window -MemberDefinition @"
[StructLayout(LayoutKind.Sequential)] public struct Point { public int X; public int Y; }
[DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr window, int x, int y, int width, int height, bool repaint);
[DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr window, ref Point point);
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint x, uint y, uint data, UIntPtr extra);
"@
New-Item -ItemType Directory -Force $Out | Out-Null
$old = "$env:APPDATA\BackRow"
$new = "$env:LOCALAPPDATA\BackRow"
$movies = Join-Path ([Environment]::GetFolderPath("MyVideos")) "BackRow"

function Picture($name) {
  $screen = [System.Windows.Forms.SystemInformation]::VirtualScreen
  $bitmap = New-Object System.Drawing.Bitmap $screen.Width, $screen.Height
  [System.Drawing.Graphics]::FromImage($bitmap).CopyFromScreen($screen.Location, [System.Drawing.Point]::Empty, $screen.Size)
  $small = New-Object System.Drawing.Bitmap $bitmap, 640, ([int](640 * $screen.Height / $screen.Width))
  $bytes = New-Object System.IO.MemoryStream
  $small.Save($bytes, [System.Drawing.Imaging.ImageFormat]::Jpeg)
  Write-Host "picture $name $([Convert]::ToBase64String($bytes.ToArray()))"
}

function Click($window, $x, $y) {
  $corner = New-Object Check.Window+Point
  [Check.Window]::ClientToScreen($window, [ref]$corner) | Out-Null
  [Check.Window]::SetCursorPos($corner.X + $x, $corner.Y + $y) | Out-Null
  Start-Sleep -Milliseconds 800
  [Check.Window]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero)
  [Check.Window]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
  Start-Sleep 1
}

Start-Process $Installer -ArgumentList "/S" -Wait
$program = (Get-ChildItem "$env:LOCALAPPDATA\Programs" -Recurse -Filter BackRow.exe | Select-Object -First 1).FullName
Write-Host "BackRow $((Get-Item $program).VersionInfo.ProductVersion) at $program"
$env:BACKROW_MPV = "ao=null"
$env:BACKROW_LOG = "1"
$env:RUST_BACKTRACE = "1"
$env:BACKROW_SERVER = $Server
$env:BACKROW_UPDATES = "http://127.0.0.1:9/"
$bad = 0
foreach ($i in 1..$Times) {
  Remove-Item $old, $new, $movies -Recurse -Force -ErrorAction SilentlyContinue
  node "$PSScriptRoot\..\rust\scripts\old-app.mjs" files $old $movies
  $app = Start-Process $program -PassThru -RedirectStandardError "$Out\$i.log" -RedirectStandardOutput "$Out\$i.out"
  $handle = $app.Handle
  foreach ($try in 1..60) { $app.Refresh(); if ($app.MainWindowHandle -ne 0) { break }; Start-Sleep -Milliseconds 500 }
  Start-Sleep 4
  $app.Refresh()
  $window = (Get-Process -Id $app.Id).MainWindowHandle
  [Check.Window]::MoveWindow($window, 0, 0, 1000, 700, $true) | Out-Null
  Start-Sleep 1
  Click $window 757 33
  Click $window 365 443
  $pressed = Get-Date
  while (-not $app.HasExited -and ((Get-Date) - $pressed).TotalSeconds -lt 11) { Start-Sleep -Milliseconds 200 }
  if ($app.HasExited) {
    $bad++
    Write-Host ("try {0}: CLOSED after {1:n1} s with 0x{2:X8}" -f $i, ((Get-Date) - $pressed).TotalSeconds, $app.ExitCode)
    Get-Content "$Out\$i.log" -Tail 60 | ForEach-Object { Write-Host "   $_" }
    Start-Sleep 2
    Get-WinEvent -FilterHashtable @{ LogName = "Application"; ProviderName = "Application Error" } -MaxEvents 1 -ErrorAction SilentlyContinue | ForEach-Object { Write-Host $_.Message }
  } else {
    $parties = @(Get-ChildItem "$new\sessions" -Filter *.json).Count
    Write-Host "try ${i}: fine, with $parties parties"
    if ($i -eq 1) { Picture "fine" }
    $app.Kill(); $app.WaitForExit()
  }
}
Write-Host "RESULT: closed by itself $bad of $Times times"
