//! The server's command line for administrators: make the first superadmin, roles, app access,
//! invite codes, disable or delete accounts and reset passwords, straight in the database (`turaoffice-server
//! [--config FILE] COMMAND ...`; [`crate::config::USAGE`] lists the commands).
//!
//! Passwords come from standard input (without echo on a terminal), never from the command line,
//! where other users of the machine could see them. An invite code is printed once, when it is
//! made; only its hash is kept.

use std::io::Write;
use std::time::Duration;

use crate::store::{
    Account, Invite, NewInvite, NewUser, Role, Store, StoreError, Template, TemplateSettings, TemplateVisibility, all_apps, normalize_apps,
};
use crate::templates::{Library, RawFields, email_list};
use crate::{MAX_INVITE_DAYS, crypto, invite_settings, validate};

/// What some commands need from the server's settings: the secret that seals the Canva client
/// secret, and whether the environment sets Canva's credentials (which then win).
#[derive(Clone, Copy, Debug, Default)]
pub struct Server<'a> {
    pub secret: Option<&'a crate::assist::secret::SecretKey>,
    pub canva_env: bool,
}

/// Asks for a password; the argument is what the password is for. `confirm` asks twice on a
/// terminal.
pub type AskPassword<'a> = dyn FnMut(&str, bool) -> Result<String, String> + 'a;

fn store_error(e: StoreError) -> String {
    match e {
        StoreError::Taken => "An account with this email already exists.".into(),
        StoreError::BadInvite => "The invite can't be used.".into(),
        StoreError::LastSuperadmin => "Refused: the server needs at least one superadmin who can sign in.".into(),
        StoreError::Unavailable(why) => format!("database: {why}"),
    }
}

/// The value after `--name` among `args`.
fn flag<'a>(args: &'a [String], name: &str) -> Result<Option<&'a str>, String> {
    match args.iter().position(|a| a == name) {
        Some(i) => args.get(i + 1).map(|v| Some(v.as_str())).ok_or_else(|| format!("{name} needs a value")),
        None => Ok(None),
    }
}

/// Refuses an argument this command doesn't take (a typo shouldn't be ignored).
fn only(args: &[String], flags: &[&str], positional: usize) -> Result<(), String> {
    let mut seen = 0;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if flags.contains(&a.as_str()) {
            it.next();
        } else if a.starts_with("--") {
            return Err(format!("unknown option `{a}`"));
        } else {
            seen += 1;
            if seen > positional {
                return Err(format!("unexpected argument `{a}`"));
            }
        }
    }
    Ok(())
}

fn positional(args: &[String], flags: &[&str]) -> Option<String> {
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if flags.contains(&a.as_str()) {
            it.next();
        } else if !a.starts_with("--") {
            return Some(a.clone());
        }
    }
    None
}

fn email_flag(args: &[String]) -> Result<String, String> {
    let e = flag(args, "--email")?.ok_or("--email is required")?;
    validate::email(e).map_err(str::to_string)
}

/// Reads `7d`, `12h` or a number of days; `never` or `0` is no expiry.
pub fn parse_expiry(s: &str) -> Result<Option<Duration>, String> {
    let s = s.trim().to_ascii_lowercase();
    if s == "never" || s == "0" {
        return Ok(None);
    }
    let (n, unit) = match s.strip_suffix('d') {
        Some(n) => (n, 24 * 60 * 60),
        None => match s.strip_suffix('h') {
            Some(n) => (n, 60 * 60),
            None => (s.as_str(), 24 * 60 * 60),
        },
    };
    let n: u64 = n.parse().map_err(|_| format!("`{s}` is not a time like 7d or 12h"))?;
    let secs = n.saturating_mul(unit);
    if secs == 0 || secs > u64::from(MAX_INVITE_DAYS) * 24 * 60 * 60 {
        return Err("An invite lasts from 1 hour to 365 days.".into());
    }
    Ok(Some(Duration::from_secs(secs)))
}

/// A time as `2026-12-12 09:30 UTC`.
pub fn when(secs: i64) -> String {
    chrono::DateTime::from_timestamp(secs, 0).map_or_else(|| secs.to_string(), |d| d.format("%Y-%m-%d %H:%M UTC").to_string())
}

