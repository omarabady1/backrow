# Makes the key BackRow for Android is signed with, once, on the PC of whoever releases it, and puts a
# copy where only the "Release Android" check on main gets it. Phones only update an app signed with
# the same key, so the folder it makes is worth a backup. With the key there already, it only puts the
# copy there again. Needs Git for Windows, and gh signed in as the repository's owner.
param(
    [string]$Folder = "$env:USERPROFILE\BackRow Android key",
    [string]$Repo = "omarabady1/backrow"
)
$ErrorActionPreference = "Stop"
# Otherwise Windows PowerShell may put three bytes of its own before what gh is given.
[Console]::InputEncoding = New-Object Text.UTF8Encoding $false
$key = "$Folder\BackRow.p12"
$passwordFile = "$Folder\password.txt"
$git = Split-Path (Split-Path (Get-Command git).Source)
$openssl = "$git\usr\bin\openssl.exe", "$git\mingw64\bin\openssl.exe" | Where-Object { Test-Path $_ } | Select-Object -First 1
if (!$openssl) { throw "Git's openssl isn't there" }

function Must($what) { if ($LASTEXITCODE) { throw "$what didn't work" } }

if (!(Test-Path $key)) {
    New-Item -ItemType Directory -Force $Folder | Out-Null
    $password = (& $openssl rand -hex 24).Trim()
    [IO.File]::WriteAllText($passwordFile, $password)
    $private = "$Folder\private.pem"
    $certificate = "$Folder\certificate.pem"
    $ErrorActionPreference = "Continue" # openssl shows its progress as errors
    & $openssl req -x509 -newkey rsa:4096 -sha256 -days 12000 -nodes -subj "/CN=BackRow" `
        -keyout $private -out $certificate 2>$null
    Must "Making the key"
    & $openssl pkcs12 -export -name backrow -inkey $private -in $certificate -out $key -passout "file:$passwordFile"
    Must "Keeping the key"
    $ErrorActionPreference = "Stop"
    Remove-Item $private, $certificate
}

# A place for secrets that only main can open.
$rules = '{"deployment_branch_policy":{"protected_branches":false,"custom_branch_policies":true}}'
$rules | gh api -X PUT "repos/$Repo/environments/android-release" --input - --silent
Must "Making the place for the key"
$branches = gh api "repos/$Repo/environments/android-release/deployment-branch-policies" --jq ".branch_policies[].name"
if ($branches -notcontains "main") {
    gh api -X POST "repos/$Repo/environments/android-release/deployment-branch-policies" -f name=main --silent
    Must "Letting main in"
}
[Convert]::ToBase64String([IO.File]::ReadAllBytes($key)) | gh secret set ANDROID_KEY --env android-release --repo $Repo
Must "Putting the key there"
Get-Content $passwordFile | gh secret set ANDROID_KEY_PASSWORD --env android-release --repo $Repo
Must "Putting its password there"

# What anyone may know: which key it is, for android/release-key.sha256.
$about = & $openssl pkcs12 -in $key -passin "file:$passwordFile" -nokeys -clcerts | & $openssl x509 -noout -fingerprint -sha256
Must "Reading the key"
"The key is in $Folder"
"Its SHA-256: " + (($about -split "=")[1] -replace ":").Trim().ToLower()
