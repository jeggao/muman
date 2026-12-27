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
//! direnv does with a folder's `.envrc`, muman keeps in `state.db` what
//! the user trusted, and asks again when the list holds more.
//!
//! The state lies in the home beside the list, so a home handed over
//! brings a record of its own. Each setting is therefore recorded by a
//! mark only this user's key makes ([`crate::mark`]): a record another
//! user or machine made, one written to look trusted and one an earlier
//! muman kept without a key are none, and the list is asked about. A
//! home used from two machines keeps the marks of each, up to `KEYS`,
//! so a yes on one leaves the other's standing. Where no key can be kept,
//! the list is asked about each time.
//!
//! A run is held to what the list set as the user was asked
//! ([`Trusted`]). In a home shared with someone else, as through a synced
//! folder, the list may change while the question stands on the terminal
//! or during a long `sync`, so it is read again once the user answers, a
//! step that fetches refuses a list setting more ([`still`]), and a hook
//! set since is not run ([`hold_hooks`]).
//!
//! Each such setting is recorded by its name and a digest of its value as
//! read, so the file's formatting and comments, the order of its keys, a
//! setting [`crate::migrate`] renames and every song leave the record as
//! it was. One at its default, this muman's or one
//! [`crate::migrate::HISTORY`] records an edition had, is none of them: a
//! new home's list holds nothing to trust, nor does one `sync
//! --update-defaults` moved, nor the new home's list `undo` puts back.
//! `[library] path` is none either, but in two cases. A hook that takes
//! it as `{library}` is recorded with it, since the path is then part of
//! what the hook runs. And lyrics are text as someone wrote it, while
//! a shell may run each file of a folder such as `~/.bashrc.d` whatever
//! its name: so a library in a dot-folder of the user's home directory,
//! or in `/etc`, by the path or by a link on it, is asked about by where
//! it leads. Asking about every library folder would stop the scheduled
//! `sync` of each user who sets one; a folder elsewhere that some program
//! runs every file of is left out, as nothing tells it, and one
//! `--library` names is the user's own choice. In any other, muman places
//! only the audio, covers and lyrics it writes, and it deletes only files
//! it wrote. The servers a song's sources and a torrent's trackers name
//! are what a sync fetches from, songs rather than settings; the docs say
//! so.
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
//! recorded by its value, so a changed password is asked about. A word is
//! read as holding a secret by its shape alone, and a shell reads
//! `https://x/?token=a;b` as two commands: where the part hidden could be
//! one, the listing says so rather than pass it off as a secret.
//!
//! Every command that may run a tool, a hook or a request asks first, as
//! its traits in [`crate::run_with`] say. `undo` asks about the list it puts back, before putting
//! it back. `list`, `duplicates`, `purge` and `completions` read only
//! what muman recorded and run nothing; nor does `check` without
//! `--decode` or `--upstream`, nor an export that encodes nothing, which
//! copies the library and the song list as they are. None of them asks,
//! so a list not trusted yet can be read, and exported as it is.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::io::Write;
use std::sync::{Mutex, PoisonError};

use anyhow::{Context, Result};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use toml_edit::DocumentMut;

use crate::dirs::Dirs;
use crate::hooks::Due;
use crate::manifest::Manifest;
use crate::mark::Key;
use crate::migrate::{HISTORY, Step};
use crate::platform;
use crate::provider::Provider;
use crate::providers::ProviderRules;
use crate::redact::{self, PLACEHOLDER, Takes};
use crate::runner::{ARIA2C_SECRET as ARIA2C, YTDLP_SECRET as YTDLP};
use crate::settings::Library;
use crate::state::State;
use crate::ui::Prompter;

/// What stands for a part hidden that could be more than a secret.
const COMMAND: &str = "<redacted, but it may be a command: read it in the song list>";

/// The most keys whose marks a home keeps: a home used from a few
/// machines keeps each one's, and one handed over with more brings no
/// record that grows.
const KEYS: usize = 8;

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