fn invite_line(i: &Invite) -> String {
    format!(
        "{:>6}  {:<7}  {:>9}  {:<20}  {}",
        i.id,
        i.status(),
        format!("{}/{}", i.uses, i.max_uses),
        i.expires_at.map_or_else(|| "never".to_string(), when),
        i.label
    )
}

fn account_line(a: &Account) -> String {
    format!(
        "{:>6}  {:<10}  {:<8}  {:<17}  {:<20}  {} ({})",
        a.user.id,
        a.user.role.name(),
        if a.disabled { "disabled" } else { "active" },
        a.user.usable_apps().join(","),
        when(a.created_at),
        a.user.email,
        a.user.display_name
    )
}

/// Reads `turaword,turappt,turaexcel` (or `none`).
fn apps_flag(list: &str) -> Result<Vec<String>, String> {
    if list.trim().eq_ignore_ascii_case("none") {
        return Ok(Vec::new());
    }
    normalize_apps(&list.split(',').collect::<Vec<_>>())
}

async fn account_by_email<S: Store>(store: &S, args: &[String]) -> Result<Account, String> {
    let email = email_flag(args)?;
    store.find_account(&email).await.map_err(store_error)?.ok_or_else(|| format!("There is no account with the email {email}."))
}

fn hash(password: &str) -> Result<String, String> {
    validate::password(password).map_err(str::to_string)?;
    crypto::hash_password(password)
}

fn out_err(e: std::io::Error) -> String {
    format!("can't write the output: {e}")
}

/// The commands about accounts' roles, app access and deletion; `None` for any other command.
async fn roles_and_access<S: Store>(
    store: &S,
    group: &str,
    action: &str,
    rest: &[String],
    ask: &mut AskPassword<'_>,
    out: &mut dyn Write,
) -> Option<Result<(), String>> {
    let done = async {
        match (group, action) {
            ("superadmin", "create") | ("admin", "create") => {
                only(rest, &["--email", "--name"], 0)?;
                let role = if group == "superadmin" { Role::Superadmin } else { Role::Admin };
                let email = email_flag(rest)?;
                let name = match flag(rest, "--name")? {
                    Some(n) => validate::display_name(n).map_err(str::to_string)?,
                    None => email.split('@').next().unwrap_or("Administrator").to_string(),
                };
                if store.find_account(&email).await.map_err(store_error)?.is_some() {
                    return Err(format!("An account with the email {email} already exists: use `{group} grant --email {email}`."));
                }
                let password = ask(&format!("Password for {email}: "), true)?;
                let h = hash(&password)?;
                let new = NewUser { email, display_name: name, password_hash: h, invite: None, role, apps: all_apps() };
                let u = store.create_user(new).await.map_err(store_error)?;
                writeln!(
                    out,
                    "Created {} {} (account {}). Sign in to TuraWord, TuraPPT, TuraExcel or the website with this email.",
                    role.label().to_lowercase(),
                    u.email,
                    u.id
                )
                .map_err(out_err)
            }
            ("superadmin", "grant") | ("admin", "grant") | ("admin", "revoke") => {
                only(rest, &["--email"], 0)?;
                let a = account_by_email(store, rest).await?;
                let role = match (group, action) {
                    ("superadmin", _) => Role::Superadmin,
                    (_, "grant") => Role::Admin,
                    _ => Role::User,
                };
                store.set_role(a.user.id, role).await.map_err(store_error)?;
                writeln!(out, "{} is now {}.", a.user.email, role.label().to_lowercase()).map_err(out_err)
            }
            ("user", "role") => {
                only(rest, &["--email", "--role"], 0)?;
                let a = account_by_email(store, rest).await?;
                let r = flag(rest, "--role")?.ok_or("--role is required (user, admin or superadmin)")?;
                let role = Role::parse(r).ok_or_else(|| format!("`{r}` is not a role: use user, admin or superadmin"))?;
                store.set_role(a.user.id, role).await.map_err(store_error)?;
                writeln!(out, "{} is now {}.", a.user.email, role.label().to_lowercase()).map_err(out_err)
            }
            ("user", "apps") => {
                only(rest, &["--email", "--apps"], 0)?;
                let a = account_by_email(store, rest).await?;
                let apps = apps_flag(flag(rest, "--apps")?.ok_or("--apps is required (turaword,turappt,turaexcel or none)")?)?;
                store.set_apps(a.user.id, &apps).await.map_err(store_error)?;
                let list =
                    if apps.is_empty() { "no app".to_string() } else { apps.iter().map(|a| crate::app_name(a)).collect::<Vec<_>>().join(", ") };
                writeln!(out, "{} may use {list}.", a.user.email).map_err(out_err)
            }
            ("user", "assist") => {
                only(rest, &["--email", "--enabled"], 0)?;
                let a = account_by_email(store, rest).await?;
                let enabled = match flag(rest, "--enabled")? {
                    Some("yes") => true,
                    Some("no") => false,
                    _ => return Err("--enabled is required: yes or no".to_string()),
                };
                store.set_assist_disabled(a.user.id, !enabled).await.map_err(store_error)?;
                if !enabled {
                    store.revoke_grants_of(a.user.id).await.map_err(store_error)?;
                }
                writeln!(out, "The AI assistant is {} for {}.", if enabled { "on" } else { "off" }, a.user.email).map_err(out_err)
            }
            ("user", "canva") => {
                only(rest, &["--email", "--enabled"], 0)?;
                let a = account_by_email(store, rest).await?;
                let enabled = match flag(rest, "--enabled")? {
                    Some("yes") => true,
                    Some("no") => false,
                    _ => return Err("--enabled is required: yes or no".to_string()),
                };
                store.set_canva_disabled(a.user.id, !enabled).await.map_err(store_error)?;
                writeln!(out, "Canva is {} for {}.", if enabled { "on" } else { "off" }, a.user.email).map_err(out_err)
            }
            ("user", "delete") => {
                only(rest, &["--email"], 0)?;
                let a = account_by_email(store, rest).await?;
                store.delete_user(a.user.id).await.map_err(store_error)?;
                writeln!(out, "{} is deleted.", a.user.email).map_err(out_err)
            }
            _ => Err(String::new()),
        }
    };
    match (group, action) {
        ("superadmin" | "admin", "create" | "grant") | ("admin", "revoke") | ("user", "role" | "apps" | "assist" | "canva" | "delete") => {
            Some(done.await)
        }
        _ => None,
    }
}

