# Uses the built player as a person does, on shows from stand-in.mjs, and checks that each feature
# does what it should. For the GitHub check, in Windows PowerShell. It finds buttons by the names
# that screen readers get, so a new feature's check only has to say what to press and what should
# come of it. Server is the port of a room server on this PC. A failed part doesn't stop the others.
param([string]$Player, [string]$Pictures, [int]$Server)
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing, UIAutomationClient, UIAutomationTypes
Add-Type -Name Window -Namespace Check -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr w, int x, int y, int width, int height, bool repaint);
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern void mouse_event(uint what, int x, int y, uint data, UIntPtr extra);
'@
New-Item -ItemType Directory -Force $Pictures | Out-Null
$Pictures = (Resolve-Path $Pictures).Path
$Player = (Resolve-Path $Player).Path
$folder = Join-Path $env:TEMP "backrow-features"

# The room answers after 1600 ms, so what happens sooner didn't wait for it.
$AtOnce = 1500
$SlowServer = "http://127.0.0.1:8792"

function Check($what, $is) {
  if (-not $is) { throw "Not so: $what" }
  Write-Host "OK: $what"
}

function Wait-For($what, $seconds, $test) {
  $until = (Get-Date).AddSeconds($seconds)
  while ($true) {
    $found = & $test
    if ($found) { break }
    if ((Get-Date) -gt $until) { throw "Waited $seconds seconds for this: $what" }
    Start-Sleep -Milliseconds 100
  }
  Write-Host "OK: $what"
}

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

# ---- the app ----

# Opens BackRow with settings of its own, on the stand-in addon only.
function Open-App($name, [string[]]$arguments = @()) {
  $data = "$folder\$name\.data"
  if (-not (Test-Path $data)) {
    New-Item -ItemType Directory -Force $data | Out-Null
    $addons = '[{"url":"http://127.0.0.1:8791/manifest.json","enabled":true},{"url":"https://v3-cinemeta.strem.io/manifest.json","enabled":false}]'
    [System.IO.File]::WriteAllText("$data\addons.json", $addons)
  }
  $env:BACKROW_FOLDER = "$folder\$name"
  $script:opened++
  $log = "$Pictures\$name-$opened.log"
  $options = @{ FilePath = $Player; ArgumentList = @("--name", $name) + $arguments; PassThru = $true }
  $process = Start-Process @options -RedirectStandardError $log -RedirectStandardOutput "$log.out"
  # Read once, or Windows forgets the exit code.
  $process.Handle | Out-Null
  $app = @{ Name = $name; Process = $process; Log = $log }
  Wait-For "$name's window opens" 40 {
    $process.Refresh()
    if ($process.HasExited) { throw "$name closed by itself, code $($process.ExitCode)" }
    # Before its own window it has others, which nobody sees.
    $process.MainWindowTitle -like "BackRow*"
  }
  Start-Sleep 1
  [Check.Window]::MoveWindow($process.MainWindowHandle, 0, 0, 1000, 700, $true) | Out-Null
  $app
}

function Close-App($app) {
  if ($app.Process.HasExited) { throw "$($app.Name) closed by itself, code $($app.Process.ExitCode)" }
  $app.Process.CloseMainWindow() | Out-Null
  if (-not $app.Process.WaitForExit(10000)) { $app.Process.Kill(); throw "$($app.Name) didn't close" }
}

function Focus-App($app) {
  (New-Object -ComObject WScript.Shell).AppActivate($app.Process.Id) | Out-Null
}

# What it logged after this many characters.
function Read-Log($app, $after = 0) {
  $file = [System.IO.File]::Open($app.Log, "Open", "Read", "ReadWrite")
  $file.Position = $after
  $text = (New-Object System.IO.StreamReader $file).ReadToEnd()
  $file.Dispose()
  $text
}

function Log-Length($app) {
  $file = [System.IO.File]::Open($app.Log, "Open", "Read", "ReadWrite")
  $file.Length
  $file.Dispose()
}

