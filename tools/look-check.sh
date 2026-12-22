#!/bin/sh
# Look and place of all objects after a retest. usage: look-check.sh <prefix of extra/public sets> <prefix of main sets>
P="python -X utf8 -I"; X=workbooks/extra/saved; E=results/round6/expected
echo "== workbook 48 against Excel's own result"
for r in roundtrip edited structural links links2 links3; do [ -d $X/$1$r ] || { echo "$r: NOT RUN"; continue; }
  echo "-- $r"; $P tools/look-compare.py $E/$r $X/$1$r -v | grep -v "^total: 0"; $P tools/place-compare.py $E/$r $X/$1$r -v; [ $r = links ] || $P tools/order-compare.py $E/$r $X/$1$r -v; done
echo "== unedited files: look"; $P tools/look-compare.py workbooks/public/originals workbooks/public/saved/$1roundtrip -v; $P tools/look-compare.py workbooks/extra/originals $X/$1roundtrip -v
for r in roundtrip everyday-roundtrip; do $P tools/look-compare.py workbooks/originals workbooks/saved/$2$r -v; done
echo "== unedited files: place"; $P tools/place-compare.py workbooks/public/originals workbooks/public/saved/$1roundtrip -v; $P tools/place-compare.py workbooks/extra/originals $X/$1roundtrip -v
for r in roundtrip everyday-roundtrip; do $P tools/place-compare.py workbooks/originals workbooks/saved/$2$r -v; done
echo "== unedited files: order, names, descriptions, flags"; $P tools/order-compare.py workbooks/public/originals workbooks/public/saved/$1roundtrip -v; $P tools/order-compare.py workbooks/extra/originals $X/$1roundtrip -v
for r in roundtrip everyday-roundtrip; do $P tools/order-compare.py workbooks/originals workbooks/saved/$2$r -v; done
