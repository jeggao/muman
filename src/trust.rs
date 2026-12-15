//! Whether the user trusts what the song list would have muman run or
//! reach. Some of its settings run programs, send requests or hold
//! secrets:
//!
//! | Setting | What it can do |
//! |---|---|
//! | `[[hook]]` | Run its command |
//! | `[tools.*] command` | Run in place of ffmpeg, ffprobe, yt-dlp or aria2c; `info` asks each its version |
//! | `[ytdlp] args`, `extractor_args` | Have yt-dlp run a command (`--exec`, `--netrc-cmd`), load code (`--plugin-dirs`) or send a header |
//! | `[torrent] args` | Have aria2c run a command (`--on-download-complete`) |
//! | `[providers.*] url`, `key` | Send lookups, and AcoustID's key, to another server |
//! | `[sites]` `fetch` | Fetch a source from another address |
//!
//! They live in the song list so that one list renders one library alike
//! on every machine ([`crate::settings`]), so a list someone hands over,
//! or one inside an export's zip, would run its commands as the user. As
//! direnv does with a folder's `.envrc`, muman keeps in `state.json` what
//! the user trusted, and asks again when the list holds more.
//!
//! Each such setting is recorded by its name and a digest of its value as
//! read, so the file's formatting and comments, the order of its keys, a
//! setting [`crate::migrate`] renames and every song leave the record as
//! it was. One at its default, this muman's or one
//! [`crate::migrate::HISTORY`] records an edition had, is none of them: a
//! new home's list holds nothing to trust, nor does one `sync
//! --update-defaults` moved, nor the new home's list `undo` puts back.
//! `[library] path` is none either: it places only the audio and lyrics
//! muman writes, and muman deletes only files it wrote. The servers a
//! song's sources and a torrent's trackers name are what a sync fetches
//! from, songs rather than settings; the docs say so.
//!
//! The list is trusted while each such setting it holds is recorded with
//! the value it holds now. One taken out needs no trust, and the record
//! follows the list down, so a hook taken out by hand and put back by
//! `undo` is asked about again. Otherwise each is listed, the new and the
//! changed marked, and the user asked once on a terminal; without one the
//! command is refused, exit 5, unless `--trust` trusts the list as it is.
//! `-y` answers what a command asks about songs, never this. Names and
//! values are shown escaped, so neither a control character nor a
//! bidirectional mark can hide part of one. A secret among them, a login,
//! password, header, token or an address's credentials, is shown hidden
//! as `export --redact` hides it ([`crate::redact`]), and a key by its
//! length alone, so the listing can stand in a log; each is still
//! recorded by its value, so a changed password is asked about.
//!
//! Every command that may run a tool, a hook or a request asks first, as
//! its traits in [`crate::run_with`] say. `undo` asks about the list it puts back, before putting
//! it back. `list`, `duplicates`, `purge` and `completions` read only
//! what muman recorded and run nothing; nor does `check` without
//! `--decode` or `--upstream` run anything the list sets, nor an export
//! that encodes nothing, which copies the library and the song list as
//! they are. None of them asks, so a list not trusted yet can be read,
//! and exported as it is.
//!
//! What such a command does run, as `check` hearing a file renamed and
//! retagged at once, runs each tool by its own name until the list's
//! `[tools.*] command` is trusted as it is ([`tools`]). The runner asks
//! which program each tool is as it first runs one, not as it is made
//! ([`crate::runner::System`]), from the record as it then stands: a
//! command that asks runs what it was let run, one that asks nothing
//! only what an earlier command was, and no path that reaches the
//! runner, gated or not, runs a program of the list's not let through.
//!
//! A command asks once, but reads the list again at each step, and a
//! sync may run for hours while an edit or a file sync changes it. What
//! the user let through holds each of those reads, in every module and
//! on every thread, while the command runs ([`crate::manifest::vet`]): a
//! read of a list that sets one such setting other than those, or another
//! value of one, is refused, exit 5, naming it, before any of it is used,
//! and the next command asks about it. The list asked about is the one the
//! command first read, whose `[tools.*]` the runner names its tools from
//! ([`crate::Job::tools_from`]), not a later reading of the file.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::Write;
use std::path::Path;

