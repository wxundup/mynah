#!/bin/bash
# shot.sh NAME SECONDS "SCRIPT" [WxH]: runs the app on test data and saves tools/out/NAME.png
cd "$(dirname "$0")/.."; export MYNAH_DATA="${DATA:-D:/Repos/mynah/tools/out/data}"
MYNAH_PLAY="${PLAY-D:/VoiceTraining/bratty-warm/test_in/female_lively.wav}" MYNAH_SHOT="D:/Repos/mynah/tools/out/$1.png" MYNAH_SHOT_AT=$2 MYNAH_DO="$3" MYNAH_SIZE="${4:-1160x760}" timeout 30 ./target/quick/mynah.exe
