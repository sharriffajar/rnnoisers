#!/usr/bin/env bash
set -euo pipefail

LIB="${1:-$(pwd)/target/release/libbs2b.so.0}"
if [ ! -f "$LIB" ]; then
  echo "error: library not found at $LIB" >&2
  exit 1
fi

FILES=(
  "/root/rubberbandrs/tests/data/speech_44k_stereo.wav"
  "/root/rubberbandrs/tests/data/demo_mixed_44k.wav"
  "/root/rubberbandrs/tests/data/car-horn.wav"
  "/root/chromaprintrs/tests/data/test.mp3"
)

PASS=0
TOTAL=0
for f in "${FILES[@]}"; do
  if [ ! -f "$f" ]; then
    echo "skip: $f (not found)"
    continue
  fi
  name="$(basename "$f")"
  info="$(ffprobe -v error -select_streams a:0 -show_entries stream=sample_rate,channels,duration -of csv=p=0 "$f")"
  for prof in default cmoy jmeier; do
    TOTAL=$((TOTAL + 1))
    h_sys="$(ffmpeg -hide_banner -loglevel error -i "$f" -ac 2 -af "bs2b=profile=${prof}" -f f32le -c:a pcm_f32le - | sha256sum | awk '{print $1}')"
    h_rs="$(LD_PRELOAD="$LIB" ffmpeg -hide_banner -loglevel error -i "$f" -ac 2 -af "bs2b=profile=${prof}" -f f32le -c:a pcm_f32le - | sha256sum | awk '{print $1}')"
    if [ "$h_sys" != "$h_rs" ]; then
      echo "FAIL: $name [$info] profile=$prof sys=$h_sys rs=$h_rs"
      exit 1
    fi
    PASS=$((PASS + 1))
    echo "PASS: $name [$info] profile=$prof ($h_rs)"
  done
done

echo "Corpus matrix: ${PASS}/${TOTAL} bit-exact SHA-256 matches."