use anyhow::{Context, Result};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use toml_edit::DocumentMut;

use crate::manifest::Vetting;
use crate::migrate::{HISTORY, Step};
use crate::provider::Provider;
use crate::providers::ProviderRules;
use crate::redact;
use crate::secret::{ARIA2C, Options, YTDLP};
use crate::state::State;
use crate::tools::{Named, TOOLS};
use crate::ui::Prompter;

/// One setting that runs a program or reaches a server, as the song list
/// holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    /// As `[ytdlp] args`.
    pub name: String,
    /// Its value as said to the user, its secrets hidden.
    pub shown: String,
    digest: String,
}

impl Held {
    /// `value` as `name`, said to the user as `shown`.
    fn new(name: String, value: &str, shown: String) -> Self {
        Self {
            digest: digest(&name, value),
            shown,
            name,
        }
    }

    fn secret(name: String, value: &str) -> Self {
        Self {
            digest: digest(&name, &canonical(&json!(value))),
            shown: format!("a key of {} characters", value.chars().count()),
            name,
        }
    }
}

/// What the song list in `home` holds that runs a program or reaches a
/// server; a new home's list when it has none.
pub fn held_in(home: &Path) -> Result<Vec<Held>> {
    let file = home.join(crate::dirs::MANIFEST);
    let text = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => crate::manifest::NEW.to_string(),
        Err(e) => return Err(e).with_context(|| format!("reading {}", file.display())),
    };
    let doc: DocumentMut = crate::manifest::plain(&text)
        .parse()
        .with_context(|| format!("{} is not valid TOML", file.display()))?;
    held(&doc).with_context(|| format!("reading {}", file.display()))
}

/// What the song list `text` holds that runs a program or reaches a
/// server, read as every read of the list reads it: without a byte-order
/// mark, and with LF endings, which a multi-line string holds too.
pub fn held_of(text: &str) -> Result<Vec<Held>> {
    let doc: DocumentMut = crate::manifest::plain(text)
        .parse()
        .context("not valid TOML")?;
    held(&doc)
}

