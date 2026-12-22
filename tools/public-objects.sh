#!/bin/bash
# usage: bash tools/public-objects.sh <prefix>   Compares controls, groups, chart labels and chart sheets of the three public workbooks that showed the faults with Excel's own result.
p=$1; R=results/extra
D(){ powershell -NoProfile -STA -ExecutionPolicy Bypass -File tools/objects-dump.ps1 -In workbooks/public/saved/$p$1 -Out $R/obj-public-$p$1 -Only "$2-*" | tr -d '\r'; }
for r in roundtrip edited structural; do ( for n in 25 32 38; do D $r $n; done ) & done; wait
for q in roundtrip:baseline edited:edited structural:structural; do r=${q%%:*}; e=${q##*:}; echo "== $r"; for n in 25- 32- 38-; do ls $R/obj-$e | grep -q "^$n" && python -X utf8 -I tools/objects-compare.py $R/obj-$e $R/obj-public-$p$r $n; done; done
