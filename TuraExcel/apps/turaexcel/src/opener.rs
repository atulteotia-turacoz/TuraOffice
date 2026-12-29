//! How a link is handed to the operating system's opener (#2176).
//!
//! The opener is spawned by absolute path where the platform has a fixed one: a bare program name
//! on Windows is searched for in the application's own directory (and the current directory)
//! before System32 and the Windows directory, so an `explorer.exe` planted next to a portable
//! TuraExcel would run with the user's session. The target never becomes an option of the opener,
//! and on Windows the characters Explorer's own command-line parser treats specially are
//! percent-encoded. Pure functions, so the tests run on every OS.

use std::path::PathBuf;

/// Whose opener to use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Mac,
    Windows,
    /// Linux, the BSDs and other freedesktop systems: `xdg-open`.
    Other,
}

impl Os {
    pub fn current() -> Os {
        if cfg!(target_os = "macos") {
            Os::Mac
        } else if cfg!(windows) {
            Os::Windows
        } else {
            Os::Other
        }
    }
}

/// Used when neither `SystemRoot` nor `windir` holds a usable path.
const DEFAULT_WINDOWS_DIR: &str = "C:\\Windows";

/// The Windows directory: `SystemRoot`, else `windir`, else `C:\Windows`. A value is used only
/// when it is a local drive path (`X:\…`) without `..` segments; relative or network values
/// would bring back the search this exists to avoid.
pub fn windows_dir(system_root: Option<&str>, windir: Option<&str>) -> String {
    [system_root, windir]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|d| is_local_drive_path(d))
        .map_or(DEFAULT_WINDOWS_DIR, |d| d.trim_end_matches(['\\', '/']))
        .to_string()
}

/// `X:\…` or `X:/…` (not the drive-relative `X:` or `X:dir`), with no `..` segment and no quote.
fn is_local_drive_path(d: &str) -> bool {
    let mut chars = d.chars();
    let drive = chars.next().is_some_and(|c| c.is_ascii_alphabetic()) && chars.next() == Some(':');
    let rest = chars.as_str();
    let rooted = rest.starts_with(['\\', '/']);
    drive && rooted && !d.contains('"') && !rest.split(['\\', '/']).any(|seg| seg == "..")
}

/// Percent-encodes the characters Explorer's command-line parser (comma-separated switches such
/// as `/select,`), the C runtime's quoting rules and `cmd` treat specially: space, `"`, `,` and
/// `^`. Space, `"` and `^` may not appear unencoded in a URL, so encoding them leaves the address
/// unchanged. A comma may, and RFC 3986 does not treat `%2C` as equivalent to it (a `mailto:`
/// recipient list is comma-separated); it is encoded anyway because Explorer's parser separates
/// switches at commas, and a handler that percent-decodes the address sees the comma again.
pub fn escape_for_explorer(target: &str) -> String {
    let mut out = String::with_capacity(target.len());
    for c in target.chars() {
        match c {
            ' ' => out.push_str("%20"),
            '"' => out.push_str("%22"),
            ',' => out.push_str("%2C"),
            '^' => out.push_str("%5E"),
            _ => out.push(c),
        }
    }
    out
}

/// The program and its single argument that open `target` (already accepted by
/// `links::classify`) on `os`. `None` when the target could be read as an option: it starts with
/// `-` or `/`, or is empty. `xdg-open` takes no `--`, so refusing is the only safe answer.
pub fn opener_command(os: Os, target: &str, system_root: Option<&str>, windir: Option<&str>) -> Option<(PathBuf, String)> {
    if target.is_empty() || target.starts_with(['-', '/']) {
        return None;
    }
    Some(match os {
        Os::Mac => (PathBuf::from("/usr/bin/open"), target.to_string()),
        Os::Windows => {
            let exe = format!("{}\\explorer.exe", windows_dir(system_root, windir));
            (PathBuf::from(exe), escape_for_explorer(target))
        }
        // Found on PATH: its location differs between distributions and the BSDs.
        Os::Other => (PathBuf::from("xdg-open"), target.to_string()),
    })
}

