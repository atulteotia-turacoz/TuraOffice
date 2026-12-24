#!/bin/sh
# usage: sh tools/check-build.sh <prefix>   e.g. fixed3-
# Checks everything pilot.everything(prefix) saved: main sets, unusual edits, PDFs, random edits. Each part starts when its files are complete.
# At most five Excels run at once (three for the main sets, then the unusual edits; one for the random edits).
p=$1; L=workbooks/saved/logs; fail=0
need(){ n=0; while [ ! -s "$L/$1" ]; do sleep 1; n=$((n+1)); if [ $n -ge 2400 ]; then echo "NOT COMPLETE: $1 missing after 40 minutes"; return 1; fi; done; return 0; }
( if need "${p}fz.json"; then sh tools/fuzz-check.sh "${p}fz"; else echo "RANDOM EDITS NOT CHECKED"; fi ) > "results/${p}random.log" 2>&1 &
( if need "${p}pdf-done.json"; then python -I tools/compare-pdf.py "${p}pdf" "results/${p}pdf-pages"; else echo "PDFS NOT CHECKED"; fi ) > "results/${p}pdf.log" 2>&1 &
if need "${p}main-done.json"; then python -I tools/retest.py "$p" 4 > "results/${p}main.log" 2>&1; else echo "MAIN SETS NOT CHECKED" > "results/${p}main.log"; fi
if need "${p}risky.json"; then python -I tools/risky.py --prefix "$p" > "results/${p}risky.txt" 2>&1; else echo "UNUSUAL EDITS NOT CHECKED" > "results/${p}risky.txt"; fi
wait
echo "== main"; grep -E "PROBLEM|saved files opened|lines|NOT" "results/${p}main.log"
echo "== unusual edits"; echo "open: $(grep -c 'opens=True' "results/${p}risky.txt")"; grep -E "opens=False|NO RESULT|NOT|Error" "results/${p}risky.txt"
echo "== pdf"; cat "results/${p}pdf.log"
echo "== random edits"; cat "results/${p}random.log"
