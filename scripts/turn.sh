#!/bin/sh
# One turn at a time: a build, a check in the real app, or a headless browser. The PC has memory for one of them, and a build beside a check spoils its times.
#   scripts/turn.sh take <who> <what>   waits until it is free, up to nine minutes, then holds it
#   scripts/turn.sh give <who>          frees it, only for the one who holds it
#   scripts/turn.sh show
#   scripts/turn.sh next <who>          the lead lets one go first. It ends when that one takes its turn, or after 20 minutes
# A turn older than 45 minutes counts as forgotten.
cd "$(dirname "$0")/.." || exit 1
turn=target/turn
case "$1" in
  take)
    mkdir -p target
    for i in $(seq 180); do
      first=$(cat "$turn.next" 2>/dev/null)
      [ -n "$(find "$turn.next" -mmin +20 2>/dev/null)" ] && rm -f "$turn.next" && first=
      [ -n "$first" ] && [ "$first" != "$2" ] && { [ $((i % 20)) = 1 ] && echo "$first goes first"; sleep 3; continue; }
      if mkdir "$turn" 2>/dev/null; then rm -f "$turn.next"; echo "$2: $3, since $(date +%T)" > "$turn/who"; cat "$turn/who"; exit 0; fi
      [ "${2:-nobody}" = "$(cut -d: -f1 "$turn/who" 2>/dev/null)" ] && { echo "$2 has it already"; exit 0; }
      [ -n "$(find "$turn" -maxdepth 0 -mmin +45)" ] && rm -f "$turn/who" && rmdir "$turn" 2>/dev/null
      [ $((i % 20)) = 1 ] && echo "waiting for $(cat "$turn/who" 2>/dev/null)"
      sleep 3
    done
    echo "still taken: $(cat "$turn/who" 2>/dev/null)"; exit 1 ;;
  give) [ "$2" = "$(cut -d: -f1 "$turn/who" 2>/dev/null)" ] || { echo "not yours: $(cat "$turn/who" 2>/dev/null || echo free)"; exit 1; }
    rm -f "$turn/who"; rmdir "$turn" && echo free ;;
  next) echo "$2" > "$turn.next"; echo "$2 is next" ;;
  *) cat "$turn/who" 2>/dev/null || echo free ;;
esac
