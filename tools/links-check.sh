#!/bin/bash
# usage: bash tools/links-check.sh <prefix>   Workbooks 45 to 47: opens what GridCraft saved in Excel and compares objects, links and values with Excel's own result (tools/links-expected.sh). Results: results/extra/
p=$1; R=results/extra; S=workbooks/extra/saved; O=workbooks/extra/originals
PS(){ powershell -NoProfile -STA -ExecutionPolicy Bypass -File "$@" 2>&1 | tr -d '\r'; }
slot(){ while [ "$(jobs -rp | wc -l)" -ge 4 ]; do wait -n; done; }
for r in roundtrip edited structural edges links links2 links3; do
  slot; ( for k in 45 46 47; do PS tools/objects-dump.ps1 -In $S/$p$r -Out $R/obj-actual-$p$r -Only "$k-*"; done ) &
  slot; ( for k in 45 46 47; do PS tools/excel-dump.ps1 -In $S/$p$r -Out $R/actual-$p$r -Only "$k-*"; done ) &
done; wait
for q in roundtrip:baseline edited:edited structural:structural edges:edges links:links links2:links2 links3:links3; do r=${q%%:*}; e=${q##*:}; x=$e; [ $e = baseline ] || x=expected-$e
  echo "== $r"; for k in 45 46 47; do ls $S/$p$r | grep -q "^$k" && python -X utf8 -I tools/objects-compare.py $R/obj-$e $R/obj-actual-$p$r $k; done
  python -I tools/compare.py $R/$x $R/actual-$p$r $S/$p$r $R/diff-links-$p$r.json $O 2>&1 | cut -c1-330
done