/// Runs the command `args` (`["invite", "create", ...]`) against `store`, writing what it did to
/// `out`. `Err` is the message to print. The template commands that store files need
/// [`run_with`].
pub async fn run<S: Store>(store: &S, args: &[String], ask: &mut AskPassword<'_>, out: &mut dyn Write) -> Result<(), String> {
    run_with(store, None, Server::default(), args, ask, out).await
}

/// [`run`] with the template library's files, for `template add`, `replace` and `delete`.
pub async fn run_with<S: Store>(
    store: &S,
    library: Option<&Library<'_, S>>,
    server: Server<'_>,
    args: &[String],
    ask: &mut AskPassword<'_>,
    out: &mut dyn Write,
) -> Result<(), String> {
    if let [first, rest @ ..] = args
        && first == "template"
    {
        return template(store, library, rest, out).await;
    }
    if let [first, rest @ ..] = args
        && first == "assist"
    {
        return assist(store, rest, out).await;
    }
    if let [first, rest @ ..] = args
        && first == "canva"
    {
        if let [sub, rest @ ..] = rest
            && sub == "credentials"
        {
            return canva_credentials(store, server, rest, ask, out).await;
        }
        return canva(store, rest, out).await;
    }
    if let [first, rest @ ..] = args
        && first == "settings"
    {
        return settings(store, rest, out).await;
    }
    let (group, action, rest) = match args {
        [g, a, rest @ ..] => (g.as_str(), a.as_str(), rest),
        _ => return Err(format!("expected a command\n\n{}", crate::config::USAGE)),
    };
    if let Some(done) = roles_and_access(store, group, action, rest, ask, out).await {
        return done;
    }
    match (group, action) {
        ("invite", "create") => {
            only(rest, &["--uses", "--expires", "--label", "--apps"], 0)?;
            let uses = match flag(rest, "--uses")? {
                Some(u) => Some(u.parse::<i32>().map_err(|_| format!("`{u}` is not a number of uses"))?),
                None => None,
            };
            let (max_uses, _, label) = invite_settings(uses, None, flag(rest, "--label")?).map_err(str::to_string)?;
            let expires_in = match flag(rest, "--expires")? {
                Some(e) => parse_expiry(e)?,
                None => None,
            };
            let apps = match flag(rest, "--apps")? {
                Some(list) => apps_flag(list)?,
                None => all_apps(),
            };
            if apps.is_empty() {
                return Err("An invite needs at least one app.".into());
            }
            let (code, code_hash) = crypto::new_invite_code()?;
            let i = store.create_invite(NewInvite { code_hash, label, created_by: None, expires_in, max_uses, apps }).await.map_err(store_error)?;
            writeln!(out, "{code}").map_err(out_err)?;
            writeln!(
                out,
                "Invite {}: {} use{}, expires {}. This code is shown only now: send it to the person you invite.",
                i.id,
                i.max_uses,
                if i.max_uses == 1 { "" } else { "s" },
                i.expires_at.map_or_else(|| "never".to_string(), when)
            )
            .map_err(out_err)
        }
        ("invite", "list") => {
            only(rest, &[], 0)?;
            let list = store.list_invites().await.map_err(store_error)?;
            writeln!(out, "{:>6}  {:<7}  {:>9}  {:<20}  LABEL", "ID", "STATUS", "USES", "EXPIRES").map_err(out_err)?;
            for i in &list {
                writeln!(out, "{}", invite_line(i)).map_err(out_err)?;
            }
            Ok(())
        }
        ("invite", "revoke") => {
            only(rest, &[], 1)?;
            let id = positional(rest, &[]).ok_or("invite revoke needs the invite's ID (see invite list)")?;
            let id: i64 = id.parse().map_err(|_| format!("`{id}` is not an invite ID"))?;
            match store.revoke_invite(id).await.map_err(store_error)? {
                Some(i) => writeln!(out, "Invite {} is revoked.", i.id).map_err(out_err),
                None => Err(format!("There is no invite {id}.")),
            }
        }
        ("user", "list") => {
            only(rest, &[], 0)?;
            let list = store.list_accounts().await.map_err(store_error)?;
            writeln!(out, "{:>6}  {:<10}  {:<8}  {:<17}  {:<20}  EMAIL (NAME)", "ID", "ROLE", "STATUS", "APPS", "CREATED").map_err(out_err)?;
            for a in &list {
                writeln!(out, "{}", account_line(a)).map_err(out_err)?;
            }
            Ok(())
        }
        ("user", "disable") | ("user", "enable") => {
            only(rest, &["--email"], 0)?;
            let a = account_by_email(store, rest).await?;
            let disable = action == "disable";
            store.set_disabled(a.user.id, disable).await.map_err(store_error)?;
            let what = if disable { "is disabled and signed out everywhere" } else { "is enabled" };
            writeln!(out, "{} {what}.", a.user.email).map_err(out_err)
        }
        ("user", "reset-password") => {
            only(rest, &["--email"], 0)?;
            let a = account_by_email(store, rest).await?;
            let password = ask(&format!("New password for {}: ", a.user.email), true)?;
            let h = hash(&password)?;
            store.set_password(a.user.id, &h, None).await.map_err(store_error)?;
            writeln!(out, "The password of {} is changed and its sessions are ended.", a.user.email).map_err(out_err)
        }
        _ => Err(format!("unknown command `{group} {action}`\n\n{}", crate::config::USAGE)),
    }
}