/// Each setting of `doc` that runs a program or reaches a server and is
/// not at its default.
pub fn held(doc: &DocumentMut) -> Result<Vec<Held>> {
    let settings = crate::settings::read(doc)?;
    let providers = crate::providers::read(doc)?;
    let defaults = crate::settings::Settings::default();
    let mut held = Vec::new();
    // A refused hook never runs, so there is nothing of it to trust.
    let hooks = crate::hooks::read(doc);
    for (n, hook) in hooks
        .iter()
        .enumerate()
        .filter(|(_, h)| h.refused.is_none())
    {
        let on = canonical(&json!("changed"));
        let run = |run: &[String]| format!("on = {on}, run = {}", canonical(&json!(run)));
        held.push(Held::new(
            format!("[[hook]] {}", n + 1),
            &run(&hook.run),
            run(&redact::words(&hook.run, None)),
        ));
    }
    let (tools, default) = (&settings.tools, &defaults.tools);
    for (name, program, default) in [
        ("ffmpeg", &tools.ffmpeg, &default.ffmpeg),
        ("ffprobe", &tools.ffprobe, &default.ffprobe),
        ("yt-dlp", &tools.yt_dlp, &default.yt_dlp),
        ("aria2c", &tools.aria2c, &default.aria2c),
    ] {
        unless_default(
            &mut held,
            (&format!("tools.{name}.command"), command_of(name)),
            args(&program.command, None),
            &json!(default.command),
        );
    }
    let ytdlp = &settings.ytdlp;
    unless_default(
        &mut held,
        ("ytdlp.args", "[ytdlp] args".into()),
        args(&ytdlp.args, Some(&YTDLP)),
        &json!(defaults.ytdlp.args),
    );
    for (extractor, args) in &ytdlp.extractor_args {
        unless_default(
            &mut held,
            (
                &format!("ytdlp.extractor_args.{extractor}"),
                format!("[ytdlp] extractor_args.{}", canonical(&json!(extractor))),
            ),
            (json!(args), json!(redact::extractor(args))),
            &json!(defaults.ytdlp.extractor_args.get(extractor)),
        );
    }
    unless_default(
        &mut held,
        ("torrent.args", "[torrent] args".into()),
        args(&settings.torrent.args, Some(&ARIA2C)),
        &json!(defaults.torrent.args),
    );
    for p in Provider::ALL {
        let set = providers.settings(p);
        if let Some(url) = set.url.as_ref().filter(|_| set.url != p.defaults().url) {
            held.push(Held::new(
                format!("[providers.{p}] url"),
                &canonical(&json!(url)),
                canonical(&json!(redact::text(url))),
            ));
        }
        if let Some(key) = set.key.as_ref().filter(|_| set.key != p.defaults().key) {
            held.push(Held::secret(format!("[providers.{p}] key"), key));
        }
    }
    let built_in: BTreeMap<(&str, &str), &str> = crate::sites::built_in()
        .fetches()
        .map(|(domain, prefix, fetch)| ((domain, prefix), fetch))
        .collect();
    for (domain, prefix, fetch) in settings.sites.fetches() {
        if built_in.get(&(domain, prefix)) != Some(&fetch) {
            held.push(Held::new(
                format!(
                    "[sites.\"{domain}\"] fetch, prefix {}",
                    canonical(&json!(prefix))
                ),
                &canonical(&json!(fetch)),
                canonical(&json!(redact::text(fetch))),
            ));
        }
    }
    Ok(held)
}

/// The name the `[tools.*] command` of the tool called `tool` is held by.
fn command_of(tool: &str) -> String {
    if tool == "yt-dlp" {
        "[tools.\"yt-dlp\"] command".to_string()
    } else {
        format!("[tools.{tool}] command")
    }
}

/// Each tool as the song list `text` in `home` names it where the record
/// in `home` holds the `[tools.*] command` it sets as it is, else by its
/// own name, as a new home's list names it: what the runner runs, asked
/// as it first runs a tool. No list, or one that does not read, names
/// each by its own name; a tool's variable is read after, over either.
#[must_use]
pub fn tools(home: &Path, text: Option<&str>) -> [Named; TOOLS.len()] {
    let trusted = || -> Result<[Named; TOOLS.len()]> {
        let doc: DocumentMut = crate::manifest::plain(text.context("no song list")?).parse()?;
        let commands: Vec<Held> = held(&doc)?
            .into_iter()
            .filter(|h| TOOLS.iter().any(|t| h.name == command_of(t.name)))
            .collect();
        let record = if commands.is_empty() {
            BTreeMap::new()
        } else {
            State::trusted_in(home)?
        };
        let mut named = crate::settings::read(&doc)?.tools.named(home);
        for (slot, tool) in named.iter_mut().zip(&TOOLS) {
            let setting = command_of(tool.name);
            if commands
                .iter()
                .any(|h| h.name == setting && record.get(&h.name) != Some(&h.digest))
            {
                *slot = Named::default_for(tool);
            }
        }
        Ok(named)
    };
    trusted().unwrap_or_else(|_| TOOLS.each_ref().map(Named::default_for))
}

/// Push `value` as `name`, shown as `shown`, unless it is `default`, or
/// the default an earlier edition gave `key`, the setting as `migrate`
/// names it.
fn unless_default(
    held: &mut Vec<Held>,
    (key, name): (&str, String),
    (value, shown): (Value, Value),
    default: &Value,
) {
    let text = canonical(&value);
    let was = HISTORY
        .iter()
        .flat_map(|edition| edition.steps)
        .filter_map(|step| match step {
            Step::Default(change) if change.key == key => toml_value(change.was),
            _ => None,
        });
    if !std::iter::once(default.clone())
        .chain(was)
        .any(|d| canonical(&d) == text)
    {
        held.push(Held::new(name, &text, canonical(&shown)));
    }
}

