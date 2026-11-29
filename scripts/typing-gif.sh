#!/bin/sh
# typing-gif.sh <out.gif> <text> [chunk]: type <text> at the caret of the rtd.sh run, a shot after
# each <chunk> characters (default 2), then one GIF at a steady 10 fps that holds its last frame.
# Extra steps after typing: RTD_GIF_AFTER="dclick X Y; hotkey CmdOrCtrl+B" (rtd.sh commands).
# RTD_GIF_CROP=w:h:x:y crops the window shot.
set -eu
out=${1:?typing-gif.sh <out.gif> <text> [chunk]}; text=${2:?text}; chunk=${3:-2}
REPO=$(cd "$(dirname "$0")/.." && pwd)
R="$REPO/.claude/skills/verify-realtime-tex/rtd.sh"
FF=${FFMPEG:-ffmpeg}
dir="$($R evidence)/gif"; rm -rf "$dir"; mkdir -p "$dir"
n=0; list="$dir/list.txt"; : > "$list"
frame() { # frame <seconds shown>
  # settled = two shots in a row alike: while rtex lags, the typed text is drawn over the next word
  prev=; i=0
  while [ $i -lt 20 ]; do
    sleep 0.3
    $R shot "gif/f$n" >/dev/null
    cur=$(md5 -q "$dir/f$n.png")
    [ "$cur" = "$prev" ] && break
    prev=$cur; i=$((i + 1))
  done
  echo "frame $n: $((i + 1)) shots"
  printf "file 'f%s.png'\nduration %s\n" "$n" "$1" >> "$list"
  n=$((n + 1))
}
frame 1.0
rest=$text
while [ -n "$rest" ]; do
  part=$(printf '%s' "$rest" | cut -c1-"$chunk")
  rest=$(printf '%s' "$rest" | cut -c$((chunk + 1))-)
  $R type "$part"
  frame 0.2
done
printf '%s\n' "${RTD_GIF_AFTER:-}" | tr ';' '\n' | while read -r step; do
  [ -n "$step" ] || continue
  # shellcheck disable=SC2086 # a step is an rtd.sh command and its arguments
  $R $step
  frame 0.8
done
n=$(ls "$dir"/f*.png | grep -vc small)
same=$(cd "$dir" && md5 -q f*[0-9].png | sort | uniq -d | wc -l | tr -d ' ')
echo "$n frames, $same repeated images"
# a repeated image means the window stopped redrawing (it does when it is not in front)
[ "$same" = 0 ] || { echo "typing-gif: frames repeat; retry with RTD_RESTORE=1" >&2; exit 1; }
crop=${RTD_GIF_CROP:+crop=$RTD_GIF_CROP,}
"$FF" -loglevel error -y -f concat -i "$list" -vf \
  "fps=10,tpad=stop_mode=clone:stop_duration=2,${crop}split[a][b];[a]palettegen=stats_mode=diff:reserve_transparent=0[p];[b][p]paletteuse=dither=none:diff_mode=rectangle" \
  "$out"
ls -l "$out"