/// `assist [--enabled yes|no] [--modes chatgpt_signin,api_key,claude_connector,claude_desktop|none]`: shows the organisation-wide AI
/// assistant switch, or changes it (a flag left out keeps its setting).
async fn assist<S: Store>(store: &S, rest: &[String], out: &mut dyn Write) -> Result<(), String> {
    only(rest, &["--enabled", "--modes"], 0)?;
    let mut org = store.assist_org().await.map_err(store_error)?;
    let enabled = flag(rest, "--enabled")?;
    let modes = flag(rest, "--modes")?;
    match enabled {
        Some("yes") => org.enabled = true,
        Some("no") => org.enabled = false,
        Some(other) => return Err(format!("--enabled must be yes or no, not `{other}`")),
        None => {}
    }
    if let Some(list) = modes {
        crate::assist::set_modes(&mut org, &[list])?;
    }
    if enabled.is_some() || modes.is_some() {
        store.set_assist_org(org, None).await.map_err(store_error)?;
    }
    let allowed: Vec<&str> = crate::assist::MODES.iter().map(|(m, _)| *m).filter(|m| crate::assist::org_allows(&org, m)).collect();
    writeln!(
        out,
        "The AI assistant is {} for everyone; allowed modes: {}.",
        if org.enabled { "on" } else { "off" },
        if allowed.is_empty() { "none".to_string() } else { allowed.join(",") }
    )
    .map_err(out_err)
}