/// `words`, a program's arguments, as held and as shown, the value of
/// each of its `options` that holds a secret hidden.
fn args(words: &[String], options: Option<&Options>) -> (Value, Value) {
    (json!(words), json!(redact::words(words, options)))
}

/// `text`, a TOML value, as JSON.
fn toml_value(text: &str) -> Option<Value> {
    let table: toml::Table = toml::from_str(&format!("v = {text}")).ok()?;
    serde_json::to_value(table.get("v")?).ok()
}

/// `value` written one way only, as TOML would write a list of words.
fn canonical(value: &Value) -> String {
    match value {
        Value::Array(items) => {
            let items: Vec<String> = items.iter().map(canonical).collect();
            format!("[{}]", items.join(", "))
        }
        other => other.to_string(),
    }
}

fn digest(name: &str, value: &str) -> String {
    let hash = Sha256::digest(format!("{name}\0{value}").as_bytes());
    crate::hash::hex(&hash[..16])
}

/// `text` with each control character, and each that draws nothing or
/// reorders text ([`crate::portable::ignorable`]), written as an escape:
/// a terminal shows them as nothing, or acts on them.
fn escaped(text: &str) -> String {
    text.chars().fold(String::new(), |mut out, c| {
        if c.is_control() || crate::portable::ignorable(c) {
            let _ = write!(out, "\\u{{{:04x}}}", u32::from(c));
        } else {
            out.push(c);
        }
        out
    })
}

/// Go on only once the user trusts what `held`, the song list's, sets:
/// at once when the record in `home` holds each as it is, else as
/// `trust` or the terminal answers. Returns, to go on, what holds each
/// read of the list to what was trusted while the command keeps it
/// ([`hold`]); `None` not to go on. Without a terminal or `trust`,
/// refuses.
pub fn gate<W: Write>(
    home: &Path,
    held: &[Held],
    trust: bool,
    prompter: Option<&mut dyn Prompter>,
    out: &mut W,
) -> Result<Option<Vetting>> {
    let trusted = State::trusted_in(home)?;
    let now: BTreeMap<String, String> = held
        .iter()
        .map(|h| (h.name.clone(), h.digest.clone()))
        .collect();
    if held.iter().all(|h| trusted.get(&h.name) == Some(&h.digest)) {
        if trusted != now {
            State::keep_trusted(home, &now)?;
        }
        return Ok(Some(hold(home, now)));
    }
    crate::ui::warning(
        out,
        "The song list sets commands muman runs, or servers it reaches, that are not trusted here:",
    )?;
    for h in held {
        crate::ui::line(
            out,
            &format!(
                "  {}{}: {}",
                escaped(&h.name),
                mark(&trusted, h),
                escaped(&h.shown)
            ),
        )?;
    }
    crate::ui::info(
        out,
        "Read them as you would a script: muman runs them as you.",
    )?;
    if !trust {
        let Some(prompter) = prompter else {
            return Err(crate::errors::Refused(
                "Nothing run: without a terminal to ask on, --trust trusts the song list as it is"
                    .into(),
            )
            .into());
        };
        if !prompter.ask("Trust them, and run them?")? {
            crate::ui::info(out, "Nothing run")?;
            return Ok(None);
        }
    }
    State::keep_trusted(home, &now)?;
    Ok(Some(hold(home, now)))
}

/// How `h` stands against `trusted`: new, changed or neither.
fn mark(trusted: &BTreeMap<String, String>, h: &Held) -> &'static str {
    match trusted.get(&h.name) {
        None => " (new)",
        Some(d) if *d != h.digest => " (changed)",
        Some(_) => "",
    }
}