/// What the song list in the home of `dirs` holds that runs a program or
/// reaches a server, and its library folder where programs read their
/// settings; a new home's list when it has none.
pub fn held_in(dirs: &Dirs) -> Result<Vec<Held>> {
    let file = dirs.manifest();
    let text = crate::manifest::text_in(&dirs.home)?.unwrap_or_else(|| crate::manifest::NEW.into());
    let doc: DocumentMut = text
        .trim_start_matches('\u{feff}')
        .parse()
        .with_context(|| format!("{} is not valid TOML", file.display()))?;
    let reading = || format!("reading {}", file.display());
    let mut held = held(&doc).with_context(reading)?;
    let settings = crate::settings::read(&doc).with_context(reading)?;
    held.extend(folder(dirs, &settings.library));
    Ok(held)
}

/// The folder `library` sets, by where its links lead, when `dirs` writes
/// it and programs read their settings from there
/// ([`platform::read_as_settings`]); none in muman's own home, which by
/// default lies in such a folder.
fn folder(dirs: &Dirs, library: &Library) -> Option<Held> {
    let path = library.folder(&dirs.home)?;
    let told = platform::same_path(&path, &dirs.library)
        && !platform::within(&path, &dirs.home)
        && platform::read_as_settings(&path, dirs.user.as_deref());
    told.then(|| {
        let text = canonical(&json!(platform::resolved(&path).to_string_lossy()));
        Held::new(
            "[library] path".into(),
            &text,
            format!("{text}, where programs read their settings"),
        )
    })
}

