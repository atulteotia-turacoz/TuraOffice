#!/bin/bash
# usage: bash tools/buttons-check.sh <prefix>   Workbook 50: buttons and other form controls as Excel shows them, saved by GridCraft against the original or Excel's own edits (tools/button-edits.ps1)
p=$1; S=workbooks/extra/saved; O=workbooks/extra/originals/50-button-fonts.xlsx; R=results/round6/buttons; mkdir -p $R; N=50-button-fonts.xlsx
L=$O,results/round6/expected/buttons/$N; for r in roundtrip edited structural links3; do L=$L,$S/$p$r/$N; done
powershell -NoProfile -STA -ExecutionPolicy Bypass -File tools/button-look.ps1 -Files $L 2>&1 | tr -d '\r' > $R/all-$p.txt
part(){ awk -v n="-- $1" '$0==n{on=1;next} /^-- /{on=0} on' $R/all-$p.txt; }
for q in "roundtrip $O" "edited $O" "structural results/round6/expected/buttons/$N" "links3 $O"; do set -- $q; echo "== $1: $(part $2 | wc -l) lines expected"; diff <(part $2) <(part $S/$p$1/$N) && echo "the same in Excel"; done
echo "== links2: copied sheet, notes on both (13 controls on the first, 6 on the copy, 2 notes)"; powershell -NoProfile -STA -ExecutionPolicy Bypass -File tools/notes.ps1 -File $S/${p}links2/$N 2>&1 | tr -d '\r' > $R/notes-$p.txt
grep -v ' control ' $R/notes-$p.txt; echo "first: $(grep -c '^Buttons control ' $R/notes-$p.txt), copy: $(grep -c '^Buttons (2) control ' $R/notes-$p.txt)"
python -X utf8 -I tools/vml-ids.py "$S/$p*"
python -X utf8 -I tools/wrapped-compare.py workbooks/extra/originals $S/${p}roundtrip
python -X utf8 -I tools/xml-check.py "$S/$p*" | grep -v 46-links
