# sweep.sh NAME ARGS... : render both test files with these settings
n=$1; shift
for f in male_calm female_lively; do ../target/release/mynah-cli.exe render brattywarm D:/VoiceTraining/bratty-warm/test_in/$f.wav out/q/m_${f}_$n.wav --similarity 0.5 "$@" | grep -o "overlap match [0-9.]*" > out/q/m_${f}_$n.txt; done
