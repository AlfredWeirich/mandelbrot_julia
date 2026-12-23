#!/usr/bin/env bash
set -euo pipefail

# Encodes Julia animation PNG sequences (`frame_0000.png`, ...) into both
# an H.264 MP4 video and a high-quality looping animated GIF via ffmpeg.

DIR="."
FPS=30
OUT_NAME="julia_orbit"
GIF_WIDTH=800
CLEAN=false

usage() {
    cat <<EOF
Usage: $0 [OPTIONS]

Encodes <dir>/frame_0000.png ... into <dir>/<name>.mp4 and <dir>/<name>.gif.

Options:
  -d, --dir <DIR>         Directory containing frame_0000.png ... (default: .)
  -f, --fps <FPS>         Framerate for MP4 and GIF (default: 30)
  -o, --output <NAME>     Base filename without extension (default: julia_orbit)
  -w, --gif-width <PX>    Target width in pixels for the GIF, 0 = original (default: 800)
      --clean             Delete frame_*.png after successful encoding
  -h, --help              Show this help
EOF
}

while [ $# -gt 0 ]; do
    case "$1" in
        -d|--dir)       DIR="$2"; shift 2 ;;
        -f|--fps)       FPS="$2"; shift 2 ;;
        -o|--output)    OUT_NAME="$2"; shift 2 ;;
        -w|--gif-width) GIF_WIDTH="$2"; shift 2 ;;
        --clean)        CLEAN=true; shift ;;
        -h|--help)      usage; exit 0 ;;
        *)
            echo "Unknown option: $1" >&2
            usage >&2
            exit 1
            ;;
    esac
done

if ! command -v ffmpeg >/dev/null 2>&1; then
    echo "Error: ffmpeg not found. Install it e.g. with: brew install ffmpeg" >&2
    exit 1
fi

if [ ! -f "$DIR/frame_0000.png" ]; then
    echo "Error: $DIR/frame_0000.png not found." >&2
    exit 1
fi

MP4_OUT="$DIR/${OUT_NAME}.mp4"
GIF_OUT="$DIR/${OUT_NAME}.gif"

echo "==> Encoding MP4: $MP4_OUT (${FPS} fps)"
ffmpeg -y -hide_banner -loglevel warning \
    -framerate "$FPS" \
    -i "$DIR/frame_%04d.png" \
    -vf "scale=trunc(iw/2)*2:trunc(ih/2)*2" \
    -c:v libx264 -crf 18 -preset slow -pix_fmt yuv420p -movflags +faststart \
    "$MP4_OUT"

if [ "$GIF_WIDTH" -gt 0 ] 2>/dev/null; then
    GIF_SCALE="scale=${GIF_WIDTH}:-1:flags=lanczos,"
else
    GIF_SCALE=""
fi

echo "==> Encoding Animated GIF: $GIF_OUT (${FPS} fps, width=${GIF_WIDTH:-orig})"
ffmpeg -y -hide_banner -loglevel warning \
    -framerate "$FPS" \
    -i "$DIR/frame_%04d.png" \
    -vf "fps=${FPS},${GIF_SCALE}split[s0][s1];[s0]palettegen=stats_mode=diff[p];[s1][p]paletteuse=dither=bayer:bayer_scale=3" \
    -loop 0 \
    "$GIF_OUT"

if [ "$CLEAN" = true ]; then
    echo "==> Removing source PNG frames in $DIR"
    rm -f "$DIR"/frame_*.png
fi

echo "Done:"
ls -lh "$MP4_OUT" "$GIF_OUT"
