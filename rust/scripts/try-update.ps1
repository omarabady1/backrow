# Goes through what happens on a friend's PC, for the GitHub check: BackRow 0.2.0 is installed and
# used, updates itself to this version, everything it kept is there, invite links open the new
# one, it updates itself once more, and it can be removed. Setup is the folder
# make-installer.ps1 filled, and Server a room server on this PC. It changes the PC it runs on, so
# not one that has BackRow.
param([string]$Setup, [string]$Server, [string]$Pictures)
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -Name Window -Namespace Check -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr w, int x, int y, int width, int height, bool repaint);
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern void mouse_event(uint what, int x, int y, uint data, UIntPtr extra);
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
public struct Point { public int X, Y; }
[DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr w, ref Point p);
'@
$Setup = (Resolve-Path $Setup).Path
New-Item -ItemType Directory -Force $Pictures | Out-Null
$Pictures = (Resolve-Path $Pictures).Path
$old = "$env:APPDATA\BackRow"
$new = "$env:LOCALAPPDATA\BackRow"
$movies = Join-Path ([Environment]::GetFolderPath("MyVideos")) "BackRow"
$helper = "$PSScriptRoot\old-app.mjs"
$version = (Select-String -Path "$Setup\latest.yml" -Pattern '^version: (.+)$').Matches[0].Groups[1].Value
if (Test-Path $old) { throw "BackRow is on this PC already" }

# If BackRow closed by itself, Windows wrote down why.
$began = Get-Date
$dumps = "HKLM:\SOFTWARE\Microsoft\Windows\Windows Error Reporting\LocalDumps\BackRow.exe"
New-Item $dumps -Force | Out-Null
Set-ItemProperty $dumps DumpFolder "$Pictures\dumps"
trap {
  $said = @{ LogName = "Application"; ProviderName = "Application Error", "Windows Error Reporting", "Application Hang"; StartTime = $began }
  Get-WinEvent -FilterHashtable $said -ErrorAction SilentlyContinue | ForEach-Object { Write-Host "Windows says: $($_.Message)" }
  $debugger = "${env:ProgramFiles(x86)}\Windows Kits\10\Debuggers\x64\cdb.exe"
  Get-ChildItem "$Pictures\dumps" -Filter *.dmp -ErrorAction SilentlyContinue | ForEach-Object {
    if (Test-Path $debugger) { & $debugger -z $_.FullName -c ".ecxr; kn 40; ~*kn 12; q" | ForEach-Object { Write-Host "dump: $_" } }
  }
  break
}

function Check($what, $is) {
  if (-not $is) { throw "Not so: $what" }
  Write-Host "OK: $what"
}

function Wait-For($what, $seconds, $test) {
  $until = (Get-Date).AddSeconds($seconds)
  while (-not (& $test)) {
    if ((Get-Date) -gt $until) { throw "Waited $seconds seconds for this: $what" }
    Start-Sleep -Milliseconds 500
  }
  Write-Host "OK: $what"
}

function Entry {
  Get-ItemProperty "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*" | Where-Object { $_.DisplayName -like "BackRow*" }
}

function Picture($name) {
  $screen = [System.Windows.Forms.SystemInformation]::VirtualScreen
  $bitmap = New-Object System.Drawing.Bitmap $screen.Width, $screen.Height
  $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
  $graphics.CopyFromScreen($screen.Location, [System.Drawing.Point]::Empty, $screen.Size)
  $bitmap.Save("$Pictures\$name.png")
  $small = New-Object System.Drawing.Bitmap $bitmap, 960, ([int](960 * $screen.Height / $screen.Width))
  $bytes = New-Object System.IO.MemoryStream
  $small.Save($bytes, [System.Drawing.Imaging.ImageFormat]::Jpeg)
  Write-Host "picture $name $([Convert]::ToBase64String($bytes.ToArray()))"
  $graphics.Dispose(); $bitmap.Dispose(); $small.Dispose()
}

# The app's window, 1000 by 700 in the corner of the screen.
function Window {
  $app = Get-Process BackRow | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1
  [Check.Window]::MoveWindow($app.MainWindowHandle, 0, 0, 1000, 700, $true) | Out-Null
  Start-Sleep 1
  $app
}

