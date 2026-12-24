# Has Windows speak for ten minutes, opens that with subtitles that start 8 seconds early and run at
# another frame rate, and checks that the player times them. For the GitHub check, in Windows
# PowerShell, which has the voices.
param([string]$Player)
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Speech
$folder = Join-Path $env:TEMP "backrow-timing"
New-Item -ItemType Directory -Force $folder | Out-Null

$rate = 16000
$format = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo $rate, Sixteen, Mono
$voice = New-Object System.Speech.Synthesis.SpeechSynthesizer
$words = "the train leaves before morning and nobody knows where she went with all that money".Split()
$random = New-Object Random 7
$sound = New-Object System.IO.MemoryStream
$sound.SetLength(2 * $rate * 20)
$speed = 25 / (24000 / 1001)
function Clock($at) { [TimeSpan]::FromSeconds(($at - 8) / $speed).ToString("hh\:mm\:ss\,fff") }
$lines = foreach ($number in 1..150) {
  $line = (1..$random.Next(2, 15) | ForEach-Object { $words[$random.Next($words.Length)] }) -join " "
  $spoken = New-Object System.IO.MemoryStream
  $voice.SetOutputToAudioStream($spoken, $format)
  $voice.Speak($line)
  $from = $sound.Length / 2 / $rate
  $sound.Position = $sound.Length
  $spoken.WriteTo($sound)
  $to = $sound.Length / 2 / $rate
  $sound.SetLength($sound.Length + 2 * [int]($rate * (0.3, 0.6, 1, 2, 4, 7)[$random.Next(6)]))
  "$number", "$(Clock $from) --> $(Clock $to)", $line, ""
}
$voice.Dispose()
[System.IO.File]::WriteAllLines("$folder\Spoken.en.srt", [string[]]$lines)
$file = [System.IO.File]::Create("$folder\Spoken.mkv")
$head = New-Object System.IO.BinaryWriter $file
$text = [System.Text.Encoding]::ASCII
$head.Write($text.GetBytes("RIFF")); $head.Write([int](36 + $sound.Length))
$head.Write($text.GetBytes("WAVEfmt ")); $head.Write([int]16)
$head.Write([int16]1); $head.Write([int16]1); $head.Write([int]$rate); $head.Write([int](2 * $rate))
$head.Write([int16]2); $head.Write([int16]16)
$head.Write($text.GetBytes("data")); $head.Write([int]$sound.Length)
$sound.WriteTo($file)
$head.Dispose()
Write-Host "$([int]($sound.Length / 2 / $rate)) seconds were spoken"

$env:BACKROW_MPV = "ao=null"
$env:BACKROW_FOLDER = $folder
$app = Start-Process $Player -ArgumentList "`"$folder\Spoken.mkv`"" -PassThru
try {
  foreach ($second in 1..60) {
    Start-Sleep 1
    if ($app.HasExited) { throw "The player closed by itself, code $($app.ExitCode)" }
    $saved = Get-Content -Raw "$folder\.data\subtitles.json" -ErrorAction SilentlyContinue
    if ($saved -match '"is_final":\s*true') { break }
  }
  $timed = ($saved | ConvertFrom-Json).movies[0][1].timed
  Write-Host "After $second seconds: $($timed | ConvertTo-Json -Compress -Depth 5)"
  $found = $timed.alignment
  if (-not $timed.is_final -or $found.pieces.Count -ne 1) { throw "The subtitles weren't timed" }
  $isOff = [Math]::Abs($found.pieces[0].offset - 8) -gt 0.3 -or [Math]::Abs($found.speed - $speed) -gt 0.0005
  if ($isOff) { throw "The subtitles were timed wrong" }
  # What it listened to doesn't stay behind.
  $left = Get-ChildItem -Recurse $folder | Where-Object { $_.Length -gt 1MB -and $_.Name -ne "Spoken.mkv" }
  if ($left) { throw "Left behind: $($left.FullName -join ', ')" }
} finally {
  if (-not $app.HasExited) { $app.Kill() }
}
