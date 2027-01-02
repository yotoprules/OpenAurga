#!/bin/sh
# Makes the video that the simulated AURGA sends in the tests of the iOS app. Needs ffmpeg. Usage: clip.sh OUTPUT.h264
exec ffmpeg -v error -y -f lavfi -i testsrc2=s=1280x720:r=60:d=20 -c:v libx264 -preset ultrafast -pix_fmt yuv420p -b:v 8M \
    -g 9999 -sc_threshold 0 -x264-params slices=1:aud=0 "$1"
