# Opens the built player on the test clip and takes pictures of the screen, for the GitHub check.
param([string]$Player, [string]$Pictures, [string]$Share)
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
New-Item -ItemType Directory -Force $Pictures | Out-Null

# If the player closed by itself, its log and Windows say more about it.
$began = Get-Date
$dumps = "HKLM:\SOFTWARE\Microsoft\Windows\Windows Error Reporting\LocalDumps\backrow-player.exe"
New-Item $dumps -Force | Out-Null
Set-ItemProperty $dumps DumpFolder "$((Resolve-Path $Pictures).Path)\dumps"
# GitHub starts its programs with these reports off, and the player would have that from them.
Add-Type -Name Errors -Namespace Check -MemberDefinition '[DllImport("kernel32.dll")] public static extern uint SetErrorMode(uint mode);'
[Check.Errors]::SetErrorMode(0) | Out-Null
trap {
  Start-Sleep 5
  $last = Get-ChildItem $Pictures -Filter *.log | Sort-Object LastWriteTime | Select-Object -Last 1
  if ($last) { Get-Content $last.FullName | Select-Object -Last 60 | ForEach-Object { Write-Host "$($last.BaseName) $_" } }
  $said = @{ LogName = "Application"; ProviderName = "Application Error", "Windows Error Reporting"; StartTime = $began }
  Get-WinEvent -FilterHashtable $said -ErrorAction SilentlyContinue | ForEach-Object { Write-Host "Windows says: $($_.Message)" }
  $debugger = "${env:ProgramFiles(x86)}\Windows Kits\10\Debuggers\x64\cdb.exe"
  Get-ChildItem "$Pictures\dumps" -Filter *.dmp -ErrorAction SilentlyContinue | ForEach-Object {
    if (Test-Path $debugger) { & $debugger -z $_.FullName -c ".ecxr; kn 40; ~*kn 12; q" | ForEach-Object { Write-Host "dump: $_" } }
  }
  break
}

Add-Type -Name Window -Namespace Check -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr w, int x, int y, int width, int height, bool repaint);
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern void mouse_event(uint what, int x, int y, uint data, UIntPtr extra);
public struct Point { public int X, Y; }
[DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr w, int[] sides);
[DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr w, ref Point p);
'@

# Fills the screen behind the player with bright green, to see where it shows through.
$Behind = @'
Add-Type -AssemblyName System.Windows.Forms
$form = New-Object System.Windows.Forms.Form
$form.FormBorderStyle = "None"; $form.WindowState = "Maximized"
$form.BackColor = [System.Drawing.Color]::Lime
[System.Windows.Forms.Application]::Run($form)
'@