function Click($app, $x, $y) {
  $corner = New-Object Check.Window+Point
  [Check.Window]::ClientToScreen($app.MainWindowHandle, [ref]$corner) | Out-Null
  [Check.Window]::SetCursorPos($corner.X + $x, $corner.Y + $y) | Out-Null
  Start-Sleep -Milliseconds 800
  [Check.Window]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero)
  [Check.Window]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
  Start-Sleep 1
}

function Close-App($app) {
  $app.CloseMainWindow() | Out-Null
  if (-not $app.WaitForExit(15000)) { throw "BackRow didn't close" }
}

# ---- 0.2.0, as people have it ----

$first = "$env:TEMP\BackRow-Setup-0.2.0.exe"
Invoke-WebRequest "https://github.com/omarabady1/backrow/releases/download/v0.2.0/BackRow-Setup.exe" -OutFile $first
Start-Process $first -ArgumentList "/S" -Wait
Wait-For "BackRow 0.2.0 is installed" 60 { (Entry).DisplayVersion -eq "0.2.0" }
$folder = (Get-ItemProperty "HKCU:\Software\*" -ErrorAction SilentlyContinue | Where-Object { $_.InstallLocation -like "*backrow*" }).InstallLocation
$program = "$folder\BackRow.exe"
Check "it's in $folder" (Test-Path $program)
$shortcuts = @("$([Environment]::GetFolderPath('Desktop'))\BackRow.lnk", "$([Environment]::GetFolderPath('Programs'))\BackRow.lnk")
$shortcuts | ForEach-Object { Check "there's a shortcut at $_" (Test-Path $_) }

node $helper files $old $movies
$site = Start-Process node -ArgumentList "`"$helper`" serve `"$Setup`" 8123" -PassThru -WindowStyle Hidden -RedirectStandardOutput "$Pictures\site.log"
$cache = (Select-String -Path "$folder\resources\app-update.yml" -Pattern '^updaterCacheDirName: (.+)$').Matches[0].Groups[1].Value
[IO.File]::WriteAllText("$folder\resources\app-update.yml", "provider: generic`nurl: http://127.0.0.1:8123/`nupdaterCacheDirName: $cache`n")

# ---- it updates itself ----

Start-Process $program -ArgumentList "--remote-debugging-port=9222"
node $helper window 9222
if ($LASTEXITCODE -ne 0) { throw "0.2.0's window couldn't be filled" }
Wait-For "0.2.0 downloaded the new version" 180 { Select-String -Path "$old\backrow.log" -Pattern "has been downloaded" -Quiet }
Picture "old"
node $helper close 9222
Wait-For "the new version is installed" 120 { (Entry).DisplayVersion -eq $version -and (Test-Path $program) }
Get-Content "$old\backrow.log" | ForEach-Object { Write-Host "0.2.0: $_" }
Wait-For "its installer is done" 60 { -not (Get-Process "BackRow-Setup*" -ErrorAction SilentlyContinue) }
Check "it's in the same folder" ((Get-Item $program).VersionInfo.ProductVersion -like "$version*")
Check "nothing is left of Electron" (-not (Test-Path "$folder\resources\app.asar") -and -not (Test-Path "$folder\ffmpeg.dll"))
Check "the player's library is there" (Test-Path "$folder\libmpv-2.dll")
Check "there's one BackRow to remove" (@(Entry).Count -eq 1)
$shell = New-Object -ComObject WScript.Shell
$shortcuts | ForEach-Object { Check "$_ opens it" ($shell.CreateShortcut($_).TargetPath -eq $program) }
Get-ChildItem $folder -Recurse -File | ForEach-Object { Write-Host "installed: $($_.FullName.Substring($folder.Length)) $($_.Length)" }

# ---- everything is there ----

