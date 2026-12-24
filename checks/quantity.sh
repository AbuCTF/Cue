#!/bin/sh
# Questions with a quantity in them, against price lists: does Cue name the right step? checks/quantity.sh target/.../cue.exe [times]
# Questions: checks/questions/<set>.json, {company: [{q, all, not, none, before}]}; see quantity.ts. Each company is read once into
# <set>-<company>.facts.json next to it and kept, so two versions answer from the same facts. No window, no sound. Takes the turn.
cd "$(dirname "$0")/.." || exit 1
exe=${1:?"which cue.exe, inside target/"} times=${2:-1} set=${SET:-veldra.qty} who=${CUE_WHO:-Cue-Tester-1}
scripts/turn.sh take "$who" "quantity questions" | grep -q "still taken" && { echo "NOT RUN: the turn is taken"; exit 1; }
trap 'scripts/turn.sh give "$who" > /dev/null' EXIT
DEEPINFRA_API_KEY=$(MSYS_NO_PATHCONV=1 wsl.exe -- sh -c 'cat ~/.secrets/deepinfra.env' | tr -d '\r' | sed -n 's/^\(export \)\{0,1\}[A-Za-z_]*=//p' | tail -1 | tr -d "\"'")
[ -n "$DEEPINFRA_API_KEY" ] || { echo "No key found" >&2; exit 1; }
export DEEPINFRA_API_KEY CUE_DATA=1
work=target/quantity; mkdir -p $work data/test
for co in $(bun checks/quantity.ts $set companies); do
  facts=checks/questions/$set-$co.facts.json
  if [ ! -f $facts ]; then
    case $co in veldra) docs="checks/questions/veldra/veldra-company-pack.pdf checks/questions/veldra/veldra-sales-answers.docx" ;; *) docs=checks/questions/$co.md; [ -f checks/questions/$set-$co.md ] && docs=checks/questions/$set-$co.md ;; esac
    rm -f data/test/facts.json data/test/both.json data/test/uncompared
    timeout -s KILL 150 "$exe" facts $docs > $work/$co-facts.log 2>&1 && cp data/test/facts.json $facts || { echo "NOT RUN: $co couldn't be read"; tail -3 $work/$co-facts.log; continue; }
    echo "$co read: $(grep -c '"says"' $facts) facts"
  fi
  cp $facts data/test/facts.json
  bun checks/quantity.ts $set asks $co > $work/$co.txt || continue
  i=0; while [ $i -lt $times ]; do i=$((i+1)); timeout -s KILL 200 "$exe" ask $work/$co.txt > $work/$co-$i.out 2>&1; done
done
rm -f data/test/facts.json data/test/both.json data/test/uncompared
bun checks/quantity.ts $set judge $times