# Takes the screen as fast as it can, and says how much of each moment is that green.
Add-Type -Name Film -Namespace Check -MemberDefinition @'
[DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr w);
[DllImport("gdi32.dll")] static extern IntPtr CreateCompatibleDC(IntPtr d);
[DllImport("gdi32.dll")] static extern IntPtr CreateDIBSection(IntPtr d, int[] info, uint use, out IntPtr bits, IntPtr s, uint o);
[DllImport("gdi32.dll")] static extern IntPtr SelectObject(IntPtr d, IntPtr o);
[DllImport("gdi32.dll")] static extern bool BitBlt(IntPtr d, int x, int y, int w, int h, IntPtr s, int sx, int sy, uint op);
[DllImport("user32.dll")] static extern void mouse_event(uint what, int x, int y, uint data, UIntPtr extra);
[DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr w, int how);
public static System.Collections.Generic.List<string> Said = new System.Collections.Generic.List<string>();
// Double-clicks, and gives back the moment with the most green from after it.
public static int[] DoubleClick(int w, int h, int ms) {
  IntPtr screen = GetDC(IntPtr.Zero), dc = CreateCompatibleDC(screen), bits;
  IntPtr map = CreateDIBSection(screen, new int[] { 40, w, -h, 1 | (32 << 16), 0, 0, 0, 0, 0, 0 }, 0, out bits, IntPtr.Zero, 0);
  SelectObject(dc, map);
  int[] now = new int[w * h], worst = new int[w * h];
  double most = -1;
  Said.Clear();
  var since = System.Diagnostics.Stopwatch.StartNew();
  int clicks = 0;
  while (since.ElapsedMilliseconds < ms) {
    if (clicks == 0 || (clicks == 1 && since.ElapsedMilliseconds > 80)) {
      mouse_event(2, 0, 0, 0, UIntPtr.Zero); mouse_event(4, 0, 0, 0, UIntPtr.Zero); clicks++;
    }
    long at = since.ElapsedMilliseconds;
    BitBlt(dc, 0, 0, w, h, screen, 0, 0, 0x00CC0020);
    Marshal.Copy(bits, now, 0, now.Length);
    int green = 0;
    foreach (int p in now) if ((p & 0xffffff) == 0x00ff00) green++;
    double part = 100.0 * green / now.Length;
    if (Said.Count == 0 || !Said[Said.Count - 1].EndsWith(" " + part.ToString("0.0") + "%")) Said.Add(at + ":" + " " + part.ToString("0.0") + "%");
    if (part > most) { most = part; Array.Copy(now, worst, now.Length); }
  }
  return worst;
}
'@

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
  Picture "$name-playing"
  (New-Object -ComObject WScript.Shell).AppActivate($app.Id) | Out-Null
  Start-Sleep 1
  [System.Windows.Forms.SendKeys]::SendWait(" ")
  Start-Sleep 2
  Picture "$name-paused"
  if ($app.HasExited) { throw "The player closed by itself ($name), code $($app.ExitCode)" }
  $app.CloseMainWindow() | Out-Null
  if (-not $app.WaitForExit(8000)) { $app.Kill(); throw "The player didn't close ($name)" }
  Get-Content "$Pictures\$name.log" | Select-String 'rune|adapter|error|Couldn|reconfig|backrow|vo/libmpv|Set property|first video|seek|VO:' | Select-Object -Last 90 | ForEach-Object { Write-Host "$name $_" }
}

# Clicks this far from the middle of the window.
function Click($app, $right, $down, $rest = $true) {
  $sides = New-Object int[] 4
  [Check.Window]::GetClientRect($app.MainWindowHandle, $sides) | Out-Null
  $corner = New-Object Check.Window+Point
  [Check.Window]::ClientToScreen($app.MainWindowHandle, [ref]$corner) | Out-Null
  [Check.Window]::SetCursorPos($corner.X + $sides[2] / 2 + $right, $corner.Y + $sides[3] / 2 + $down) | Out-Null
  # The player's buttons come up when the mouse moves, which takes a while with no graphics card.
  Start-Sleep -Milliseconds 1500
  [Check.Window]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero)
  [Check.Window]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
  if ($rest) { Start-Sleep -Milliseconds 400 }
}

# Clicks a selector, and shows the moments after it below each other, to see its highlight slide.
function Slide($app, $name, $right, $down) {
  Click $app $right $down $false
  $at = [System.Windows.Forms.Cursor]::Position
  $size = New-Object System.Drawing.Size 260, 40
  $bitmap = New-Object System.Drawing.Bitmap $size.Width, ($size.Height * 16)
  $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
  $since = [System.Diagnostics.Stopwatch]::StartNew()
  $times = 0..15 | ForEach-Object {
    $graphics.CopyFromScreen($at.X - 200, $at.Y - 20, 0, ($size.Height * $_), $size)
    $since.ElapsedMilliseconds
    Start-Sleep -Milliseconds 5
  }
  $bytes = New-Object System.IO.MemoryStream
  $bitmap.Save($bytes, [System.Drawing.Imaging.ImageFormat]::Jpeg)
  Write-Host "$name after $times ms"
  Write-Host "picture $name $([Convert]::ToBase64String($bytes.ToArray()))"
  $graphics.Dispose(); $bitmap.Dispose()
}

