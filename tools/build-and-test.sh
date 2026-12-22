#!/bin/bash
# Release web build and all tests of work/combined. usage: build-and-test.sh <results folder>
R=$(pwd); O=$R/$1; mkdir -p $O; export PATH="/c/Users/Turacozadmin/.cargo/bin:$PATH"
find work/combined/crates work/combined/apps \( -name '*.rs' -o -name '*.ftl' -o -name '*.json' \) -print0 | xargs -0 touch; cp work/combined/Cargo.lock $O/lock.before
(cd work/combined/apps/gridcraft-web; CARGO_HTTP_MULTIPLEXING=false CARGO_BUILD_JOBS=9 CRAFT_FONTS_DIR="$R/craft-fonts" trunk build --release --locked --dist "$R/work/combined/dist/web-fonts" > $O/build.txt 2>&1; echo "build exit $?" >> $O/build.txt) &
cd work/combined; export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0
CARGO_BUILD_JOBS=7 cargo test --locked --no-fail-fast -p gridcraft-model -p gridcraft-core -p gridcraft-formula -p gridcraft-calc -p gridcraft-xlsx -p gridcraft-pdf -p gridcraft-chart -p gridcraft-engine -p gridcraft-functions > $O/tests.txt 2>&1; echo "tests exit $?" >> $O/tests.txt; wait
CARGO_BUILD_JOBS=14 cargo --config "$R/fixes/hayro.toml" test --no-fail-fast -p gridcraft-ui-egui -p gridcraft-cli > $O/tests-ui.txt 2>&1; echo "ui exit $?" >> $O/tests-ui.txt
cp $O/lock.before Cargo.lock
cargo check --locked --target wasm32-unknown-unknown -p gridcraft-web > $O/wasm.txt 2>&1; echo "wasm exit $?" >> $O/wasm.txt; cargo fmt --check > $O/fmt.txt 2>&1; echo "fmt exit $?" >> $O/fmt.txt
tail -qn1 $O/build.txt $O/wasm.txt $O/fmt.txt; cat $O/tests.txt $O/tests-ui.txt | grep '^test result' | awk '{p+=$4;f+=$6;i+=$8}END{print p" passed, "f" failed, "i" ignored"}'; grep -hE '^test .* FAILED|^error' $O/tests.txt $O/tests-ui.txt | sort -u; git write-tree; git status --short | grep -v '^[AMDR] '; ls dist/web-fonts | grep wasm
