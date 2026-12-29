#!/bin/bash
# lab.sh NAME WHO PITCH "RENDER ARGS" : renders the test speaker with voice NAME and measures everything
cd "$(dirname "$0")"; export MYNAH_DATA=D:/Repos/mynah/tools/out/data; L=out/lab; o=$L/$5$1_$2.wav; T=D:/VoiceTraining/bratty-warm/dataset
../target/quick/mynah-cli.exe render $1 $L/in/$2.wav $o --block 20 --look 20 --fade 10 --pitch $3 $4 | grep -E "overlap|rror"
.venv/Scripts/python voicelab.py --mos --target $T --from $L/in/$2.wav $3 $o 2>&1 | grep -E "mos|Error" & .venv/Scripts/python words.py $o 2>&1 | grep words & wait