# Opens the browsing screens, and the page of the title on top.
function Try-Browsing($name, $video) {
  $env:BACKROW_LOG = "1"
  $env:BACKROW_VIDEO = $video
  $env:BACKROW_FOLDER = Join-Path $env:TEMP "backrow-$name"
  $app = Start-Process $Player -PassThru -RedirectStandardError "$Pictures\$name.log" -RedirectStandardOutput "$Pictures\$name.out"
  Start-Sleep 5
  $app.Refresh()
  [Check.Window]::MoveWindow($app.MainWindowHandle, 0, 0, 1000, 700, $true) | Out-Null
  Start-Sleep 7
  Picture "$name-home"
  Click $app -425 220
  Start-Sleep 4
  Picture "$name-title"
  # Back from the page, and into the settings.
  Click $app -442 -290
  Start-Sleep 1
  Click $app 446 -294
  Start-Sleep 2
  Picture "$name-settings"
  # This machine has Windows' animations off, so what slides here slides everywhere.
  Slide $app "$name-keep" -155 104
  # Down to how subtitles look.
  Click $app -480 0
  1..40 | ForEach-Object {
    [Check.Window]::mouse_event(0x800, 0, 0, 4294967176, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 30
  }
  Start-Sleep 2
  Slide $app "$name-slide" 400 85
  Picture "$name-settings-end"
  # Out of the settings, and through the addons into joining a party.
  Click $app 446 -294
  Start-Sleep 1
  Click $app 376 -296
  Start-Sleep 2
  Picture "$name-addons"
  Click $app 446 -294
  Start-Sleep 1
  Click $app 265 -296
  Start-Sleep 2
  Picture "$name-join"
  if ($app.HasExited) { throw "The app closed by itself ($name), code $($app.ExitCode)" }
  $app.CloseMainWindow() | Out-Null
  if (-not $app.WaitForExit(8000)) { $app.Kill(); throw "The app didn't close ($name)" }
  Get-Content "$Pictures\$name.log" | Select-String 'error|panicked|backrow: [^ ]' | Select-Object -Last 30 | ForEach-Object { Write-Host "$name $_" }
  Remove-Item Env:BACKROW_FOLDER
}

# Double-clicks the playing movie into full screen and back, with bright green behind the window.
function Try-FullScreen($name, $video) {
  $env:BACKROW_MPV = "ao=null"
  $env:BACKROW_LOG = "1"
  $env:BACKROW_VIDEO = $video
  $env:BACKROW_FOLDER = Join-Path $env:TEMP "backrow-$name"
  [System.IO.File]::WriteAllText("$Pictures\behind.ps1", $Behind)
  $behind = Start-Process powershell -ArgumentList "-ExecutionPolicy Bypass -WindowStyle Hidden -File `"$Pictures\behind.ps1`"" -PassThru
  Start-Sleep 4
  $clip = Resolve-Path "$PSScriptRoot\..\testdata\clip.mkv"
  $app = Start-Process $Player -ArgumentList "`"$clip`"" -PassThru -RedirectStandardError "$Pictures\$name.log" -RedirectStandardOutput "$Pictures\$name.out"
  try {
    Start-Sleep 5
    $app.Refresh()
    [Check.Window]::MoveWindow($app.MainWindowHandle, 0, 0, 1000, 700, $true) | Out-Null
    (New-Object -ComObject WScript.Shell).AppActivate($app.Id) | Out-Null
    Start-Sleep 6
    $screen = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $steps = "in", "out", "maximized-in", "maximized-out"
    $flashes = @()
    foreach ($step in $steps) {
      if ($step -eq "maximized-in") { [Check.Film]::ShowWindow($app.MainWindowHandle, 3) | Out-Null; Start-Sleep 3 }
      [Check.Window]::SetCursorPos(400, 300) | Out-Null
      Start-Sleep 1
      $worst = [Check.Film]::DoubleClick($screen.Width, $screen.Height, 1500)
      $said = [Check.Film]::Said
      Write-Host "$name $step green: $($said -join ', ')"
      $bitmap = New-Object System.Drawing.Bitmap $screen.Width, $screen.Height, ([System.Drawing.Imaging.PixelFormat]::Format32bppRgb)
      $all = New-Object System.Drawing.Rectangle 0, 0, $screen.Width, $screen.Height
      $data = $bitmap.LockBits($all, "WriteOnly", $bitmap.PixelFormat)
      [System.Runtime.InteropServices.Marshal]::Copy($worst, 0, $data.Scan0, $worst.Length)
      $bitmap.UnlockBits($data)
      $small = New-Object System.Drawing.Bitmap $bitmap, 640, ([int](640 * $screen.Height / $screen.Width))
      $bytes = New-Object System.IO.MemoryStream
      $small.Save($bytes, [System.Drawing.Imaging.ImageFormat]::Jpeg)
      Write-Host "picture $name-$step $([Convert]::ToBase64String($bytes.ToArray()))"
      $bitmap.Dispose(); $small.Dispose()
      if ($said | Where-Object { [double](($_ -split " ")[1].TrimEnd("%")) -gt 50 }) { $flashes += "$name $step" }
      Start-Sleep 2
    }
    Picture "$name-after"
    if ($flashes) { Get-Content "$Pictures\$name.log" | Select-Object -Last 40 | ForEach-Object { Write-Host "$name $_" } }
    if ($flashes) { throw "What's behind the window showed: $($flashes -join ', ')" }
    if ($app.HasExited) { throw "The player closed by itself ($name), code $($app.ExitCode)" }
    $app.CloseMainWindow() | Out-Null
    if (-not $app.WaitForExit(8000)) { $app.Kill(); throw "The player didn't close ($name)" }
    $log = Get-Content "$Pictures\$name.log"
    $log | Select-String 'property: pause|error|panicked|backrow: [^ ]' | Select-Object -Last 40 | ForEach-Object { Write-Host "$name $_" }
  } finally {
    $behind.Kill()
    Remove-Item Env:BACKROW_FOLDER
  }
}

# Plays the clip with Arabic subtitles that lie beside it, in a box, and opens the subtitle menu.
# The name is a real movie's, so the menu has something to find online.
function Try-Subtitles($name, $video) {
  $env:BACKROW_MPV = "ao=null"
  $env:BACKROW_LOG = "1"
  $env:BACKROW_VIDEO = $video
  $env:BACKROW_FOLDER = Join-Path $env:TEMP "backrow-$name"
  New-Item -ItemType Directory -Force "$env:BACKROW_FOLDER\.data" | Out-Null
  $look = '{"look":{"size":"large","position":"high","background":"box"},"movies":[]}'
  [System.IO.File]::WriteAllText("$env:BACKROW_FOLDER\.data\subtitles.json", $look)
  $movie = "$env:BACKROW_FOLDER\Charade (1963).mkv"
  Copy-Item "$PSScriptRoot\..\testdata\clip.mkv" $movie
  Copy-Item "$PSScriptRoot\..\testdata\arabic.srt" "$env:BACKROW_FOLDER\Charade (1963).ar.srt"
  $app = Start-Process $Player -ArgumentList "`"$movie`"" -PassThru -RedirectStandardError "$Pictures\$name.log" -RedirectStandardOutput "$Pictures\$name.out"
  Start-Sleep 5
  $app.Refresh()
  [Check.Window]::MoveWindow($app.MainWindowHandle, 0, 0, 1000, 700, $true) | Out-Null
  Start-Sleep 6
  Picture "$name-box"
  Click $app 410 292
  Start-Sleep 6
  Picture "$name-menu"
  if ($app.HasExited) { throw "The player closed by itself ($name), code $($app.ExitCode)" }
  $app.CloseMainWindow() | Out-Null
  if (-not $app.WaitForExit(8000)) { $app.Kill(); throw "The player didn't close ($name)" }
  Get-Content "$Pictures\$name.log" | Select-String 'error|Couldn|panicked|Set property: sub|backrow: [^ ]' | Select-Object -Last 40 | ForEach-Object { Write-Host "$name $_" }
  Remove-Item Env:BACKROW_FOLDER
}

# Plays the clip as a torrent that this machine shares with itself, slowly.
function Try-Torrent($name, $video) {
  $env:BACKROW_MPV = "ao=null"
  $env:BACKROW_LOG = "1"
  $env:BACKROW_VIDEO = $video
  $env:BACKROW_FOLDER = Join-Path $env:TEMP "backrow-$name"
  $clip = Resolve-Path "$PSScriptRoot\..\testdata\clip.mkv"
  $sharing = Start-Process $Share -ArgumentList "`"$clip`"", 60 -PassThru -NoNewWindow -RedirectStandardOutput "$Pictures\share.out" -RedirectStandardError "$Pictures\share.log"
  try {
    Start-Sleep 5
    $magnet = Get-Content "$Pictures\share.out" -TotalCount 1
    Write-Host "sharing $magnet"
    if (-not $magnet) { Get-Content "$Pictures\share.log"; throw "Nothing is shared" }
    $app = Start-Process $Player -ArgumentList "`"$magnet`"" -PassThru -RedirectStandardError "$Pictures\$name.log" -RedirectStandardOutput "$Pictures\$name.out"
    Start-Sleep 5
    $app.Refresh()
    [Check.Window]::MoveWindow($app.MainWindowHandle, 0, 0, 1000, 700, $true) | Out-Null
    (New-Object -ComObject WScript.Shell).AppActivate($app.Id) | Out-Null
    Start-Sleep 1
    Picture "$name-pick"
    Click $app -242 83
    Click $app -222 129
    Start-Sleep 5
    Picture "$name-playing"
    Start-Sleep 20
    Picture "$name-later"
    Get-ChildItem -Recurse -File $env:BACKROW_FOLDER | ForEach-Object { Write-Host "$name $($_.FullName) $($_.Length)" }
    if ($app.HasExited) { throw "The player closed by itself ($name), code $($app.ExitCode)" }
    $app.CloseMainWindow() | Out-Null
    if (-not $app.WaitForExit(8000)) { $app.Kill(); throw "The player didn't close ($name)" }
    $log = Get-Content "$Pictures\$name.log"
    $log | Select-String 'error|Couldn|panicked|VO:|first video|seek|property: (vo|pause)|backrow: [^ ]' | Select-Object -Last 60 | ForEach-Object { Write-Host "$name $_" }
    if (-not ($log | Select-String 'first video frame')) { throw "The torrent didn't play" }
    $list = Get-Content -Raw (Join-Path $env:BACKROW_FOLDER ".data\backrow.json") | ConvertFrom-Json
    $list.downloads | ForEach-Object { Write-Host "$name $($_.name): $($_.state), $($_.sizeBytes) bytes, $($_.progress)" }
    if ($list.downloads[0].state -ne "pending") { throw "The download isn't waiting for an answer" }
  } finally {
    $sharing.Kill()
  }
}

# The check opens no rooms on the real server: with none to reach, the movie plays without one.
$env:BACKROW_SERVER = "http://127.0.0.1:9"

# GitHub's machines have no graphics card. "no-card" is what such a PC gets; "layer" makes Rune
# and mpv use Windows' stand-in for one, so that what other PCs get is tried too.
Try-FullScreen "full" ""
Try-Browsing "browse" ""
Try-Player "no-card" ""
Try-Player "no-card-mp4" "" "clip.mp4"
Try-Subtitles "subtitles" ""
Try-Torrent "torrent" ""
$env:WGPU_ADAPTER_NAME = "Microsoft Basic Render Driver"
$env:WGPU_DX12_PRESENTATION_SYSTEM = "visual"
$env:RUNE_CPU_FIRST = "off"
$env:RUNE_RESIZE_SYNC = "on"
$env:RUNE_GPU_LOG = "1"
Try-FullScreen "layer-full" "layer"
Try-Browsing "layer-browse" "layer"
Try-Player "layer" "layer"
Try-Player "layer-mp4" "layer" "clip.mp4"
Try-Subtitles "layer-subtitles" "layer"
Try-Torrent "layer-torrent" "layer"
Remove-Item Env:RUNE_CPU_FIRST, Env:RUNE_RESIZE_SYNC, Env:RUNE_GPU_LOG, Env:WGPU_ADAPTER_NAME, Env:WGPU_DX12_PRESENTATION_SYSTEM
Try-Player "software" "software"
