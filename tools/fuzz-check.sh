#!/bin/sh
# usage: sh tools/fuzz-check.sh <tag>   waits for the random-edit run, opens every file in Excel, sorts refusals by cause
tag=$1; n=0
until [ -s "workbooks/saved/logs/$tag.json" ]; do sleep 1; n=$((n+1)); [ $n -ge 1500 ] && { echo "NOT COMPLETE: no marker after 25 minutes"; break; }; done
echo "files: $(ls workbooks/saved/$tag-*/*.xlsx | wc -l)"
python -I -c "
import json,sys; d=json.load(open('workbooks/saved/logs/$tag.json',encoding='utf-8')); print('runs',len(d),'failed runs',[(x['name'],x['seed'],x.get('error'),x.get('close')) for x in d if x.get('error') or x.get('close') or not x.get('saved')])
print('edits done',sum(not s[-1] for x in d for s in x.get('steps',[])),'refused edits',sum(bool(s[-1]) for x in d for s in x.get('steps',[])))"
powershell -NoProfile -STA -ExecutionPolicy Bypass -File tools/open-check.ps1 -Root "$(cygpath -w "$PWD/workbooks/saved")" -Folders "$tag-*" | tr -d '\r' > "results/$tag.txt"; grep -v "why:" "results/$tag.txt"
B=$(grep '^REFUSED' "results/$tag.txt" | sed 's/^REFUSED //; s#\\#/#g'); [ -z "$B" ] && exit 0
python -I tools/fuzz-causes.py $B | tee "results/$tag-causes.txt"
python -I tools/fuzz-neutral.py "neutral-$tag" $B; echo "--- same files with the known faults taken out"
powershell -NoProfile -STA -ExecutionPolicy Bypass -File tools/open-check.ps1 -Root "$(cygpath -w "$PWD/workbooks/saved")" -Folders "neutral-$tag"