$env:BACKROW_MPV = "ao=null"
$env:BACKROW_LOG = "1"
# Parties here don't reach the real room server.
$env:BACKROW_SERVER = $Server
$room = Invoke-RestMethod "$Server/api/rooms" -Method Post -ContentType "application/json" -Body "{}"
$link = "backrow://r/$($room.code)#t=$($room.inviteToken)"
$env:BACKROW_UPDATES = "http://127.0.0.1:8123/"
Start-Process $shortcuts[0]
Wait-For "it opens from its shortcut" 60 { Get-Process BackRow -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 } }
Start-Sleep 6
$app = Window
Picture "new"
$read = { param($file) Get-Content "$new\$file" -Raw -Encoding UTF8 | ConvertFrom-Json }
Check "it carried over what the window kept" (& $read "carried-over.json").window
Check "the name came along" ((& $read "remembered.json").name -eq [string]::Join("", [char[]](0x644, 0x64A, 0x644, 0x649)))
$party = & $read "sessions\ABC234.json"
Check "the party came along, and who they were in it" ($party.memberId -eq "deadbeefdeadbeef" -and $party.hostKey -eq "the-host-key")
$library = & $read "backrow.json"
Check "the settings came along" ($library.settings.uploadLimitKBps -eq 120 -and $library.settings.alwaysKeep)
Check "the movie is still listed, where it was" ($library.downloads[0].dir -like "$movies*" -and $library.downloads[0].state -eq "kept")
Check "how loud it was came along" ((& $read "sound.json").volume -eq 79)
Check "0.2.0's own files are still there" (Test-Path "$old\backrow.json")
$command = (Get-ItemProperty "HKCU:\Software\Classes\backrow\shell\open\command")."(default)"
Check "invite links open it: $command" ($command -eq "`"$program`" `"%1`"")
Wait-For "it's the newest version" 30 { -not (Test-Path "$new\updates") }

# ---- the movie 0.2.0 downloaded ----

Click $app 757 33
Picture "parties"
Click $app 365 517
Start-Sleep 12
Picture "film"
Check "it's still running" (-not $app.HasExited)

# ---- an invite link, while it's open ----

Start-Process $link
Start-Sleep 5
Check "there's still one BackRow" (@(Get-Process BackRow).Count -eq 1)
Picture "link"
Close-App $app

# ---- and when it's closed; then its own update ----

(Get-Content "$Setup\latest.yml") -replace '^version: .+$', 'version: 99.0.0' | Set-Content "$Setup\latest.yml"
Start-Process $link
Wait-For "the link starts it" 60 { Get-Process BackRow -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 } }
Wait-For "it downloaded the next version" 120 { Test-Path "$new\updates\BackRow-99.0.0.exe" }
Start-Sleep 3
$app = Window
Picture "update-ready"
"left over" | Set-Content "$folder\marker.txt"
Close-App $app
Wait-For "the next version is put in when it closes" 90 { -not (Test-Path "$folder\marker.txt") -and (Test-Path $program) }
Wait-For "that installer is done" 60 { -not (Get-Process "BackRow-99*" -ErrorAction SilentlyContinue) }
Start-Sleep 2
Check "it stays closed" (-not (Get-Process BackRow -ErrorAction SilentlyContinue))

# This time with the button.
Start-Process $program
Wait-For "it opens again" 60 { Get-Process BackRow -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 } }
Start-Sleep 5
$app = Window
"left over" | Set-Content "$folder\marker.txt"
Click $app 560 606
Picture "restart"
Wait-For "the button puts it in" 90 { -not (Test-Path "$folder\marker.txt") -and (Test-Path $program) }
Wait-For "and opens BackRow again" 60 { Get-Process BackRow -ErrorAction SilentlyContinue | Where-Object { $_.Id -ne $app.Id -and $_.MainWindowHandle -ne 0 } }
Start-Sleep 4
Picture "again"
$front = [Check.Window]::GetForegroundWindow()
Check "and in front of the others" (Get-Process BackRow | Where-Object { $_.MainWindowHandle -eq $front })
Close-App (Window)
Wait-For "the last installer is done" 90 { -not (Get-Process "BackRow*" -ErrorAction SilentlyContinue) }

# ---- removing it ----

$remove = (Entry).QuietUninstallString
Write-Host "removing it with $remove"
cmd /c $remove
Wait-For "it's gone" 60 { -not (Entry) -and -not (Test-Path $program) }
$shortcuts | ForEach-Object { Check "$_ is gone" (-not (Test-Path $_)) }
Check "invite links don't open it anymore" (-not (Test-Path "HKCU:\Software\Classes\backrow"))
Check "the movies stay" (Test-Path "$movies\Test Film (1963)")
Stop-Process $site
Get-Content "$Pictures\site.log" | ForEach-Object { Write-Host "asked for: $_" }
