#!/bin/sh
# Counts what Cue says to one question in many wordings, on the facts of the meeting where it failed: checks/down/count.sh target/.../cue.exe
# A second argument is another answer prompt. No window, no sound. It puts its facts into data/test, so it takes the turn. An answer that changes between versions shows in the counts.
cd "$(dirname "$0")/../.." || exit 1
exe=${1:?"which cue.exe, inside target/"} prompt=$2
who=${CUE_WHO:-Cue-Tester-1} work=target/down
scripts/turn.sh take "$who" "counting the outage question" | grep -q "still taken" && { echo "NOT RUN: the turn is taken"; exit 1; }
trap 'scripts/turn.sh give "$who" > /dev/null' EXIT
mkdir -p $work data/test && rm -f $work/* && cp checks/down/facts.json data/test/facts.json || exit 1
before="[logo_churn] And on the flip side, what's your churn look like? [cash_on_hand,net_burn] So what's your cash balance right now, and what's your monthly burn looking like? [soc2_audit,data_regions] Okay, next thing how do you handle security any audits or certifications and where does the customer data actually lie?"
for i in 1 2 3 4 5 6 7; do grep '^zzqq' checks/down/asks.txt; done > $work/alone.txt
sed "s/^zzqq | /zzqq | $before >> /" $work/alone.txt > $work/after.txt
for c in alone after; do CUE_DATA=1 CUE_EXE=$exe LIMIT=200 timeout 220 scripts/run.sh ask $work/$c.txt $prompt > $work/out-$c.txt 2>&1 & done
wait
for c in alone after; do
  got=$(grep -E '^ +wanted zzqq, got ' $work/out-$c.txt | sed 's/.*got //')
  n() { echo "$got" | grep -cE "$1"; }
  echo "$c: $(n .) replies of 84. Credit $(n '^[a-z_+]*service_credit'), of those with 10% $(echo "$got" | grep service_credit | grep -c '10%'), with the 50% cap $(echo "$got" | grep service_credit | grep -c '50%'). Last outage and no credit $(echo "$got" | grep last_major_outage | grep -vc service_credit). I'll check $(n '^NONE'). Skipped $(n '^SKIP'). Something else $(echo "$got" | grep -vE 'service_credit|last_major_outage|^NONE|^SKIP' | grep -c .)."
done
grep -h "FAILED\|No key" $work/out-*.txt | head -3
