# Downloads a Windows FFmpeg build (ffmpeg.exe + ffprobe.exe) into src-tauri/resources/ffmpeg
# so that `npm run tauri build` bundles it with the installer.
# Source: gyan.dev "release essentials" build (GPLv3). If you redistribute the installer,
# you must comply with FFmpeg's license (ship the license text and offer the corresponding source).
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$dest = Join-Path $root "src-tauri\resources\ffmpeg"
$url  = if ($env:FFMPEG_URL) { $env:FFMPEG_URL } else { "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip" }
$tmp  = Join-Path ([IO.Path]::GetTempPath()) ("tiktake-ffmpeg-" + [guid]::NewGuid())
New-Item -ItemType Directory -Force -Path $tmp, $dest | Out-Null
Write-Host "Downloading $url"
Invoke-WebRequest -Uri $url -OutFile "$tmp\ffmpeg.zip" -UseBasicParsing
Expand-Archive "$tmp\ffmpeg.zip" -DestinationPath $tmp
foreach ($exe in "ffmpeg.exe", "ffprobe.exe") {
  $f = Get-ChildItem -Path $tmp -Recurse -Filter $exe | Select-Object -First 1
  if (-not $f) { throw "$exe not found in archive" }
  Copy-Item $f.FullName (Join-Path $dest $exe) -Force
}
$lic = Get-ChildItem -Path $tmp -Recurse -Filter "LICENSE*" | Select-Object -First 1
if ($lic) { Copy-Item $lic.FullName (Join-Path $dest "FFMPEG_LICENSE.txt") -Force }
& (Join-Path $dest "ffmpeg.exe") -hide_banner -version | Select-Object -First 1
Remove-Item -Recurse -Force $tmp
Write-Host "FFmpeg ready in $dest"