/// `canva [--enabled yes|no]`: shows the organisation-wide Canva switch, or changes it.
async fn canva<S: Store>(store: &S, rest: &[String], out: &mut dyn Write) -> Result<(), String> {
    only(rest, &["--enabled"], 0)?;
    let mut org = store.canva_org().await.map_err(store_error)?;
    match flag(rest, "--enabled")? {
        Some("yes") => org.enabled = true,
        Some("no") => org.enabled = false,
        Some(other) => return Err(format!("--enabled must be yes or no, not `{other}`")),
        None => {}
    }
    if flag(rest, "--enabled")?.is_some() {
        store.set_canva_org(org, None).await.map_err(store_error)?;
    }
    writeln!(out, "Canva is {} for everyone.", if org.enabled { "on" } else { "off" }).map_err(out_err)
}

/// `canva credentials [--client-id ID | --clear]`: shows whether Canva's credentials are saved, saves
/// them (the client secret read from standard input or asked for without echo, never taken from the
/// command line), or removes them. People's Canva connections are kept either way.
async fn canva_credentials<S: Store>(
    store: &S,
    server: Server<'_>,
    rest: &[String],
    ask: &mut AskPassword<'_>,
    out: &mut dyn Write,
) -> Result<(), String> {
    if rest.iter().any(|a| a == "--client-secret" || a.starts_with("--client-secret=")) {
        return Err(
            "The client secret is never taken from the command line: leave --client-secret out and type it when asked, or pipe it on standard input."
                .into(),
        );
    }
    let clear = rest.iter().any(|a| a == "--clear");
    let rest: Vec<String> = rest.iter().filter(|a| *a != "--clear").cloned().collect();
    only(&rest, &["--client-id"], 0)?;
    let id = flag(&rest, "--client-id")?;
    if clear && id.is_some() {
        return Err("Use either --client-id or --clear.".into());
    }
    if clear {
        store.set_canva_credentials(None, None).await.map_err(store_error)?;
        writeln!(out, "The saved Canva credentials are removed.").map_err(out_err)?;
    } else if let Some(id) = id {
        let id = id.trim();
        let typed = ask(&format!("Canva client secret for {id}: "), false)?;
        let sealed = crate::canva::seal_credentials(server.secret, id, typed.trim())?;
        store.set_canva_credentials(Some((id, &sealed)), None).await.map_err(store_error)?;
        writeln!(out, "The Canva credentials are saved (client ID {id}; the secret is stored encrypted).").map_err(out_err)?;
    } else {
        match store.canva_credentials().await.map_err(store_error)? {
            Some(c) => writeln!(
                out,
                "Saved Canva credentials: client ID {}, client secret set on {}{}.",
                c.client_id,
                when(c.set_at),
                c.set_by.map(|b| format!(" by {b}")).unwrap_or_default()
            )
            .map_err(out_err)?,
            None => writeln!(out, "No Canva credentials are saved.").map_err(out_err)?,
        }
    }
    if server.canva_env {
        writeln!(
            out,
            "Note: TURAOFFICE_CANVA_CLIENT_ID and TURAOFFICE_CANVA_CLIENT_SECRET are set in the server's environment and win over saved credentials."
        )
        .map_err(out_err)?;
    }
    Ok(())
}

/// `settings [--anyone-links yes|no] [--online-resources yes|no]`: shows the organisation-wide
/// sharing and online resources settings, or changes them (a flag left out keeps its setting).
async fn settings<S: Store>(store: &S, rest: &[String], out: &mut dyn Write) -> Result<(), String> {
    only(rest, &["--anyone-links", "--online-resources"], 0)?;
    let mut org = store.org_settings().await.map_err(store_error)?;
    let yes_no = |name: &str, v: Option<&str>| -> Result<Option<bool>, String> {
        match v {
            Some("yes") => Ok(Some(true)),
            Some("no") => Ok(Some(false)),
            Some(other) => Err(format!("{name} must be yes or no, not `{other}`")),
            None => Ok(None),
        }
    };
    let anyone = yes_no("--anyone-links", flag(rest, "--anyone-links")?)?;
    let online = yes_no("--online-resources", flag(rest, "--online-resources")?)?;
    if let Some(b) = anyone {
        org.anyone_links = b;
    }
    if let Some(b) = online {
        org.online_resources = b;
    }
    if anyone.is_some() || online.is_some() {
        store.set_org_settings(org, None).await.map_err(store_error)?;
    }
    let word = |b: bool| if b { "allowed" } else { "not allowed" };
    writeln!(out, "Links for anyone (no sign-in): {}; online resources in the apps: {}.", word(org.anyone_links), word(org.online_resources))
        .map_err(out_err)
}

