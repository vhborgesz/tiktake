Optional: place ffmpeg.exe and ffprobe.exe here before `npm run tauri build`
(scripts/fetch-ffmpeg.ps1 does it) to ship FFmpeg inside the Windows installer.
If this folder has no binaries, TikTake uses FFmpeg from PATH or the folder set in Settings.
