#!/bin/sh
# Small and slow, because simulators on busy computers have trouble keeping up.
# Makes the video that the simulated AURGA sends in the tests of the iOS app. Needs ffmpeg. Usage: clip.sh OUTPUT.h264
exec ffmpeg -v error -y -f lavfi -i testsrc2=s=640x360:r=10:d=60 -c:v libx264 -preset ultrafast -pix_fmt yuv420p -crf 30 \
    -g 9999 -sc_threshold 0 -x264-params slices=1:aud=0 "$1"
