#!/bin/bash
# usage: bash tools/extra-check.sh <prefix>   Checks what GridCraft saved from the four extra workbooks (host/server.py --extra) against Excel. Results: results/extra/
p=$1; R=results/extra; S=workbooks/extra/saved; O=workbooks/extra/originals
PS(){ powershell -NoProfile -STA -ExecutionPolicy Bypass -File "$@" 2>&1 | tr -d '\r'; }
slot(){ while [ "$(jobs -rp | wc -l)" -ge 5 ]; do wait -n; done; }   # at most five Excels
for r in roundtrip edited structural edges values values2 values3 unhide; do
  slot; PS tools/objects-dump.ps1 -In $S/$p$r -Out $R/obj-actual-$p$r &
  slot; PS tools/excel-dump.ps1 -In $S/$p$r -Out $R/actual-$p$r &
done; wait
for q in roundtrip:baseline edited:edited structural:structural edges:edges values:values values2:values2 values3:values3 unhide:unhide; do r=${q%%:*}; e=${q##*:}; x=$e; [ $e = baseline ] || x=expected-$e
  echo "== $r"; python -I tools/objects-compare.py $R/obj-$e $R/obj-actual-$p$r 4
  python -I tools/compare.py $R/$x $R/actual-$p$r $S/$p$r $R/diff-$p$r.json $O > $R/diff-$p$r.txt 2>&1; cut -c1-330 $R/diff-$p$r.txt
done
