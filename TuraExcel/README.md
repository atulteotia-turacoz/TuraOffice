# TuraExcel

A placeholder: TuraExcel, the spreadsheet app of TuraOffice, is not built yet.

What already expects it:

- the account server knows the app id `turaexcel`, so accounts can be given access to it ahead of
  time;
- the landing page shows a TuraExcel card marked "Coming soon", without a link;
- `/app/turaexcel/` is reserved for its browser version.

When work starts, it gets the same shape as `TuraWord/` and `TuraPPT/`: its own Cargo workspace,
`AGENTS.md`, a desktop app, a CLI and a web build.
