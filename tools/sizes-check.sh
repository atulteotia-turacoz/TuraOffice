#!/bin/bash
# usage: bash tools/sizes-check.sh <prefix>   Every edit of workbook 51 as Excel shows it: GridCraft's file against Excel's own (tools/sizes-edits.ps1), then the theme of 52 after each edit
p=$1; S=workbooks/extra/saved; E=results/round7/try/edits; R=results/round7; : > $R/l-$p.txt
for k in open insertCol insertColFirst deleteCol width standard unhideCol hideCol autofitCol text shortText insertRow height autofitRow noLine font narrower copySheet unhideRow undo addLine; do
  e=$E/$k.xlsx; [ $k = undo ] && e=$E/open.xlsx; [ -f $e ] && [ -f $S/${p}one-$k/51-sizes.xlsx ] && echo "$e|$S/${p}one-$k/51-sizes.xlsx" >> $R/l-$p.txt; done
echo "workbooks/extra/originals/52-theme.xlsx|$S/${p}one-open/52-theme.xlsx" >> $R/l-$p.txt
powershell -NoProfile -STA -ExecutionPolicy Bypass -File tools/sizes.ps1 -List $R/l-$p.txt 2>&1 | tr -d '\r' | cut -c1-300
for k in open cell newShape undo colours fonts theme; do echo "52 $k: $(python -X utf8 -I tools/theme-compare.py workbooks/extra/originals $S/${p}one-$k | grep 52-)"; done
