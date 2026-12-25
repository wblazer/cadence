The four Chime files are synthetic stereo test tones, 6,007 source frames at
48 kHz. Their different left/right frequencies and phases expose channel swaps,
delay, padding and lost tails. They are not recordings. Tests read the fixtures
directly. Cadence and its test suite require no external codec executables.

To regenerate in an empty folder with FFmpeg 9 and libmp3lame/libvorbis:

```sh
ffmpeg -f lavfi -i 'aevalsrc=0.3*sin(2*PI*440*t)|0.2*cos(2*PI*660*t):s=48000,atrim=end_sample=6007' \
  -c:a flac -metadata_header_padding 0 chime.flac -c:a libvorbis chime.ogg \
  -c:a libmp3lame -q:a 3 chime.mp3 -c:a pcm_s16be chime.aiff
```
