#!/bin/sh
# look-inside.sh <dll>   For a new library before it runs for the first time, and for pack.sh. Stops if it could send something, or if espeak-ng is in it, which is under the GPL. Only reads the file.
cd "$(dirname "$0")/.." || exit 1
O=.tools/mingw/bin/llvm-objdump.exe bad=0; [ -s "$1" ] || exit 1
echo "needs: $($O -p "$1" | awk '/DLL Name/{print $3}' | sort -u | tr '\n' ' ')"
$O -p "$1" | awk '/DLL Name/{print tolower($3)}' | grep -E "winhttp|wininet|ws2_32|wsock|urlmon|libcurl|dnsapi|secur32|rpcrt4|webio|iphlpapi|mswsock" && { echo "STOP: it needs a network library"; bad=1; }
grep -a -o -i -E "(winhttp|wininet|ws2_32|urlmon|libcurl|dnsapi|iphlpapi)\.dll|events\.data\.microsoft\.com|vortex[a-z.-]*microsoft|DeveloperTools|OneCollector|aria\.microsoft|InternetOpen[AW]|WSAStartup" "$1" | sort | uniq -c | grep . && { echo "STOP: it names something that sends"; bad=1; }
echo "from ADVAPI32: $($O -p "$1" | awk '/DLL Name/{on=($3=="ADVAPI32.dll")} on&&/^ +[0-9a-f]+ +[A-Za-z]|^ +[0-9]+ +[A-Za-z]/{print $NF}' | sort -u | tr '\n' ' ')"
grep -a -q -i "espeak-ng" "$1" && { echo "STOP: espeak-ng is in it. Take the maker's build without text-to-speech, no-tts"; bad=1; }
[ $bad = 0 ] && echo "nothing found that sends, and no espeak-ng"; exit $bad
