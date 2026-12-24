#!/bin/bash
# usage: bash tools/links-expected.sh [public]   Excel's own result for workbooks 45 to 47 (links on objects) before and after the same edits; with "public" also for the linked objects of six public workbooks. Results: results/extra/
R=results/extra; O=workbooks/extra/originals; P=workbooks/public/originals
PS(){ powershell -NoProfile -STA -ExecutionPolicy Bypass -File "$@" 2>&1 | tr -d '\r'; }
slot(){ while [ "$(jobs -rp | wc -l)" -ge 4 ]; do wait -n; done; }
for q in baseline: edited:edits-extra structural:edits-extra-structural edges:edits-extra-edges links:edits-extra-links links2:edits-extra-links2 links3:edits-extra-links3; do
  n=${q%%:*}; e=${q##*:}; x=expected-$n; [ $n = baseline ] && x=baseline; a=(); [ -n "$e" ] && a=(-Edits tools/$e.json)
  slot; ( for k in 45 46 47; do PS tools/objects-dump.ps1 -In $O -Out $R/obj-$n -Only "$k-*" "${a[@]}"; done ) &
  slot; ( for k in 45 46 47; do PS tools/excel-dump.ps1 -In $O -Out $R/$x -Only "$k-*" "${a[@]}"; done ) &
done
[ "$1" = public ] && for q in baseline: edited:edits-public structural:edits-public-structural; do n=${q%%:*}; e=${q##*:}; a=(); [ -n "$e" ] && a=(-Edits tools/$e.json)
  slot; ( for k in 22 32 35 36 37 38; do PS tools/objects-dump.ps1 -In $P -Out $R/obj-$n -Only "$k-*" "${a[@]}"; done ) &
done; wait
