# Turacoz Sheets Pilot

Can GridCraft (an open-source Rust spreadsheet with a web editor, MIT OR Apache-2.0) replace desktop Excel for everyday Turacoz work?

- `PILOT-LOG.md`: what was tested, each round of fixes and the results.
- `spec/observed-behaviour.md`: every fault found (B1 to B36) and what Excel does instead.
- `fixes/`: the GridCraft fixes as patches against upstream `79186cdf`; `combined-all-8.patch` holds all of them.
- `tools/`, `host/`: the test scripts and the test pages that drive GridCraft and Excel.
- `app/`: the test app for colleagues (GridCraft round 8 build in a small page).
- `workbooks/`: the self-made test workbooks (`originals`, `extra/originals`) and the files Excel saved after the same edits (`expected*`).

Not in this repo: the GridCraft source and build folders, the test results, and the public workbooks downloaded from the internet.