/// What the song list `text` holds that runs a program or reaches a
/// server.
pub fn held_of(text: &str) -> Result<Vec<Held>> {
    let doc: DocumentMut = text
        .trim_start_matches('\u{feff}')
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
    for (n, run) in hooks
        .iter()
        .enumerate()
        .filter(|(_, h)| h.refused.is_none())
        .map(|(n, h)| (n, &h.run))
    {
        held.push(hook(n, run));
        held.extend(library_in(n, run, settings.library.path.as_deref()));
    }
    let (tools, default) = (&settings.tools, &defaults.tools);
    for (name, program, default) in [
        ("ffmpeg", &tools.ffmpeg, &default.ffmpeg),
        ("ffprobe", &tools.ffprobe, &default.ffprobe),
        ("yt-dlp", &tools.yt_dlp, &default.yt_dlp),
        ("aria2c", &tools.aria2c, &default.aria2c),
    ] {
        let table = if name == "yt-dlp" {
            "tools.\"yt-dlp\"".to_string()
        } else {
            format!("tools.{name}")
        };
        unless_default(
            &mut held,
            (
                &format!("tools.{name}.command"),
                format!("[{table}] command"),
            ),
            args(&program.command, &[]),
            &json!(default.command),
        );
    }
    let ytdlp = &settings.ytdlp;
    unless_default(
        &mut held,
        ("ytdlp.args", "[ytdlp] args".into()),
        args(&ytdlp.args, YTDLP),
        &json!(defaults.ytdlp.args),
    );
    for (extractor, args) in &ytdlp.extractor_args {
        unless_default(
            &mut held,
            (
                &format!("ytdlp.extractor_args.{extractor}"),
                format!("[ytdlp] extractor_args.{}", canonical(&json!(extractor))),
            ),
            (json!(args), json!(frank(args, &redact::extractor(args)))),
            &json!(defaults.ytdlp.extractor_args.get(extractor)),
        );
    }
    unless_default(
        &mut held,
        ("torrent.args", "[torrent] args".into()),
        args(&settings.torrent.args, ARIA2C),
        &json!(defaults.torrent.args),
    );
    for p in Provider::ALL {
        let set = providers.settings(p);
        if let Some(url) = set.url.as_ref().filter(|_| set.url != p.defaults().url) {
            held.push(Held::new(
                format!("[providers.{p}] url"),
                &canonical(&json!(url)),
                canonical(&json!(frank(url, &redact::text(url)))),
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
                canonical(&json!(frank(fetch, &redact::text(fetch)))),
            ));
        }
    }
    Ok(held)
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

/// `list`, a program's arguments, as held and as shown, each value of
/// `known`'s options hidden.
fn args(list: &[String], known: &[(&str, Takes)]) -> (Value, Value) {
    (json!(list), json!(words(list, known)))
}

/// `words`, a program's arguments, as shown: each value of `known`'s
/// options, and each address's credentials, hidden.
fn words(words: &[String], known: &[(&str, Takes)]) -> Vec<String> {
    redact::words(words, known)
        .iter()
        .zip(words)
        .map(|(shown, word)| frank(word, shown))
        .collect()
}

/// `shown`, `word` with its secrets hidden, saying so where what it hides
/// could be a command: a character no address, login or token written for
/// one holds unescaped, which a shell may act on, or a whole word an
/// option begins as.
fn frank(word: &str, shown: &str) -> String {
    let telling = |text: &str| {
        text.chars()
            .filter(|c| !c.is_alphanumeric() && !"-._~%+/=:@,?".contains(*c))
            .count()
    };
    let left = shown.replace(PLACEHOLDER, "");
    let option = left.is_empty() && word.starts_with('-');
    if word != shown && (option || telling(word) > telling(&left)) {
        shown.replace(PLACEHOLDER, COMMAND)
    } else {
        shown.to_string()
    }
}

/// The song list's hook `n`, from 0, running `run`.
fn hook(n: usize, run: &[String]) -> Held {
    let of = |run: &[String]| format!("on = \"changed\", run = {}", canonical(&json!(run)));
    Held::new(
        format!("[[hook]] {}", n + 1),
        &of(run),
        of(&words(run, &[])),
    )
}

/// The library folder the song list sets, `path`, as hook `n` running
/// `run` is given it, where a word takes it as `{library}`: a shell acts
/// on what the path holds, and `{library}/scan.sh` is another's script in
/// another folder.
fn library_in(n: usize, run: &[String], path: Option<&str>) -> Option<Held> {
    let text = canonical(&json!(path?));
    let taken = run.iter().any(|w| w.contains("{library}"));
    taken.then(|| {
        Held::new(
            format!("[[hook]] {} {{library}}", n + 1),
            &text,
            text.clone(),
        )
    })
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

/// What the song list set as the user was last asked about it, which is
/// all this run may use: the list may change while the question stands,
/// or while a long run fetches, in a home shared with someone else.
#[derive(Debug, Default)]
pub struct Trusted(Mutex<Vec<Held>>);

impl Trusted {
    /// Hold the run to `held` from here on.
    pub fn keep(&self, held: Vec<Held>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = held;
    }

    fn has(&self, h: &Held) -> bool {
        let held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        held.iter()
            .any(|t| t.name == h.name && t.digest == h.digest)
    }
}

/// Refuse `manifest`, the song list as a step of a run reads it, where it
/// sets anything `trusted` lacks.
pub fn still(trusted: &Trusted, manifest: &Manifest) -> Result<()> {
    let held = held_of(manifest.text().unwrap_or(crate::manifest::NEW))?;
    within(trusted, &held)
}

/// Refuse a song list setting `held` where `trusted` lacks any of it.
pub fn within(trusted: &Trusted, held: &[Held]) -> Result<()> {
    match held.iter().find(|h| !trusted.has(h)) {
        None => Ok(()),
        Some(h) => Err(crate::errors::Refused(format!(
            "The song list changed while muman ran, and its {} is not trusted; the next command \
             asks about it",
            escaped(&h.name)
        ))
        .into()),
    }
}

/// `due` with each hook `trusted` lacks refused: one the song list set
/// after the user was asked.
pub fn hold_hooks(trusted: &Trusted, due: &mut Due) {
    due.refuse(|n, due| {
        (!trusted.has(&hook(n, &due.run))).then(|| {
            "the song list set it after you were asked what to trust; the next command asks".into()
        })
    });
}

/// Go on only once the user trusts what `held`, the song list's, sets:
/// at once when the record in the home holds each as it is, marked by
/// this user's key, else as `trust` or the terminal answers. Returns
/// whether to go on; without a terminal or `trust`, refuses.
pub fn gate<W: Write>(
    dirs: &Dirs,
    held: &[Held],
    trust: bool,
    prompter: Option<&mut dyn Prompter>,
    out: &mut W,
) -> Result<bool> {
    let home = &dirs.home;
    let trusted = State::trusted_in(home)?;
    // One that does not read is said as what is trusted is kept.
    let own = dirs
        .key_folder()
        .and_then(|own| Key::kept(own).ok().flatten())
        .map(Marks::new);
    let recorded = |h: &Held| own.as_ref().is_some_and(|own| own.on(&trusted, h));
    if held.iter().all(recorded) {
        let now = own.as_ref().map(|own| own.record(&trusted, held));
        if let Some(now) = now.filter(|now| *now != trusted) {
            State::keep_trusted(home, &now)?;
        }
        return Ok(true);
    }
    crate::ui::warning(
        out,
        "The song list sets commands muman runs, or servers it reaches, that are not trusted here:",
    )?;
    for h in held {
        let mark = if recorded(h) {
            ""
        } else if own
            .as_ref()
            .is_some_and(|own| trusted.contains_key(&own.name(h)))
        {
            " (changed)"
        } else {
            " (new)"
        };
        crate::ui::line(
            out,
            &format!("  {}{mark}: {}", escaped(&h.name), escaped(&h.shown)),
        )?;
    }
    crate::ui::info(
        out,
        "Read them as you would a script: muman runs them as you.",
    )?;
    if !trust {
        let Some(prompter) = prompter else {
            return Err(crate::errors::Refused(
                "Nothing run: without a terminal to ask on, --trust trusts the song list as it \
                 is; a home from elsewhere, or kept by an earlier muman, is asked about once"
                    .into(),
            )
            .into());
        };
        if !prompter.ask("Trust them, and run them?")? {
            crate::ui::info(out, "Nothing run")?;
            return Ok(false);
        }
    }
    let made = dirs
        .key_folder()
        .context("this system names no folder of your own outside the home")
        .and_then(Key::made);
    match made {
        Ok(key) => State::keep_trusted(home, &Marks::new(key).record(&trusted, held))?,
        Err(e) => crate::ui::warning(
            out,
            &format!("What you trust cannot be kept, so it is asked about each time: {e:#}"),
        )?,
    }
    Ok(true)
}

/// The marks this user's key makes of settings trusted, each recorded
/// under the key's own name and the setting's, so those another machine's
/// key made in the same home stand beside them.
struct Marks {
    key: Key,
    id: String,
}

/// The hex digits of a key's name.
const ID: usize = 8;

impl Marks {
    fn new(key: Key) -> Self {
        let id = key.mark("trust", "").chars().take(ID).collect();
        Self { key, id }
    }

    /// What `h` is recorded under.
    fn name(&self, h: &Held) -> String {
        format!("{} {}", self.id, h.name)
    }

    fn mark(&self, h: &Held) -> String {
        self.key.mark("trust", &h.digest)
    }

    /// Whether `trusted` records `h` as it is.
    fn on(&self, trusted: &BTreeMap<String, String>, h: &Held) -> bool {
        trusted.get(&self.name(h)) == Some(&self.mark(h))
    }

    /// `trusted` with this key's marks those of `held` alone, and the
    /// marks of at most [`KEYS`] keys in all.
    fn record(
        &self,
        trusted: &BTreeMap<String, String>,
        held: &[Held],
    ) -> BTreeMap<String, String> {
        let mut others = BTreeSet::new();
        let mut of_another = |name: &str| {
            let id = name.split_once(' ').map(|(id, _)| id).filter(|id| {
                id.len() == ID && *id != self.id && id.bytes().all(|b| b.is_ascii_hexdigit())
            });
            id.is_some_and(|id| {
                others.contains(id) || (others.len() + 1 < KEYS && others.insert(id.to_string()))
            })
        };
        trusted
            .iter()
            .filter(|(name, _)| of_another(name))
            .map(|(name, mark)| (name.clone(), mark.clone()))
            .chain(held.iter().map(|h| (self.name(h), self.mark(h))))
            .collect()
    }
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
    fn a_hidden_part_that_could_be_a_command_is_said_to_be_one() {
        let shown = |text: &str| {
            held_of(&format!("version = 1\n{text}\n")).unwrap()[0]
                .shown
                .clone()
        };
        for hiding in [
            "[ytdlp]\nargs = [\"--exec\", \"--password=x; touch y\"]",
            "[ytdlp]\nargs = [\"--output\", \"--username\", \"--exec=touch\"]",
            "[ytdlp]\nargs = [\"--alias\", \"a\", \"-pw --exec touch\"]",
            "[torrent]\nargs = [\"--on-download-complete\", \"--rpc-secret=$(touch y)\"]",
            "[tools.ffprobe]\ncommand = [\"sh\", \"-c\", \"https://`touch${IFS}y`@a.example\"]",
            "[[hook]]\non = \"changed\"\nrun = [\"sh\", \"-c\", \"curl a.example/?key=x;touch${IFS}y\"]",
        ] {
            let shown = shown(hiding);
            assert!(shown.contains(COMMAND), "{hiding}: {shown}");
            assert!(!shown.contains("touch"), "{hiding}: {shown}");
        }
        let plain = shown("[ytdlp]\nargs = [\"--proxy\", \"https://m:p%20w@a.example:80/x?k=1\"]");
        assert_eq!(
            plain,
            r#"["--proxy", "https://<redacted>@a.example:80/<redacted>"]"#
        );
    }

    #[test]
    fn a_hook_given_the_library_is_held_with_the_path_a_shell_would_read() {
        let list = |path: &str, word: &str| {
            format!(
                "version = 1\n[library]\npath = {path}\n[[hook]]\non = \"changed\"\n\
                 run = [\"sh\", \"-c\", \"scan {word}\"]\n"
            )
        };
        let given = held_of(&list("\"/srv/tunes\"", "{library}")).unwrap();
        let other = held_of(&list("\"/srv/$(touch y)\"", "{library}")).unwrap();
        assert_ne!(given, other);
        assert!(other[1].shown.contains("$(touch y)"), "{}", other[1].shown);
        let moved = held_of(&list("\"new/lib\"", "{library}/scan.sh")).unwrap();
        let scan = held_of(&list("\"/srv/tunes\"", "{library}/scan.sh")).unwrap();
        assert_ne!(scan, moved, "a script of the folder's own is another's");
        assert_eq!(
            held_of(&list("\"/srv/$(touch y)\"", "$MUMAN_LIBRARY")).unwrap(),
            held_of(&list("\"/srv/tunes\"", "$MUMAN_LIBRARY")).unwrap(),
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
    fn a_home_two_machines_share_is_trusted_on_each() {
        let dir = tempfile::tempdir().unwrap();
        let on = |own: &str| Dirs {
            home: dir.path().join("home"),
            library: dir.path().join("lib"),
            locks: None,
            own: Some(dir.path().join(own)),
            user: None,
        };
        let hook = |word: &str| {
            let text = format!("version = 1\n[[hook]]\non = \"changed\"\nrun = [\"{word}\"]\n");
            held_of(&text).unwrap()
        };
        let goes = |own: &str, held: &[Held], trust| {
            gate(&on(own), held, trust, None, &mut Vec::new()).is_ok_and(|went| went)
        };
        assert!(goes("a", &hook("mpc"), true));
        assert!(
            !goes("b", &hook("mpc"), false),
            "the other's yes is not one's own"
        );
        assert!(goes("b", &hook("mpc"), true));
        assert!(
            goes("a", &hook("mpc"), false),
            "it stands beside the other's"
        );
        assert!(goes("a", &[], false));
        assert!(!goes("a", &hook("mpc"), false), "taken down by its own");
        assert!(goes("b", &hook("mpc"), false), "and by no other");
        for n in 0..2 * KEYS {
            assert!(goes(&format!("more {n}"), &hook("mpc"), true));
            assert!(goes(&format!("more {n}"), &hook("mpc"), false));
        }
        let kept = State::trusted_in(&dir.path().join("home")).unwrap();
        assert!(kept.len() <= KEYS, "{kept:?}");
    }

    #[test]
    fn a_list_is_asked_about_once_refused_without_a_terminal_and_followed_down() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let home = home.as_path();
        let dirs = Dirs {
            home: home.to_path_buf(),
            library: dir.path().join("lib"),
            locks: None,
            own: Some(dir.path().join("own")),
            user: None,
        };
        let hooked = "version = 1\n[[hook]]\non = \"changed\"\nrun = [\"mpc\", \"update\"]\n";
        let held = held_of(hooked).unwrap();
        let gate_with = |held: &[Held], answers: Option<&[bool]>, trust: bool| {
            let mut prompter = answers.map(|a| MockPrompter::answering(a.iter().copied()));
            let mut out = Vec::new();
            let p = prompter.as_mut().map(|p| p as &mut dyn Prompter);
            let went = gate(&dirs, held, trust, p, &mut out);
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
