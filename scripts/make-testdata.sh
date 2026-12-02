#!/usr/bin/env bash
# Regenerates the synthetic test media used by the test report (no real footage or music).
# Usage: scripts/make-testdata.sh [outdir]   (default: testdata)
set -euo pipefail
OUT="${1:-testdata}"; M="$OUT/media"; A="$OUT/music"; mkdir -p "$M" "$A"
F="ffmpeg -hide_banner -loglevel error -y"
V="-c:v libx264 -preset veryfast -crf 20 -pix_fmt yuv420p"

# 95 s, 1280x720: 0-20 testsrc2 (motion) | 20-35 static | 35-55 mandelbrot | 55-70 blurred | 70-95 skin-tone block
$F -f lavfi -i "testsrc2=s=1280x720:r=30:d=20" -f lavfi -i "color=c=0x404040:s=1280x720:r=30:d=15" \
   -f lavfi -i "mandelbrot=s=1280x720:r=30,trim=duration=20" -f lavfi -i "testsrc2=s=1280x720:r=30:d=15" \
   -f lavfi -i "color=c=0x101418:s=1280x720:r=30:d=25" -f lavfi -i "color=c=0xc89070:s=360x500:r=30:d=25" \
   -f lavfi -i "sine=f=220:d=95:sample_rate=48000" \
   -filter_complex "[3:v]gblur=sigma=25[b];[4:v][5:v]overlay=x='460+120*sin(t)':y=110[s];[0:v][1:v][2:v][b][s]concat=n=5:v=1:a=0,setpts=N/30/TB[v];[6:a]volume='0.2+0.6*gt(mod(t\,0.5)\,0.4)':eval=frame[a]" \
   -map "[v]" -map "[a]" $V -c:a aac -b:a 128k -shortest "$M/synthetic_scenes.mp4"
# 40 s native vertical
$F -f lavfi -i "testsrc2=s=1080x1920:r=30:d=40" -f lavfi -i "sine=f=330:d=40" $V -c:a aac -shortest "$M/synthetic_vertical.mp4"
# 8 s MKV without audio (too short for a 15 s highlight; convert test)
$F -f lavfi -i "testsrc=s=640x360:r=25:d=8" -c:v libx264 -pix_fmt yuv420p "$M/synthetic_short.mkv"
# 30 s near-black AVI (must be rejected by the quality gates)
$F -f lavfi -i "color=c=0x050505:s=640x360:r=25:d=30" -f lavfi -i "anullsrc=r=44100:cl=stereo" -c:v mpeg4 -q:v 5 -c:a pcm_s16le -t 30 "$M/synthetic_black.avi"
# 30 s subject moving left->right at 36 px/s (tracked-crop test)
$F -f lavfi -i "color=c=0x14161a:s=1280x720:r=30:d=30" -f lavfi -i "color=c=0xc89070:s=220x320:r=30:d=30" -f lavfi -i "sine=f=200:d=30" \
   -filter_complex "[0:v][1:v]overlay=x='60+36*t':y=200,noise=alls=8:allf=t[v]" -map "[v]" -map 2:a $V -c:a aac -shortest "$M/synthetic_moving_subject.mp4"

# Click tracks with known tempo (BPM detection test)
click() { # name bpm freq bass(0/1)
  local p; p=$(python3 -c "print(60/$2)")
  $F -f lavfi -i "aevalsrc='(0.9*exp(-40*mod(t\,$p))*sin(2*PI*$3*t))+$4*0.6*sin(2*PI*55*t)':s=44100:d=40" -c:a libmp3lame -b:a 192k "$A/$1.mp3"
}
click "Synth - Rage 140" 140 1800 1
click "Synth - Dark 150" 150 900 1
$F -f lavfi -i "aevalsrc='0.4*sin(2*PI*220*t)*(0.75+0.25*sin(2*PI*t*80/60))+0.3*sin(2*PI*330*t)':s=44100:d=40" -c:a libmp3lame -b:a 192k "$A/Synth - Ambient 80.mp3"
echo "Test media written to $OUT"