fn template_line(t: &Template) -> String {
    format!(
        "{}  {:<9}  v{:<3}  {:<8}  {:<20}  {} | {} | {}",
        t.id,
        t.app,
        t.version,
        t.visibility.name(),
        when(t.updated_at),
        t.client,
        t.name,
        t.file_name
    )
}

fn read_file(path: &str, what: &str) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("can't read the {what} {path}: {e}"))
}

fn yes_no(name: &str, v: Option<&str>) -> Result<Option<bool>, String> {
    match v {
        Some("yes") => Ok(Some(true)),
        Some("no") => Ok(Some(false)),
        Some(other) => Err(format!("{name} must be yes or no, not `{other}`")),
        None => Ok(None),
    }
}

/// `template list|add|replace|delete|manager|managers|settings`: the organisation's template
/// library (`docs/templates.md`).
async fn template<S: Store>(store: &S, library: Option<&Library<'_, S>>, args: &[String], out: &mut dyn Write) -> Result<(), String> {
    let (action, rest) = match args {
        [a, rest @ ..] => (a.as_str(), rest),
        _ => return Err(format!("expected a template command\n\n{}", crate::config::USAGE)),
    };
    let lib = || library.ok_or_else(|| "this command needs the templates folder (TURAOFFICE_TEMPLATES_DIR)".to_string());
    let refused = |r: crate::templates::Refusal| r.message;
    match action {
        "list" => {
            only(rest, &["--app"], 0)?;
            let app = flag(rest, "--app")?;
            let list = store.templates().await.map_err(store_error)?;
            writeln!(out, "{:<22}  {:<9}  {:<4}  {:<8}  {:<20}  CLIENT | NAME | FILE", "ID", "APP", "VER", "FOR", "UPDATED").map_err(out_err)?;
            for t in list.iter().filter(|t| app.is_none_or(|a| a == t.app)) {
                writeln!(out, "{}", template_line(t)).map_err(out_err)?;
            }
            Ok(())
        }
        "add" => {
            let flags = ["--app", "--file", "--name", "--client", "--category", "--description", "--people", "--thumbnail"];
            only(rest, &flags, 0)?;
            let app = flag(rest, "--app")?.ok_or("--app is required (turappt, turaword or turaexcel)")?;
            let path = flag(rest, "--file")?.ok_or("--file is required")?;
            let people = flag(rest, "--people")?.map(email_list).unwrap_or_default();
            let raw = RawFields {
                name: flag(rest, "--name")?.ok_or("--name is required")?.to_string(),
                client: flag(rest, "--client")?.unwrap_or("").to_string(),
                category: flag(rest, "--category")?.unwrap_or("").to_string(),
                description: flag(rest, "--description")?.unwrap_or("").to_string(),
                visibility: if people.is_empty() { TemplateVisibility::Org } else { TemplateVisibility::People }.name().to_string(),
                people,
            };
            let bytes = read_file(path, "file")?;
            let thumbnail = flag(rest, "--thumbnail")?.map(|p| read_file(p, "thumbnail")).transpose()?;
            let typed = std::path::Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned());
            let lib = lib()?;
            let t = lib.add(None, app, &raw, typed.as_deref(), &bytes).await.map_err(refused)?;
            if let Some(png) = thumbnail {
                lib.thumbnail(None, &t.id, Some(&png))
                    .await
                    .map_err(|r| format!("The template {} is added, but not its thumbnail: {}", t.id, r.message))?;
            }
            writeln!(out, "Added template {} ({}).", t.id, t.file_name).map_err(out_err)
        }
        "replace" => {
            only(rest, &["--file"], 1)?;
            let id = positional(rest, &["--file"]).ok_or("template replace needs the template's ID (see template list)")?;
            let path = flag(rest, "--file")?.ok_or("--file is required")?;
            let bytes = read_file(path, "file")?;
            let typed = std::path::Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned());
            let t = lib()?.replace(None, &id, typed.as_deref(), &bytes).await.map_err(refused)?;
            writeln!(out, "Template {} is now version {} ({}).", t.id, t.version, t.file_name).map_err(out_err)
        }
        "delete" => {
            only(rest, &[], 1)?;
            let id = positional(rest, &[]).ok_or("template delete needs the template's ID (see template list)")?;
            lib()?.delete(None, &id).await.map_err(refused)?;
            writeln!(out, "Template {id} is deleted.").map_err(out_err)
        }
        "manager" => {
            let (grant, rest) = match rest {
                [g, rest @ ..] if g == "grant" => (true, rest),
                [r, rest @ ..] if r == "revoke" => (false, rest),
                _ => return Err("use template manager grant --email E or template manager revoke --email E".into()),
            };
            only(rest, &["--email"], 0)?;
            let a = account_by_email(store, rest).await?;
            store.set_template_manager(a.user.id, grant).await.map_err(store_error)?;
            let what = if grant { "may now manage templates" } else { "no longer manages templates" };
            writeln!(out, "{} {what}.", a.user.email).map_err(out_err)
        }
        "managers" => {
            only(rest, &[], 0)?;
            let ids = store.template_managers().await.map_err(store_error)?;
            for a in store.list_accounts().await.map_err(store_error)?.iter().filter(|a| ids.contains(&a.user.id)) {
                writeln!(out, "{}", a.user.email).map_err(out_err)?;
            }
            Ok(())
        }
        "settings" => {
            only(rest, &["--allow-macros"], 0)?;
            let mut s: TemplateSettings = store.template_settings().await.map_err(store_error)?;
            if let Some(b) = yes_no("--allow-macros", flag(rest, "--allow-macros")?)? {
                s.allow_macros = b;
                store.set_template_settings(s, None).await.map_err(store_error)?;
            }
            writeln!(out, "Macro-enabled templates: {}.", if s.allow_macros { "allowed" } else { "not allowed" }).map_err(out_err)
        }
        other => Err(format!("unknown command `template {other}`\n\n{}", crate::config::USAGE)),
    }
}