# What mpv was last told about a property.
function Last-Set($app, $property, $after = 0) {
  $all = [regex]::Matches((Read-Log $app $after), "Set property: $property=`"?([^`"\s]+)")
  if ($all.Count) { $all[$all.Count - 1].Groups[1].Value }
}

# The languages of what mpv plays: "ara sound, eng subtitles". It lists its tracks at each change,
# with a dot at the chosen ones.
function Get-Tracks($app, $after = 0) {
  $log = Read-Log $app $after
  $chosen = foreach ($kind in "alang", "slang") {
    $all = [regex]::Matches($log, "(\S) (?:Audio|Subs) +--[as]id=\d+ +--$kind=(\w+)")
    $all | Where-Object { $_.Groups[1].Value -eq [char]0x25cf } | ForEach-Object { $_.Groups[2].Value } | Select-Object -Last 1
  }
  "$($chosen[0]) sound, $($chosen[1]) subtitles"
}

function Is-Playing($app) { (Last-Set $app "pause") -eq "no" }

# ---- its buttons ----

$cache = New-Object System.Windows.Automation.CacheRequest
$cache.Add([System.Windows.Automation.AutomationElement]::NameProperty)
$cache.Add([System.Windows.Automation.AutomationElement]::BoundingRectangleProperty)
$cache.Add([System.Windows.Automation.AutomationElement]::IsOffscreenProperty)
$cache.Add([System.Windows.Automation.AutomationElement]::ControlTypeProperty)

# Everything on its screen that has a name.
function Get-Parts($app) {
  foreach ($try in 1..20) {
    $using = $cache.Activate()
    $found = try {
      $window = [System.Windows.Automation.AutomationElement]::FromHandle($app.Process.MainWindowHandle)
      $all = $window.FindAll("Descendants", [System.Windows.Automation.Condition]::TrueCondition)
      $all | Where-Object { $_.Cached.Name -and -not $_.Cached.IsOffscreen -and $_.Cached.BoundingRectangle.Width -gt 0 }
    } catch {
      # The screen changed while it was being read.
    } finally { $using.Dispose() }
    if ($found) { return $found }
    if ($app.Process.HasExited) { throw "$($app.Name) closed by itself, code $($app.Process.ExitCode)" }
    Start-Sleep -Milliseconds 250
  }
  throw "Nothing on the screen of $($app.Name) has a name"
}

function Show-Parts($app) {
  Get-Parts $app | ForEach-Object {
    $box = $_.Cached.BoundingRectangle
    Write-Host ("part {0} '{1}' {2:0},{3:0} {4:0}x{5:0}" -f $_.Cached.ControlType.ProgrammaticName, $_.Cached.Name, $box.X, $box.Y, $box.Width, $box.Height)
  }
}

function Find-Part($app, $name) {
  $found = @(Get-Parts $app | Where-Object { $_.Cached.Name -clike $name })
  # A button rather than the words on it, or on something else.
  $text = [System.Windows.Automation.ControlType]::Text
  @($found | Where-Object { $_.Cached.ControlType -ne $text }) + $found | Select-Object -First 1
}

# The controls over the movie come up when the mouse moves.
function Wake-Controls {
  $at = [System.Windows.Forms.Cursor]::Position
  $script:nudge = -$nudge
  [Check.Window]::SetCursorPos($at.X + $nudge, $at.Y) | Out-Null
}
$nudge = 3

# Waits for something with this name, where * stands for anything.
function Get-Part($app, $name, $seconds = 20) {
  $until = (Get-Date).AddSeconds($seconds)
  while ($true) {
    $part = Find-Part $app $name
    if ($part) { return $part }
    if ((Get-Date) -gt $until) { Show-Parts $app; throw "Not on the screen of $($app.Name): $name" }
    Wake-Controls
    Start-Sleep -Milliseconds 200
  }
}

# How long ago the last press was.
$pressed = [System.Diagnostics.Stopwatch]::StartNew()

function Press-At($x, $y) {
  # Something that only shows with the mouse moving gets the time to.
  foreach ($away in 6, 3, 0) {
    [Check.Window]::SetCursorPos($x + $away, $y) | Out-Null
    Start-Sleep -Milliseconds 150
  }
  $pressed.Restart()
  [Check.Window]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero)
  Start-Sleep -Milliseconds 30
  [Check.Window]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
}

function Press($app, $name, $seconds = 20) {
  Focus-App $app
  $box = (Get-Part $app $name $seconds).Cached.BoundingRectangle
  # Until it stays where it is: things slide in, and lists make room.
  $same = 0
  foreach ($try in 1..20) {
    $before = $box
    Start-Sleep -Milliseconds 250
    $box = (Get-Part $app $name).Cached.BoundingRectangle
    if ($box -eq $before) { $same++ } else { $same = 0 }
    if ($same -eq 4) { break }
  }
  Press-At ($box.X + $box.Width / 2) ($box.Y + $box.Height / 2)
  Write-Host "Pressed $name"
}

# To Home, once the movie is closed: the page of its title may be open.
function Go-Home($app) {
  Get-Part $app "Check Show" | Out-Null
  if (Find-Part $app "Back") { Press $app "Back" }
}

function Press-Key($app, $keys) {
  Focus-App $app
  Start-Sleep -Milliseconds 200
  $pressed.Restart()
  [System.Windows.Forms.SendKeys]::SendWait($keys)
}

# What's in a box to type in.
function Read-Field($app, $name) {
  $field = Get-Part $app $name
  $field.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).Current.Value
}

# Where the movie is, in seconds, by the seek bar.
$Length = 180
function Get-Place($app) {
  $bar = Get-Part $app "Playback position"
  $bar.GetCurrentPattern([System.Windows.Automation.RangeValuePattern]::Pattern).Current.Value * $Length
}

function Check-Place($app, $what, $from, $to) {
  $at = Get-Place $app
  Check ("{0}: at {1:0.0} s, between {2:0} and {3:0}" -f $what, $at, $from, $to) ($at -ge $from -and $at -le $to)
}

# Presses the seek bar this far along.
function Seek-To($app, $second) {
  Focus-App $app
  $box = (Get-Part $app "Playback position").Cached.BoundingRectangle
  Press-At ($box.X + 8 + ($box.Width - 16) * $second / $Length) ($box.Y + $box.Height / 2)
}

# Presses something, and checks that the log says this before the room can have answered, and that
# nothing is taken back once it has.
function Check-AtOnce($app, $what, $says, $do) {
  $after = Log-Length $app
  & $do
  while ((Read-Log $app $after) -notmatch $says) {
    if ($pressed.ElapsedMilliseconds -gt 10000) { throw "Nothing came of it in 10 seconds: $what" }
    Start-Sleep -Milliseconds 15
  }
  $took = $pressed.ElapsedMilliseconds
  Check "$what after $took ms, and the room answers after 1600" ($took -lt $AtOnce)
  Start-Sleep 4
  # From then on: the room may still have been answering something from before.
  $rest = (Read-Log $app $after) -split $says, 2 | Select-Object -Last 1
  $playing = [regex]::Matches($rest, 'Set property: pause="(\w+)"') | ForEach-Object { $_.Groups[1].Value }
  Check "$what, and it stays so" ($says -eq $Jumped -or @($playing | Where-Object { $says -notlike "*$_*" }).Count -eq 0)
}

$Jumped = "first video frame after restart shown"
$Paused = 'Set property: pause="yes"'
$Resumed = 'Set property: pause="no"'

function Wait-ForMovie($app, $what, $episode, $after) {
  Wait-For "$what plays" 30 { (Read-Log $app $after) -match $Jumped -and (Is-Playing $app) }
  $asked = Get-Content "$Pictures\stand-in.log" | Select-String "/video/" | Select-Object -Last 1
  Check "it's episode $episode" ("$asked" -match "check-1-1-$episode-")
}

# The sources in the list, from the top, and what the mark on one says.
function Get-Sources($app) {
  Get-Part $app "Check 1080p" | Out-Null
  Start-Sleep 1
  $parts = Get-Parts $app
  $marks = $parts | Where-Object { $_.Cached.Name -in "Playing now", "Used last time" }
  $sources = $parts | Where-Object { $_.Cached.Name -match "^Check \d+p$" } | Sort-Object { $_.Cached.BoundingRectangle.Y }
  foreach ($source in $sources) {
    $mark = $marks | Where-Object { $source.Cached.BoundingRectangle.Contains($_.Cached.BoundingRectangle) }
    "$($source.Cached.Name) $($mark.Cached.Name)".Trim()
  }
}

# ---- what's checked ----

$failed = @()
function Part($what, $do) {
  Write-Host "`n== $what"
  try { & $do }
  catch {
    $script:failed += "$what ($_)"
    Write-Host "FAILED: $_ $($_.ScriptStackTrace)"
    foreach ($app in $me, $friend) {
      if ($app) {
        $told = 'Set property: (pause|aid|sid)=|queuing seek to|execute seek|frame after restart|Opening done|error|panicked|Couldn'
        (Read-Log $app) -split "`r?`n" | Select-String $told | Select-Object -Last 16 | ForEach-Object { Write-Host "$($app.Name): $_" }
      }
    }
    Picture "failed-$($failed.Count)"
  }
}

if (Test-Path $folder) { throw "$folder is there already" }
$env:BACKROW_MPV = "ao=null"
$env:BACKROW_LOG = "1"
$env:BACKROW_SERVER = $SlowServer
$env:BACKROW_SKIPS = "http://127.0.0.1:8791/skips"
# What PCs with a graphics card get, on Windows' stand-in for one.
$env:BACKROW_VIDEO = "layer"
$env:WGPU_ADAPTER_NAME = "Microsoft Basic Render Driver"
$env:WGPU_DX12_PRESENTATION_SYSTEM = "visual"
$env:RUNE_CPU_FIRST = "off"
$env:RUNE_RESIZE_SYNC = "on"

$movie = (Resolve-Path "$PSScriptRoot\..\testdata\episode.mkv").Path
$node = @{ FilePath = "node"; ArgumentList = "`"$PSScriptRoot\stand-in.mjs`"", "`"$movie`"", $Server; PassThru = $true }
$standIn = Start-Process @node -NoNewWindow -RedirectStandardOutput "$Pictures\stand-in.log" -RedirectStandardError "$Pictures\stand-in.err"
$opened = 0
$me = $null; $friend = $null
try {
  Wait-For "the stand-in is ready" 10 { (Get-Content "$Pictures\stand-in.log") -contains "ready" }

  Part "Playing an episode" {
    $script:me = Open-App "Omar"
    Get-Part $me "Check Show" 30 | Out-Null
    Check "there's nothing to carry on with yet" (-not (Find-Part $me "Carry on with*"))
    Press $me "Check Show"
    Press $me "Play episode 1, First"
    $sources = Get-Sources $me
    Check "no source is marked yet: $($sources -join ', ')" (($sources -join ",") -eq "Check 720p,Check 1080p,Check 2160p")
    Press $me "Check 1080p"
    Press $me "I have the rights*"
    Press $me "Play"
    Wait-ForMovie $me "the episode" 1 0
    # The room is open once it has a code.
    Get-Part $me "Code ???? ????" | Out-Null
    Wait-For "the room has a code" 20 { (Find-Part $me "Code *").Cached.Name -match "\d{4} \d{4}" }
  }

  Part "The time on the seek bar" {
    $box = (Get-Part $me "Playback position").Cached.BoundingRectangle
    $x = [int]($box.X + $box.Width / 2)
    # The little box with the time is this colour, and the film isn't.
    function Count-Box {
      $bitmap = New-Object System.Drawing.Bitmap 60, 20
      $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
      $graphics.CopyFromScreen(($x - 30), ([int]$box.Y - 29), 0, 0, $bitmap.Size)
      $count = 0
      foreach ($at in 0..1199) {
        $color = $bitmap.GetPixel($at % 60, [Math]::Floor($at / 60))
        if ($color.R -eq 0x2a -and $color.G -eq 7 -and $color.B -eq 0x0b) { $count++ }
      }
      $graphics.Dispose(); $bitmap.Dispose()
      $count
    }
    Check "it isn't there before the mouse is" ((Count-Box) -lt 100)
    [Check.Window]::SetCursorPos($x, $box.Y + 10) | Out-Null
    Start-Sleep 1
    Picture "seek-time"
    Check "it's there with the mouse on the bar" ((Count-Box) -gt 500)
  }

  Part "Pausing, resuming and seeking at once" {
    Check-AtOnce $me "Pausing with the space bar works" $Paused { Press-Key $me " " }
    $from = Get-Place $me
    Check-AtOnce $me "Seeking with a key works" $Jumped { Press-Key $me "{RIGHT}" }
    Check-Place $me "10 seconds on" ($from + 9) ($from + 11)
    Check-AtOnce $me "Seeking three times in a row works" $Jumped { Press-Key $me "{RIGHT}{RIGHT}{RIGHT}" }
    Check-Place $me "30 seconds more" ($from + 39) ($from + 41)
    Check-AtOnce $me "Resuming with the space bar works" $Resumed { Press-Key $me " " }
    Check-AtOnce $me "Pausing with a click on the movie works" $Paused { Press-At 500 300 }
    Check-AtOnce $me "Resuming with a click on the movie works" $Resumed { Press-At 500 300 }
    Check-AtOnce $me "Seeking with the bar works" $Jumped { Seek-To $me 20 }
    Check-Place $me "Where the bar was pressed" 19 32
  }

  Part "Next and previous episode, with the same subtitles and soundtrack" {
    # The file starts with Arabic subtitles and English sound, so these are the others.
    Press $me "Subtitles and sound"
    Press $me "In the file*"
    Press $me "English"
    Press $me "Sound*2"
    Press $me "Arabic"
    Start-Sleep 1
    Picture "subtitles-and-sound"
    Press $me "Subtitles and sound"
    $tracks = Get-Tracks $me
    Check "English subtitles and Arabic sound are on: $tracks" ($tracks -eq "ara sound, eng subtitles")
    Check "the first episode has none before it" (-not (Find-Part $me "Previous episode*"))
    foreach ($way in @("Next", 2, "Second"), @("Previous", 1, "First")) {
      $after = Log-Length $me
      Press $me "$($way[0]) episode: Check Show S01E0$($way[1])"
      Wait-ForMovie $me "the $($way[0].ToLower()) episode" $way[1] $after
      Start-Sleep 2
      $tracks = Get-Tracks $me $after
      Check "with the same: $tracks" ($tracks -eq "ara sound, eng subtitles")
      Get-Part $me "Check Show S01E0$($way[1])*" | Out-Null
      if ($way[1] -eq 2) {
        Get-Part $me "Previous episode*" | Out-Null
        Check "an episode that isn't out yet isn't offered" (-not (Find-Part $me "Next episode*"))
        Picture "next-episode"
      }
    }
  }

  Part "The source that's playing is marked" {
    Seek-To $me 40
    Start-Sleep 4
    Check-Place $me "Skipped ahead" 39 50
    Press $me "Change source"
    $sources = Get-Sources $me
    Picture "playing-now"
    Check "it's marked and on top: $($sources -join ', ')" ($sources[0] -eq "Check 1080p Playing now" -and $sources.Count -eq 3)
    $after = Log-Length $me
    Press $me "Check 720p"
    Press $me "Play"
    Wait-ForMovie $me "the other source" 1 $after
    Start-Sleep 4
    Check-Place $me "It carries on from the same spot" 42 90
  }

  Part "Continue watching" {
    Seek-To $me 70
    Start-Sleep 5
    $left = Get-Place $me
    Press $me "Back to browsing"
    Go-Home $me
    Get-Part $me "Carry on with Check Show. S1 E1 *2 min left" | Out-Null
    Start-Sleep 1
    Picture "continue-watching"
    $after = Log-Length $me
    Press $me "Carry on with*"
    Wait-ForMovie $me "what was started" 1 $after
    Check-Place $me "It carries on from $([int]$left) s" ($left - 3) ($left + 15)
    Press-Key $me " "
    Start-Sleep 4
    $left = Get-Place $me
    Close-App $me
    $script:me = Open-App "Omar"
    Press $me "Carry on with Check Show. S1 E1 *" 30
    Wait-ForMovie $me "what was started, after closing BackRow," 1 0
    Check-Place $me "It carries on from $([int]$left) s" ($left - 3) ($left + 15)
    Seek-To $me 172
    Start-Sleep 4
    Press $me "Back to browsing"
    Go-Home $me
    Press $me "Carry on with Check Show. S1 E2 *Next episode"
    Get-Part $me "Check Show S01E02" | Out-Null
    Press $me "Close"
  }

  Part "The source that was used last is marked" {
    Press $me "Check Show"
    Get-Part $me "Play S1 E2" | Out-Null
    Press $me "Play episode 1, First"
    $sources = Get-Sources $me
    Picture "used-last-time"
    Check "it's marked and on top: $($sources -join ', ')" ($sources[0] -eq "Check 720p Used last time" -and $sources.Count -eq 3)
    $after = Log-Length $me
    Press $me "Check 1080p"
    Press $me "Play"
    Wait-ForMovie $me "another source" 1 $after
  }

  Part "A party with a friend" {
    Press $me "Copy link"
    Start-Sleep 1
    $link = Get-Clipboard
    Check "the link was copied" ($link -like "$SlowServer/r/*")
    $script:friend = Open-App "Friend" "--join", $link
    Wait-ForMovie $friend "the friend's movie" 1 0
    Wait-For "both play" 20 { (Is-Playing $me) -and (Is-Playing $friend) }
    Start-Sleep 5
    Check-AtOnce $me "Pausing works" $Paused { Press-Key $me " " }
    Check "the friend's movie paused too" (-not (Is-Playing $friend))
    $mine = Get-Place $me
    Focus-App $friend
    Check-Place $friend "The friend is at the same spot" ($mine - 1) ($mine + 1)
    Press $me "I'm ready"
    Get-Part $me "1 of 2 ready" | Out-Null
    Picture "ready"
    Press $me "You're ready. Press to take it back"
    Get-Part $me "0 of 2 ready" | Out-Null
    Start-Sleep 2
    Press $me "I'm ready"
    Get-Part $me "1 of 2 ready" | Out-Null
    Start-Sleep 4
    Check "nobody watches before the friend is ready" (-not (Is-Playing $me) -and -not (Is-Playing $friend))
    Press-Key $friend " "
    Wait-For "both play again" 10 { (Is-Playing $me) -and (Is-Playing $friend) }
    Close-App $friend
    Start-Sleep 5
    Check "the movie goes on when the friend leaves" (Is-Playing $me)
  }

  Part "Joining asks for a name" {
    $link = Get-Clipboard
    # While this window is in front: over the movie it shows only then.
    Focus-App $me
    $code = (Get-Part $me "Code *").Cached.Name -replace "^Code "
    # A second name counts, and this one is only a space.
    $script:friend = Open-App "Nameless" "--name", '" "'
    Press $friend "Join a party"
    # The ticket folds out first, which takes a slow machine a while.
    Start-Sleep 4
    Press $friend "Invite code"
    Press-Key $friend "^v"
    # The ticket has the link's code on it, not the link.
    Wait-For "the ticket shows the code $code" 10 { (Read-Field $friend "Invite code") -eq $code }
    Press $friend "Join them"
    Get-Part $friend "Write your name*" | Out-Null
    Picture "no-name"
    Start-Sleep 3
    Check "nobody gets in without a name" ((Find-Part $friend "Join them") -and (Get-Part $me "1 in the row"))
    # The name's field has the keys already.
    Press-Key $friend "Sam"
    Press $friend "Join them"
    Get-Part $me "2 in the row" | Out-Null
    Wait-ForMovie $friend "the movie of who has a name now" 1 0
    Close-App $friend
    Start-Sleep 5
    Check "the movie goes on when they leave" (Is-Playing $me)
  }

  Part "Taking something off Continue watching" {
    Seek-To $me 70
    Start-Sleep 4
    # Friends were invited, so it asks first.
    Press $me "Leave"
    Get-Part $me "Leave the party*" | Out-Null
    Press $me "Leave"
    Go-Home $me
    # The cross shows with the mouse on the card.
    $box = (Get-Part $me "Carry on with*").Cached.BoundingRectangle
    [Check.Window]::SetCursorPos($box.X + 40, $box.Y + 60) | Out-Null
    Press $me "Remove from this row"
    Wait-For "it's gone" 5 { -not (Find-Part $me "Carry on with*") }
    Close-App $me
  }
  Part "Downloading an episode" {
    $script:me = Open-App "Omar"
    Press $me "Check Show" 30
    Press $me "Download S1 E?"
    Get-Sources $me | Out-Null
    # The one that arrives slowly.
    Press $me "Check 2160p"
    Press $me "Download"
    $far = { [int]((Get-Part $me "*% *of * MB").Cached.Name -replace "%.*") }
    Wait-For "it arrives" 20 { (& $far) -ge 5 }
    Press $me "Pause"
    Get-Part $me "Resume" | Out-Null
    Start-Sleep 1
    $paused = & $far
    Start-Sleep 4
    Picture "download-paused"
    Check "it stays at $paused% while paused" ((& $far) -eq $paused -and $paused -lt 90)
    Press $me "Resume"
    Wait-For "it goes on" 20 { (& $far) -gt $paused }
    $after = Log-Length $me
    Press $me "Play S1 E?"
    Wait-For "it plays while it downloads" 30 { (Read-Log $me $after) -match $Jumped -and (Is-Playing $me) }
    Press $me "Back to browsing"
    Get-Part $me "Downloaded. Show downloads" 60 | Out-Null
    Start-Sleep 1
    Picture "downloaded"
  }

  Part "Playing and deleting what's downloaded" {
    # Except for whether the link still works, for friends who join.
    $asked = { @(Get-Content "$Pictures\stand-in.log" | Select-String "/video/.* bytes=(?!0-0$)").Count }
    $before = & $asked
    $after = Log-Length $me
    Press $me "Downloaded. Show downloads"
    Get-Part $me "1 download on this PC" | Out-Null
    Start-Sleep 1
    Picture "downloads-page"
    Press $me "Play Check Show*"
    Wait-For "it plays" 30 { (Read-Log $me $after) -match $Jumped -and (Is-Playing $me) }
    Check "nothing is fetched again" ((& $asked) -eq $before)
    Press $me "Back to browsing"
    if (-not (Find-Part $me "1 download on this PC")) { Press $me "Downloads" }
    Get-Part $me "1 download on this PC" | Out-Null
    Press $me "Delete"
    Get-Part $me "Delete this movie*" | Out-Null
    Press $me "Delete"
    Get-Part $me "Nothing downloaded yet*" | Out-Null
    $left = @(Get-ChildItem "$folder\Omar" -Recurse -Filter *.mkv | ForEach-Object { $_.FullName })
    Check "its file is gone: $($left -join ', ')" ($left.Count -eq 0)
    Close-App $me
  }

  # Which episode of the other show was asked for last.
  function Get-SkipEpisode {
    $asked = Get-Content "$Pictures\stand-in.log" | Select-String "/video/tt9000001-1-(\d)" | Select-Object -Last 1
    $asked.Matches[0].Groups[1].Value
  }

  Part "Skipping an opening, by a friend" {
    $script:me = Open-App "Omar"
    Press $me "Skip Show" 30
    Press $me "Play episode 1, Opening"
    Get-Sources $me | Out-Null
    Press $me "Check 1080p"
    Press $me "I have the rights*"
    Press $me "Play"
    Wait-For "it plays" 30 { (Read-Log $me) -match $Jumped -and (Is-Playing $me) }
    Get-Part $me "Code ???? ????" | Out-Null
    Check "there's nothing to skip yet" (-not (Find-Part $me "Skip intro"))
    Press $me "Copy link"
    Start-Sleep 1
    $script:friend = Open-App "Friend" "--join", (Get-Clipboard)
    Wait-For "the friend watches too" 30 { (Read-Log $friend) -match $Jumped -and (Is-Playing $friend) -and (Is-Playing $me) }
    Start-Sleep 4
    Focus-App $me
    Seek-To $me 22
    Start-Sleep 4
    Get-Part $me "Skip intro" | Out-Null
    Picture "skip-intro"
    Press $friend "Skip intro"
    Start-Sleep 4
    Check-Place $friend "The friend is past the opening" 79 95
    Check "the button is gone" (-not (Find-Part $friend "Skip intro"))
    Focus-App $me
    Check-Place $me "And so am I" 79 98
    Check "there's nothing to skip anymore" (-not (Find-Part $me "Skip intro"))
  }

  Part "The next episode by itself" {
    Focus-App $me
    Seek-To $me 142
    Get-Part $me "Next episode in *" | Out-Null
    Get-Part $me "Not now" | Out-Null
    Picture "next-in"
    Focus-App $friend
    Check "a friend isn't asked" (-not (Find-Part $friend "Not now"))
    Focus-App $me
    ($after, $theirs) = (Log-Length $me), (Log-Length $friend)
    Wait-For "the next episode starts" 30 { (Get-SkipEpisode) -eq 2 }
    Wait-For "both watch it" 30 {
      $mine = (Read-Log $me $after) -match $Jumped -and (Is-Playing $me)
      $mine -and (Read-Log $friend $theirs) -match $Jumped -and (Is-Playing $friend)
    }
    Get-Part $me "Skip Show S01E02*" | Out-Null
    Close-App $friend
    Start-Sleep 4
    # Nobody knows where this one's credits are, so it's at the end that it asks.
    Seek-To $me 171
    Start-Sleep 4
    Check "it doesn't ask before the end" (-not (Find-Part $me "Not now"))
    Get-Part $me "Next episode in *" 20 | Out-Null
    Press $me "Not now"
    Start-Sleep 14
    Picture "stays"
    Check "it stays with this one" ((Get-SkipEpisode) -eq 2 -and -not (Find-Part $me "Not now"))
    Close-App $me
  }

  Part "My List" {
    $script:me = Open-App "Omar"
    Get-Part $me "Check Show" 30 | Out-Null
    Check "there's no list yet" (-not (Find-Part $me "My List"))
    Press $me "Check Show"
    Press $me "Add to My List"
    Get-Part $me "Remove from My List" | Out-Null
    Start-Sleep 1
    Picture "my-list-button"
    Press $me "Back"
    Get-Part $me "My List" | Out-Null
    Close-App $me
    $script:me = Open-App "Omar"
    Get-Part $me "My List" 30 | Out-Null
    # The show is there once more, in the addon's own list, and the cross only in this one.
    $box = (Get-Part $me "Remove Check Show from My List").Cached.BoundingRectangle
    [Check.Window]::SetCursorPos($box.X + 10, $box.Y + 60) | Out-Null
    Start-Sleep 1
    Picture "my-list"
    Press $me "Remove Check Show from My List"
    Wait-For "the row goes with the last one" 5 { -not (Find-Part $me "My List") }
    Press $me "Check Show"
    Get-Part $me "Add to My List" | Out-Null
    Close-App $me
  }

  Part "Pressing the subtitle line that's heard" {
    # Subtitles next to the movie, whose lines are said at other times than the movie's own.
    New-Item -ItemType Directory -Force "$folder\beside" | Out-Null
    Copy-Item $movie "$folder\beside\Lines to press.mkv"
    Copy-Item "$PSScriptRoot\..\testdata\lines.srt" "$folder\beside\Lines to press.ar.srt"
    $script:me = Open-App "Lines" "`"$folder\beside\Lines to press.mkv`""
    Wait-For "it plays" 30 { (Read-Log $me) -match $Jumped -and (Is-Playing $me) }
    Press-Key $me " "
    Seek-To $me 60
    Start-Sleep 4
    $at = Get-Place $me
    Press $me "Subtitles and sound"
    Press $me "Press the line you hear"
    # The list opens at line 17, which is said then.
    Get-Part $me "* 17" | Out-Null
    Start-Sleep 1
    Picture "lines"
    $after = Log-Length $me
    Press $me "* 20"
    Get-Part $me "Timed by the line you pressed." | Out-Null
    Start-Sleep 3
    Picture "line-pressed"
    # That line starts at 71.7 s in the file, and people press a little after they hear it.
    $moved = [double](Last-Set $me "sub-delay" $after)
    $wanted = $at - 0.3 - 71.7
    Check "the subtitles moved by $moved s, about $([Math]::Round($wanted, 1))" ([Math]::Abs($moved - $wanted) -lt 1.5)
    Check "the movie is still paused" (-not (Is-Playing $me))
    Press $me "Back to subtitles"
    Get-Part $me "Match the movie" | Out-Null
    Close-App $me
    $script:me = Open-App "Lines" "`"$folder\beside\Lines to press.mkv`""
    Wait-For "they're where they were pressed to, after closing BackRow" 30 { [double](Last-Set $me "sub-delay") -eq $moved }
    Close-App $me
  }
} finally {
  foreach ($app in $me, $friend) {
    if ($app -and -not $app.Process.HasExited) { $app.Process.Kill() }
  }
  $standIn.Kill()
}
if ($failed) { throw "Failed:`n$($failed -join "`n")" }