/// The program and its arguments that open the file at `path` (a file TuraExcel wrote, by
/// absolute path) with its default app, or show it selected in its folder (`in_folder`). On
/// Windows the arguments are written raw (`Command::raw_arg`), quoted for Explorer: a path holds
/// no `"` there. `None` for a path that isn't absolute, could be read as an option, or (Windows)
/// holds a quote.
pub fn file_command(os: Os, path: &str, in_folder: bool, system_root: Option<&str>, windir: Option<&str>) -> Option<(PathBuf, Vec<String>)> {
    if path.is_empty() || path.starts_with('-') || path.contains('\n') {
        return None;
    }
    match os {
        Os::Mac => {
            if !path.starts_with('/') {
                return None;
            }
            let mut args = if in_folder { vec!["-R".to_string()] } else { Vec::new() };
            args.push(path.to_string());
            Some((PathBuf::from("/usr/bin/open"), args))
        }
        Os::Windows => {
            if !is_local_drive_path(path) && !path.starts_with("\\\\") {
                return None;
            }
            if path.contains('"') {
                return None;
            }
            let exe = PathBuf::from(format!("{}\\explorer.exe", windows_dir(system_root, windir)));
            let arg = if in_folder { format!("/select,\"{path}\"") } else { format!("\"{path}\"") };
            Some((exe, vec![arg]))
        }
        Os::Other => {
            if !path.starts_with('/') {
                return None;
            }
            // `xdg-open` has no way to select a file: its folder opens.
            let target = if in_folder { std::path::Path::new(path).parent().map(|p| p.to_string_lossy().into_owned())? } else { path.to_string() };
            Some((PathBuf::from("xdg-open"), vec![target]))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exported_files_open_or_show_in_their_folder_by_absolute_path_only() {
        let mac = file_command(Os::Mac, "/Users/a/Book1.pdf", true, None, None).unwrap_or_default();
        assert_eq!(mac, (PathBuf::from("/usr/bin/open"), vec!["-R".to_string(), "/Users/a/Book1.pdf".to_string()]));
        let open = file_command(Os::Mac, "/Users/a/Book1.pdf", false, None, None).unwrap_or_default();
        assert_eq!(open.1, vec!["/Users/a/Book1.pdf".to_string()]);
        let win = file_command(Os::Windows, "C:\\Users\\a b\\x,y.pdf", true, Some("C:\\Windows"), None).unwrap_or_default();
        assert_eq!(win, (PathBuf::from("C:\\Windows\\explorer.exe"), vec!["/select,\"C:\\Users\\a b\\x,y.pdf\"".to_string()]));
        let linux = file_command(Os::Other, "/home/a/out.csv", true, None, None).unwrap_or_default();
        assert_eq!(linux.1, vec!["/home/a".to_string()]);
        for bad in ["", "-x.pdf", "relative.pdf", "C:relative.pdf"] {
            assert!(file_command(Os::Mac, bad, false, None, None).is_none(), "{bad:?}");
            assert!(file_command(Os::Windows, bad, false, None, None).is_none(), "{bad:?}");
            assert!(file_command(Os::Other, bad, false, None, None).is_none(), "{bad:?}");
        }
    }

    #[test]
    fn windows_opener_is_explorer_in_the_windows_directory() {
        let (exe, arg) = opener_command(Os::Windows, "https://a.example/x", Some("C:\\Windows"), None).unwrap_or_default();
        assert_eq!(exe, PathBuf::from("C:\\Windows\\explorer.exe"));
        assert_eq!(arg, "https://a.example/x");
        // Never a bare name, whatever the environment says.
        for (root, windir) in [(None, None), (Some(""), Some("")), (Some("Windows"), None), (Some(".\\"), Some("explorer"))] {
            let (exe, _) = opener_command(Os::Windows, "https://a.example", root, windir).unwrap_or_default();
            assert_eq!(exe, PathBuf::from("C:\\Windows\\explorer.exe"), "{root:?} {windir:?}");
        }
    }

    #[test]
    fn windows_dir_prefers_system_root_then_windir_then_default() {
        assert_eq!(windows_dir(Some("D:\\WINNT\\"), Some("E:\\Win")), "D:\\WINNT");
        assert_eq!(windows_dir(None, Some("E:\\Win")), "E:\\Win");
        assert_eq!(windows_dir(Some("relative\\dir"), Some("e:/win/")), "e:/win");
        assert_eq!(windows_dir(None, None), "C:\\Windows");
        assert_eq!(windows_dir(Some("D:\\"), None), "D:");
        for bad in ["\\\\host\\share", "//host/share", "C:", "C:Windows", "C:\\Windows\\..\\Users\\x", "C:\\\"x", "", "  ", "1:\\x"] {
            assert_eq!(windows_dir(Some(bad), None), "C:\\Windows", "{bad:?}");
        }
    }

    #[test]
    fn explorer_switch_characters_are_percent_encoded() {
        let (_, arg) = opener_command(Os::Windows, "https://x/,/select,C:\\Windows\\a b\"^", None, None).unwrap_or_default();
        assert_eq!(arg, "https://x/%2C/select%2CC:\\Windows\\a%20b%22%5E");
        assert!(!arg.contains([' ', '"', ',', '^']));
        assert_eq!(escape_for_explorer("mailto:a@b.example?subject=Hi there"), "mailto:a@b.example?subject=Hi%20there");
        // Other platforms get the address as it is.
        let (_, arg) = opener_command(Os::Other, "https://x/a,b", None, None).unwrap_or_default();
        assert_eq!(arg, "https://x/a,b");
    }

    #[test]
    fn mac_and_freedesktop_openers() {
        let (exe, arg) = opener_command(Os::Mac, "https://a.example", None, None).unwrap_or_default();
        assert_eq!((exe, arg.as_str()), (PathBuf::from("/usr/bin/open"), "https://a.example"));
        let (exe, _) = opener_command(Os::Other, "mailto:a@b.example", None, None).unwrap_or_default();
        assert_eq!(exe, PathBuf::from("xdg-open"));
    }

    #[test]
    fn a_target_never_becomes_an_option() {
        for os in [Os::Mac, Os::Windows, Os::Other] {
            for bad in ["-a", "--help", "-e calc", "/select,C:\\x", "/root,C:\\", ""] {
                assert_eq!(opener_command(os, bad, None, None), None, "{os:?} {bad:?}");
            }
        }
    }
}