/// Reads a password from standard input: on a terminal without echo (asking twice when
/// `confirm`), otherwise one line.
pub fn ask_password(prompt: &str, confirm: bool) -> Result<String, String> {
    use std::io::IsTerminal as _;
    if !std::io::stdin().is_terminal() {
        return read_line().map_err(|e| format!("can't read the password from standard input: {e}"));
    }
    let first = read_hidden(prompt)?;
    if confirm && read_hidden("Type it again: ")? != first {
        return Err("The passwords don't match.".into());
    }
    Ok(first)
}

fn read_line() -> std::io::Result<String> {
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    Ok(line.trim_end_matches(['\n', '\r']).to_string())
}

/// Turns the terminal's echo off or on with `stty` (Unix); whether that worked.
fn echo(on: bool) -> bool {
    cfg!(unix)
        && std::process::Command::new("stty")
            .arg(if on { "echo" } else { "-echo" })
            .stdin(std::process::Stdio::inherit())
            .status()
            .is_ok_and(|s| s.success())
}

fn read_hidden(prompt: &str) -> Result<String, String> {
    let mut err = std::io::stderr();
    let hidden = echo(false);
    let note = if hidden { "" } else { "(the password will show as you type) " };
    let _ = write!(err, "{note}{prompt}");
    let _ = err.flush();
    let line = read_line();
    if hidden {
        echo(true);
        let _ = writeln!(err);
    }
    line.map_err(|e| format!("can't read the password: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expiries_read_days_and_hours_within_a_year() {
        assert_eq!(parse_expiry("7d").unwrap(), Some(Duration::from_secs(7 * 86400)));
        assert_eq!(parse_expiry("12h").unwrap(), Some(Duration::from_secs(12 * 3600)));
        assert_eq!(parse_expiry("3").unwrap(), Some(Duration::from_secs(3 * 86400)));
        assert_eq!(parse_expiry("never").unwrap(), None);
        for bad in ["366d", "x", "-1d", "0h", "1w"] {
            assert!(parse_expiry(bad).is_err(), "{bad}");
        }
    }
}
