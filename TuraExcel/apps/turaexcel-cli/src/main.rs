//! `turaexcel-cli`: headless TuraExcel. Thin wiring over [`turaexcel_cli::run`].

use std::process::ExitCode;

fn main() -> ExitCode {
    // `account.*` and `share.*` commands keep the TuraOffice sign-in in the system keychain, as the
    // app does ("TuraExcel account").
    turaexcel_engine::account::use_keychain();
    let (mut out, mut err) = (std::io::stdout().lock(), std::io::stderr().lock());
    // An exit code is 0 to 2 here; 128 + signal is the shell's, for a process a signal ended.
    ExitCode::from(u8::try_from(turaexcel_cli::run(std::env::args_os().skip(1), &mut out, &mut err)).unwrap_or(1))
}
