# Rules for agents in TuraOffice

1. One repository, one branch: `main` at github.com/atulteotia-turacoz/TuraOffice. Commit only
   when asked.
2. Each folder keeps its own rules: read `TuraWord/AGENTS.md`, `TuraPPT/AGENTS.md`,
   `TuraExcel/AGENTS.md` or `accounts/README.md` before changing that folder. Each app is a
   separate Cargo workspace; run its checks from its own folder.
3. App ids are `turaword`, `turappt` and `turaexcel`. Browser versions live at
   `https://turaoffice.turacoz.com/app/<app id>/`.
4. One account server (`accounts/`, binary `turaoffice-server`) and one PostgreSQL database
   (`TuraWord`) serve every app. The apps never talk to the database.
5. Installers and browser versions are offered only to signed-in accounts that may use the app.
6. Keep secrets and personal details out of code, logs and fixtures. The database URL lives only in
   the server's environment file.
7. Keep the original DeckCraft/WordCraft copyright lines in each app's `LICENSE-*` and `NOTICE`.
   Do not add ArtCraft names or logos.
8. Do not present partial work as done; say what is missing.