/// Hold each read of the song list in `home`, while the returned guard
/// is kept, to `trusted`, each setting that runs a program or reaches a
/// server by its name and digest: a read of a list that sets one other
/// than these is refused, naming it, so nothing a command uses comes
/// from a list changed since it was asked about.
fn hold(home: &Path, trusted: BTreeMap<String, String>) -> Vetting {
    crate::manifest::vet(home, move |doc| {
        let untrusted: Vec<String> = held(doc)?
            .iter()
            .filter(|h| trusted.get(&h.name) != Some(&h.digest))
            .map(|h| format!("{}{}", escaped(&h.name), mark(&trusted, h)))
            .collect();
        if untrusted.is_empty() {
            return Ok(());
        }
        Err(crate::errors::Refused(format!(
            "The song list changed while muman ran, and sets what is not trusted here: {}. \
             Stopped before running any of it; run muman again to be asked about it",
            untrusted.join(", ")
        ))
        .into())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::MockPrompter;

    #[test]
    fn a_new_home_s_list_holds_nothing_to_trust() {
        assert_eq!(held_of(crate::manifest::NEW).unwrap(), []);
        assert_eq!(held_of("version = 1\n").unwrap(), []);
    }

    #[test]
    fn each_setting_that_runs_or_reaches_is_held_unless_at_its_default() {
        let text = r#"version = 1
[ytdlp]
args = ["--exec", "echo {}"]
extractor_args = { youtube = "player_client=web", other = "x=1" }
[torrent]
args = ["--on-download-complete=/opt/done"]
[tools.ffprobe]
command = ["/opt/wrap", "ffprobe"]
[tools."yt-dlp"]
command = ["yt-dlp"]
[providers.lrclib]
url = "https://lyrics.example"
[providers.acoustid]
key = "k0000000"
[sites."tunes.example"]
kinds = [{ fetch = "https://tunes.example/t/{id}" }]
[[hook]]
on = "changed"
run = ["mpc", "update"]
"#;
        let held = held_of(text).unwrap();
        let names: Vec<&str> = held.iter().map(|h| h.name.as_str()).collect();
        let want = "[[hook]] 1|[tools.ffprobe] command|[ytdlp] args|\
                    [ytdlp] extractor_args.\"other\"|[ytdlp] extractor_args.\"youtube\"|\
                    [torrent] args|[providers.lrclib] url|[providers.acoustid] key|\
                    [sites.\"tunes.example\"] fetch, prefix \"\"";
        assert_eq!(names.join("|"), want);
        assert_eq!(held[0].shown, r#"on = "changed", run = ["mpc", "update"]"#);
        assert_eq!(held[7].shown, "a key of 8 characters");
    }

    #[test]
    fn formatting_comments_songs_and_old_names_change_nothing() {
        let one = "version = 1\n[ytdlp]\nargs = [\"--exec\", \"x\"]\npartial_days = 3\n";
        let two = "version = 1\n# mine\n[[song]]\nsources = [\"manual:a.flac\"]\n\n\
                   [ytdlp]\nkeep_partial = \"3 days\"\nargs = [ \"--exec\",\n  \"x\" ]\n";
        assert_eq!(held_of(one).unwrap(), held_of(two).unwrap());
        let three = "version = 1\n[ytdlp]\nargs = [\"--exec\", \"y\"]\n";
        assert_ne!(held_of(one).unwrap(), held_of(three).unwrap());
        let mut held = Vec::new();
        let format = |v: &str| ("ytdlp.format", v.to_string());
        let value = |v: &str| (json!(v), json!(v));
        unless_default(&mut held, format("old"), value("bv*+ba/b"), &json!("ba/b"));
        assert_eq!(held, [], "an earlier edition's default is a default");
        unless_default(&mut held, format("mine"), value("ba"), &json!("ba/b"));
        assert_eq!(held.len(), 1);
    }

    #[test]
    fn secrets_are_shown_hidden_and_held_by_their_value() {
        let text = r#"version = 1
[ytdlp]
args = ["--username", "marlo", "--password=pw0001", "--add-header", "Cookie:s=1", "-x"]
extractor_args = { youtube = "po_token=tok0001;player_client=web" }
[torrent]
args = ["--rpc-secret", "rs0001", "--bt-tracker=https://tracker.example/pk0001/announce"]
[providers.lrclib]
url = "https://lyrics.example/api?token=tk0001"
[[hook]]
on = "changed"
run = ["curl", "https://marlo:hk0001@hooks.example/"]
"#;
        let held = held_of(text).unwrap();
        let shown: Vec<&str> = held.iter().map(|h| h.shown.as_str()).collect();
        assert_eq!(
            shown,
            [
                r#"on = "changed", run = ["curl", "https://<redacted>@hooks.example/"]"#,
                r#"["--username", "<redacted>", "--password=<redacted>", "--add-header", "Cookie:<redacted>", "-x"]"#,
                r#""po_token=<redacted>;player_client=web""#,
                r#"["--rpc-secret", "<redacted>", "--bt-tracker=https://tracker.example/<redacted>"]"#,
                r#""https://lyrics.example/api?token=<redacted>""#,
            ]
        );
        let other = held_of(&text.replace("pw0001", "pw0002")).unwrap();
        assert_eq!(other[1].shown, held[1].shown);
        assert_ne!(other, held, "a changed password is a changed setting");
    }

    #[test]
    fn a_secret_option_given_in_part_is_shown_hidden() {
        let text = r#"version = 1
[ytdlp]
args = ["--passw", "canary01", "--usern=canary02", "--add-head", "Authorization:canary03"]
[torrent]
args = ["--http-pass=canary04", "--http-us", "canary05"]
"#;
        let held = held_of(text).unwrap();
        let shown: Vec<&str> = held.iter().map(|h| h.shown.as_str()).collect();
        assert_eq!(
            shown,
            [
                r#"["--passw", "<redacted>", "--usern=<redacted>", "--add-head", "Authorization:<redacted>"]"#,
                r#"["--http-pass=<redacted>", "--http-us", "<redacted>"]"#,
            ]
        );
    }

    #[test]
    fn what_could_hide_part_of_a_value_is_shown_escaped() {
        assert_eq!(escaped("a\u{1b}[2Kb"), "a\\u{001b}[2Kb");
        assert_eq!(escaped("x\u{202e}y\u{9b}"), "x\\u{202e}y\\u{009b}");
        assert_eq!(escaped("a\u{61c}b\u{ad}c"), "a\\u{061c}b\\u{00ad}c");
        assert_eq!(escaped("Lumo Fenn é"), "Lumo Fenn é");
    }

    #[test]
    fn what_was_trusted_holds_each_read_while_the_command_keeps_it() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let songs = home.join(crate::dirs::MANIFEST);
        let hooked = "version = 1\n[[hook]]\non = \"changed\"\nrun = [\"mpc\", \"update\"]\n";
        std::fs::write(&songs, hooked).unwrap();
        let held = held_in(home).unwrap();
        let kept = gate(home, &held, true, None, &mut Vec::new()).unwrap();
        let load = || crate::manifest::Manifest::load(home);
        assert_eq!(load().unwrap().hooks.len(), 1);
        let changed = hooked.replace("update", "rescan") + "[ytdlp]\nargs = [\"--exec\", \"x\"]\n";
        std::fs::write(&songs, &changed).unwrap();
        let e = load().unwrap_err();
        assert!(
            e.downcast_ref::<crate::errors::Refused>().is_some(),
            "{e:#}"
        );
        assert!(
            format!("{e}").contains("not trusted here: [[hook]] 1 (changed), [ytdlp] args (new)"),
            "{e}"
        );
        std::fs::write(&songs, "version = 1\n").unwrap();
        assert!(load().is_ok(), "one taken out needs no trust");
        std::fs::write(&songs, &changed).unwrap();
        drop(kept);
        assert!(load().is_ok(), "the command over");
    }

    #[test]
    fn a_list_s_program_is_named_for_the_runner_only_once_trusted_as_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let named = |text: Option<&str>| -> Vec<String> {
            tools(home, text)
                .iter()
                .map(|n| n.command[0].to_string_lossy().into_owned())
                .collect()
        };
        let own = ["ffmpeg", "ffprobe", "yt-dlp", "aria2c"];
        let wrapped = "version = 1\n[tools.ffmpeg]\ncommand = [\"mpeg-wrapper\"]\n\
                       [tools.\"yt-dlp\"]\ncommand = [\"fetch-wrapper\", \"-q\"]\n";
        assert_eq!(named(Some(wrapped)), own, "not trusted yet");
        gate(
            home,
            &held_of(wrapped).unwrap(),
            true,
            None,
            &mut Vec::new(),
        )
        .unwrap();
        assert_eq!(
            named(Some(wrapped)),
            ["mpeg-wrapper", "ffprobe", "fetch-wrapper", "aria2c"]
        );
        let changed = wrapped.replace("-q", "--exec=x");
        assert_eq!(
            named(Some(&changed)),
            ["mpeg-wrapper", "ffprobe", "yt-dlp", "aria2c"],
            "each by its own record"
        );
        assert_eq!(named(None), own);
        assert_eq!(named(Some("version = [")), own, "a list that does not read");
    }

    #[test]
    fn a_list_windows_wrote_reads_as_it_was_trusted() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let hooked =
            "version = 1\n[[hook]]\non = \"changed\"\nrun = [\"sh\", \"\"\"\nmpc\nupdate\"\"\"]\n";
        let windows = format!("\u{feff}{}", hooked.replace('\n', "\r\n"));
        std::fs::write(home.join(crate::dirs::MANIFEST), windows).unwrap();
        let held = held_in(home).unwrap();
        assert_eq!(held, held_of(hooked).unwrap());
        let _kept = gate(home, &held, true, None, &mut Vec::new()).unwrap();
        assert!(crate::manifest::Manifest::load(home).is_ok());
    }

    #[test]
    fn a_list_is_asked_about_once_refused_without_a_terminal_and_followed_down() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let hooked = "version = 1\n[[hook]]\non = \"changed\"\nrun = [\"mpc\", \"update\"]\n";
        let held = held_of(hooked).unwrap();
        let gate_with = |held: &[Held], answers: Option<&[bool]>, trust: bool| {
            let mut prompter = answers.map(|a| MockPrompter::answering(a.iter().copied()));
            let mut out = Vec::new();
            let p = prompter.as_mut().map(|p| p as &mut dyn Prompter);
            let went = gate(home, held, trust, p, &mut out).map(|kept| kept.is_some());
            let asked = prompter.map_or(0, |p| p.asked.len());
            (
                went,
                crate::ui::plain(&String::from_utf8(out).unwrap()),
                asked,
            )
        };
        let (went, said, _) = gate_with(&held, None, false);
        let e = went.unwrap_err();
        assert!(
            e.downcast_ref::<crate::errors::Refused>().is_some()
                && format!("{e}").contains("--trust")
        );
        assert!(
            said.contains("[[hook]] 1 (new): on = \"changed\""),
            "{said}"
        );
        assert!(!gate_with(&held, Some(&[false]), false).0.unwrap());
        assert!(State::load(home).unwrap().trusted.is_empty());
        assert!(gate_with(&held, Some(&[true]), false).0.unwrap());
        assert_eq!(gate_with(&held, Some(&[]), false).2, 0, "trusted once");

        let changed = held_of(&hooked.replace("update", "rescan")).unwrap();
        let (went, said, _) = gate_with(&changed, None, true);
        assert!(
            went.unwrap() && said.contains("[[hook]] 1 (changed)"),
            "{said}"
        );
        assert!(gate_with(&[], None, false).0.unwrap());
        assert!(State::load(home).unwrap().trusted.is_empty());
        assert!(
            gate_with(&changed, None, false).0.is_err(),
            "taken out, then asked again"
        );
    }
}
