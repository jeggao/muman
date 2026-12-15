//! aria2c fetching a torrent's files into the store: its arguments, what
//! its lines say, and each finished file placed at its key's place.
//!
//! aria2c runs with `--no-conf`, so a personal `aria2.conf` cannot change
//! what is fetched or where; the song list's `[torrent]` is how options
//! reach it, `args` last so they win. Its DHT routing table is kept with
//! the unfinished fetches rather than in the user's own aria2 folder.
//!
//! The command line is any user's to see (`ps`), so an option of `args`
//! that carries a login, a password, a header or an address that may
//! hold them ([`crate::secret::ARIA2C`]) goes to a config file of
//! the run's own instead, its owner's alone ([`crate::atomic`]), named by `--conf-path`
//! in place of `--no-conf`: aria2c then reads that file and no other. aria2c reads
//! the file's options before the command line's, but muman sets none of
//! these, and a `header` there adds to those given elsewhere, as on the
//! command line. Its lines are `name=value`, the name whole and the
//! value trimmed at both ends, so a value holding a control character
//! or a space at either end is refused, and an option given in part, as
//! `--http-pass`, which aria2c takes for the one it begins, is named
//! whole; one beginning several such options' names, which aria2c
//! refuses, is refused before aria2c runs, its value on no command line.
//! Every other option stays on the command line: which
//! take a value of the next argument, and what each short option names,
//! only aria2c's own table says.
//!
//! aria2c names the address an error concerns, a tracker's announce URL
//! among them, and a private tracker's holds the user's passkey; an
//! error is said and recorded in the state, so an address in one keeps
//! its scheme and host alone (`error_of`). An error is a line of
//! aria2c's log alone, which begins with its date, time and level, as
//! `12/15 13:07:58 [ERROR]`: a summary's `FILE:` line and a row of the
//! results show a magnet link's `dn` as it is, `[ERROR]` and line breaks
//! and all, but a name's `/` as `-`, so no line of a name begins so.
//!
//! A run fetches several torrents, as `add` fetches all it is given in
//! one and a sync all it fetches again, each a download of its own in the
//! run's input file (`--input-file`), with its own folder, files and GID;
//! what all share stays on the command line. One aria2c keeps one routing
//! table and listens on one port, which several would fight over, as a
//! fixed `--listen-port` in `args` would make them, and torrents no peer
//! seeds stall side by side, [`AT_ONCE`] at a time, rather than one after
//! another. aria2c's exit says only its last error, so how each torrent
//! ended is read from its row of the results, which names it by the first
//! six digits of its GID: the n-th download's GID begins with n. Its
//! error lines name a connection, not a torrent, so torrents failing side
//! by side are said to, with every error listed once.
//!
//! The input file reads a line break in a value as an option of its own
//! and a leading `#` as a comment, so a value holding a control
//! character, or a space at either end, is refused rather than handed
//! on, and a file is written under its index with its extension only
//! where that is letters and digits: a torrent names its files as it
//! likes, and a name that wrote a `dir=` line would write anywhere.
//!
//! A magnet link names a torrent without its metainfo, which aria2c asks
//! its peers for first (`--bt-metadata-only`), saving it beside the
//! unfinished fetches as `<v1 hash>.torrent`; muman then reads and keeps
//! it as a `.torrent` file given to `add` is kept. A link of a torrent
//! whose metainfo the store keeps already is read from there, no peer
//! asked.
//!
//! A fetch selects the files muman takes ([`crate::torrent::selected`])
//! by their place in the torrent, and names each `files/<place>.<ext>`
//! in a folder of the torrent's hash under `partial/torrent`
//! (`--index-out`), so aria2c never writes a path the torrent names,
//! which may not suit this system, and a fetch interrupted resumes at the
//! same paths, its pieces checked again (`--check-integrity`). Pieces
//! overlap the files next to a selected one, which aria2c writes in part,
//! kept beside it until every file is placed, so its pieces can be checked
//! again. A file aria2c has not finished may have holes where pieces came
//! out of order, whatever its size, and aria2c's word that a run finished
//! is not taken either, as one that exits saying nothing gives it: a file
//! is placed only once every piece it spans checks against its metainfo
//! ([`crate::torrent::checks`]), read once more after aria2c's own check,
//! and the rest stays to resume. One piece that never checks, as
//! archive.org's torrents hold of a file changed since, keeps the rest of
//! the torrent from no one.
//!
//! A fetch that places every file it asked for clears what it wrote, the
//! files sharing a piece with them among it, then the torrent's folder
//! once nothing is left in it. A file another fetch of the torrent left
//! unfinished stays, as an `add` or a sync whose fetch stalled leaves
//! one, with each file sharing a piece with it, so its pieces check whole
//! when it resumes, until `[torrent] keep_partial` clears them: a song,
//! or what one brings, that the store lacks and the folder held before
//! the fetch ran. It is looked for among all the folder holds, not only
//! beside the files fetched: a file the fetch wrote for a piece it shares
//! with one of them may share another with an unfinished file past it.
//! One the store holds, as a damaged copy fetched again is, is not told
//! from a copy made to check a piece, and begins again from the store's
//! copy.
//!
//! Each second aria2c says how far each download has got, as
//! `20MiB/40MiB(50%)`: the bytes it has, of how many, and their share.
//! A download whose size is not yet known, as a magnet link's before its
//! metainfo arrives, says no share. One seeding, its files all fetched,
//! says its share ratio instead, uploaded over fetched (`SEED(0.0)`),
//! which muman says as 100%. A run of several says each one's share, or
//! the bytes it has where there is none. Each summary names every
//! download still running, and only those, so one a summary names and
//! the next does not has stopped, stalled or failed: it is said as
//! stopped rather than at the share it last had, unless that was all of
//! it, as a finished download's last readout is.
//!
//! A torrent already downloaded, as another client leaves it, is taken
//! up from its folder ([`take_up`]): each file muman selects, and each
//! file sharing a piece with one, which aria2c needs to check that piece
//! whole, is copied to the path the fetch writes it at, and aria2c checks
//! every piece and fetches only those missing or wrong. One complete and
//! right needs no peer. A link in that folder is followed only to a place
//! inside it, as in any folder given to `add` ([`crate::given`]): the
//! pieces checking, what a link leading out reads could reach the store
//! only if the torrent held it already, but until aria2c fetched the
//! piece again it would wait in the partial downloads, as long as
//! `[torrent] keep_partial` keeps them.
//!
//! A listed file gone from the store is fetched again by `sync` (`due`,
//! [`fetch_due`]), beside yt-dlp's fetches, with the lyrics and pictures
//! it brings: from the torrent's metainfo where the store keeps it, else
//! from a magnet link of its hash and the trackers the song list records,
//! its metainfo asked of its peers and kept again. Files of the torrent
//! no song lists are not fetched again, so what `purge` deleted stays
//! deleted. One that failed lately waits, as a missing video does.
//!
//! A listed file found damaged, cut off or missing audio as a disk or a
//! copy leaves it, or holding other audio than its song was built from,
//! which a torrent's file never may, is fetched again as a damaged download is, at once and
//! then less often (`state::Failure::due`). Its damaged copy, and
//! the files sharing a piece with it, are copied in as a download taken
//! up is, so aria2c fetches only the pieces that do not check; the whole
//! copy then takes the damaged one's place. A file whose every piece
//! checks holds its torrent's own bytes, damaged on every peer alike, and
//! is not fetched at all (`state::Step::Mend`). Where a piece
//! reaches into a file the store lacks, aria2c's check settles it: a file
//! it brings back as the store holds it, byte for byte, is left as it
//! was and noted the same way.
//!
//! A fetch with no byte arriving for `[torrent] stall` stops, aria2c
//! reporting it unfinished, as a torrent no peer seeds leaves it; it is
//! a failure a later sync tries again, or, for a torrent `add` was
//! given, that `add` resumes when given it again. aria2c reports each tracker it
//! cannot reach as an error, as a torrent's dead trackers make it while
//! others serve; these are said only when the fetch fails.
//!
//! How aria2c finds and serves peers is left at its defaults (`common`
//! sets none of it): the IPv4 DHT and peer exchange on, as a torrent
//! whose trackers are gone has no other way to its peers, listening on
//! TCP and UDP ports between 6881 and 6999, uploading at no limit while
//! it fetches, and seeding for `[torrent] seed_time` or to a share ratio
//! of 1.0, whichever comes first. `[torrent] args` changes any of these;
//! the configuration docs say what each shares.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;

use crate::runner::{Line, Runner};
use crate::source::{SourceKey, TorrentKey};
use crate::torrent::{File, Magnet, Metainfo};
use crate::units::serde_as;

/// How aria2c fetches a torrent's files.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Torrent {
    /// More arguments for every aria2c run, as a port range or a speed
    /// limit.
    pub args: Vec<String>,
    /// How long a fetch waits with no byte arriving before it fails, to
    /// be tried again by a later sync.
    #[serde(deserialize_with = "serde_as::duration")]
    pub stall: std::time::Duration,
    /// How long a fetched torrent is seeded before the run goes on.
    #[serde(deserialize_with = "serde_as::duration")]
    pub seed_time: std::time::Duration,
    /// How long an unfinished fetch is kept to resume.
    #[serde(deserialize_with = "serde_as::duration")]
    pub keep_partial: std::time::Duration,
}

impl Default for Torrent {
    fn default() -> Self {
        Self {
            args: Vec::new(),
            stall: std::time::Duration::from_secs(10 * 60),
            seed_time: std::time::Duration::ZERO,
            keep_partial: crate::units::Time::days(30).duration(),
        }
    }
}

/// Where aria2c runs and how.
#[derive(Debug, Clone, Copy)]
pub struct Places<'a> {
    /// The torrents' folder in the store.
    pub store: &'a Path,
    /// Where unfinished fetches wait, a folder for each torrent.
    pub partial: &'a Path,
    pub options: &'a Torrent,
}

/// The most torrents one run fetches at once; the rest wait their turn.
/// Each opens connections to its own peers, and many at once can run
/// into a system's limit on open files.
pub const AT_ONCE: usize = 8;

/// How a readout of a download that seeds begins, its share ratio after.
const SEEDING: &str = "SEED(";

/// How each of aria2c's summaries begins.
const SUMMARY: &str = "*** Download Progress Summary";

/// How one download of a run ended, as its row of aria2c's results says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ended {
    Finished,
    /// Left unfinished, as a stall leaves it.
    Unfinished,
    Failed,
}

/// What one aria2c run said beyond its exit.
#[derive(Debug, Default)]
struct Said {
    /// Each download's end, by the six digits its row names its GID by.
    ended: BTreeMap<String, Ended>,
    errors: Vec<String>,
}

/// One download of a run, as aria2c's input file names it: what it
/// fetches, then the options it alone takes.
#[derive(Debug)]
struct Entry {
    uri: OsString,
    options: Vec<(&'static str, OsString)>,
}

/// The GID of the `n`-th download of a run, from 0, whose first six
/// digits, all aria2c's results name it by, are `n + 1`: all zeros is
/// no GID.
fn gid(n: usize) -> String {
    format!("{:06x}{:010x}", n + 1, 0)
}

/// What aria2c's results name the `n`-th download of a run by.
fn short_gid(n: usize) -> String {
    gid(n)[..6].to_string()
}

/// `value` as the bytes aria2c reads from its input file: a path as the
/// system spells it, in UTF-8 on Windows, as aria2c reads it there.
fn input_bytes(value: &OsStr) -> Result<&[u8]> {
    ensure!(
        !cfg!(windows) || value.to_str().is_some(),
        "{} is not Unicode, as aria2c reads it on Windows",
        value.to_string_lossy()
    );
    let bytes = value.as_encoded_bytes();
    let control = bytes.iter().any(u8::is_ascii_control);
    let padded = bytes.first().is_some_and(u8::is_ascii_whitespace)
        || bytes.last().is_some_and(u8::is_ascii_whitespace);
    ensure!(
        !control && !padded,
        "{:?} cannot be handed to aria2c: its input file would read it as more than it is",
        value.to_string_lossy()
    );
    Ok(bytes)
}

/// aria2c's input file of `entries`, each given the GID of its place.
fn input_file(entries: &[Entry]) -> Result<Vec<u8>> {
    let mut text = Vec::new();
    for (n, entry) in entries.iter().enumerate() {
        let uri = input_bytes(&entry.uri)?;
        ensure!(
            !uri.starts_with(b"#"),
            "{} cannot be handed to aria2c: its input file would read it as a comment",
            entry.uri.to_string_lossy()
        );
        text.extend(uri);
        text.push(b'\n');
        let gid = ("gid", OsString::from(gid(n)));
        for (name, value) in std::iter::once(&gid).chain(&entry.options) {
            text.extend(b"  ");
            text.extend(name.as_bytes());
            text.push(b'=');
            text.extend(input_bytes(value)?);
            text.push(b'\n');
        }
    }
    Ok(text)
}

/// The config file of a run's [`crate::secret::ARIA2C`] options, beside
/// its input file.
const CONF: &str = "aria2.conf";

/// An option of `[torrent] args` that holds a secret, with its value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Secret<'a> {
    /// The option as given, as `--http-pass`.
    given: &'a str,
    /// Its name whole, as `http-passwd`; none when the one given begins
    /// several's, which aria2c refuses.
    name: Option<&'static str>,
    value: &'a str,
}

/// `[torrent] args` apart: those for the command line, and each option
/// of [`crate::secret::ARIA2C`] with its value, as `--name=value` or
/// `--name value` give it, the name whole or in part.
fn secrets_apart(args: &[String]) -> (Vec<OsString>, Vec<Secret<'_>>) {
    let (mut kept, mut secret) = (Vec::new(), Vec::new());
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let Some(given) = crate::secret::ARIA2C.given(arg) else {
            kept.push(arg.into());
            continue;
        };
        let name = given.option.map(|o| o.trim_start_matches('-'));
        match given.joined {
            Some(at) => secret.push(Secret {
                given: arg[..at].trim_end_matches('='),
                name,
                value: &arg[at..],
            }),
            None => match args.next() {
                Some(value) => secret.push(Secret {
                    given: arg,
                    name,
                    value,
                }),
                None => kept.push(arg.into()),
            },
        }
    }
    (kept, secret)
}

/// The config file of `secret`, one `name=value` a line. aria2c reads a
/// line break as the next option and trims the value's ends, so a value
/// holding a control character or a space at either end is refused.
fn conf_file(secret: &[Secret<'_>]) -> Result<Vec<u8>> {
    let mut text = Vec::new();
    for Secret { given, name, value } in secret {
        let Some(name) = name else {
            bail!(
                "[torrent] args: {given} begins the names of several of aria2c's options, which \
                 aria2c refuses; write the one meant whole"
            );
        };
        let plain = !value.bytes().any(|b| b.is_ascii_control()) && value.trim() == *value;
        ensure!(
            plain,
            "[torrent] args: the value of --{name} cannot be handed to aria2c, as its config \
             file would read it as other than it is"
        );
        text.extend(format!("{name}={value}\n").into_bytes());
    }
    Ok(text)
}

/// The arguments every aria2c run of `downloads` takes, its input file
/// at `input`.
fn common(places: &Places<'_>, downloads: usize, input: &Path) -> Vec<OsString> {
    let flag = |name: &str, value: &Path| {
        let mut arg = OsString::from(format!("--{name}="));
        arg.push(value);
        arg
    };
    let (args, secret) = secrets_apart(&places.options.args);
    // --conf-path names the one config file read, so a personal one is
    // still not.
    let conf = if secret.is_empty() {
        "--no-conf=true".into()
    } else {
        flag("conf-path", &input.with_file_name(CONF))
    };
    let mut cmd: Vec<OsString> = vec![
        "aria2c".into(),
        conf,
        "--console-log-level=warn".into(),
        "--summary-interval=1".into(),
        "--show-console-readout=false".into(),
        "--enable-color=false".into(),
        "--download-result=full".into(),
        "--auto-file-renaming=false".into(),
        "--allow-overwrite=true".into(),
        "--file-allocation=none".into(),
        // A muman killed outright, as no signal handler sees, takes it along.
        format!("--stop-with-process={}", std::process::id()).into(),
        format!("--bt-stop-timeout={}", places.options.stall.as_secs()).into(),
        format!(
            "--seed-time={}",
            places.options.seed_time.as_secs_f64() / 60.0
        )
        .into(),
        format!("--max-concurrent-downloads={}", downloads.clamp(1, AT_ONCE)).into(),
        flag("dht-file-path", &places.partial.join("dht.dat")),
        flag("dht-file-path6", &places.partial.join("dht6.dat")),
    ];
    cmd.extend(args);
    cmd
}

/// The run that asks the peers of each of `links`, magnet links, for
/// its torrent's metainfo, reading them from `input`.
#[must_use]
pub fn metainfo_command(places: &Places<'_>, links: usize, input: &Path) -> Vec<OsString> {
    let mut cmd = common(places, links, input);
    let mut dir = OsString::from("--dir=");
    dir.push(places.partial);
    cmd.push(dir);
    cmd.push("--bt-metadata-only=true".into());
    cmd.push("--bt-save-metadata=true".into());
    cmd.push(input_arg(input));
    cmd
}

fn input_arg(input: &Path) -> OsString {
    let mut arg = OsString::from("--input-file=");
    arg.push(input);
    arg
}

/// The folder of a torrent's folder its files are written in.
const FILES: &str = "files";

/// Where a selected file is written while it is fetched, in its
/// torrent's folder: by its place, with its extension where that is
/// letters and digits alone, as a torrent may name its files anything.
#[must_use]
pub fn index_path(file: &File) -> PathBuf {
    let ext = file
        .path
        .extension()
        .and_then(|e| e.to_str())
        .filter(|e| !e.is_empty() && e.bytes().all(|b| b.is_ascii_alphanumeric()));
    let name = match ext {
        Some(ext) => format!("{}.{ext}", file.index),
        None => file.index.to_string(),
    };
    Path::new(FILES).join(name)
}

/// The download that fetches `files` of the torrent whose metainfo is
/// at `metainfo` into `dir`, the files of `beside` written where
/// [`take_up`] copies them, so the pieces they share with `files` check
/// whole.
fn fetch_entry(metainfo: &Path, dir: &Path, files: &[&File], beside: &[&File]) -> Entry {
    let select: Vec<String> = files.iter().map(|f| f.index.to_string()).collect();
    let mut options = vec![
        ("dir", dir.as_os_str().to_os_string()),
        ("select-file", select.join(",").into()),
    ];
    for file in files.iter().chain(beside) {
        let mut value = OsString::from(format!("{}=", file.index));
        value.push(index_path(file));
        options.push(("index-out", value));
    }
    Entry {
        uri: metainfo.as_os_str().to_os_string(),
        options,
    }
}

/// The run that fetches `downloads` torrents' files, reading them from
/// `input`.
#[must_use]
pub fn fetch_command(places: &Places<'_>, downloads: usize, input: &Path) -> Vec<OsString> {
    let mut cmd = common(places, downloads, input);
    cmd.extend(["--continue=true".into(), "--check-integrity=true".into()]);
    cmd.push(input_arg(input));
    cmd
}

/// Run `cmd` over `entries`, written to an input file in a scratch
/// folder of the run's, which a run stopped partway leaves for the next
/// to clear, `labels` naming each on `step`: how each ended, and the
/// errors aria2c reported.
// Writes the input file of a run, in scratch.
#[expect(clippy::disallowed_methods)]
fn run<R: Runner>(
    runner: &R,
    places: &Places<'_>,
    cmd: impl FnOnce(&Path) -> Vec<OsString>,
    entries: &[Entry],
    labels: &[String],
    step: &crate::progress::Step,
) -> Result<(Vec<Ended>, Vec<String>)> {
    let text = input_file(entries)?;
    let conf = conf_file(&secrets_apart(&places.options.args).1)?;
    std::fs::create_dir_all(places.partial)
        .with_context(|| format!("creating {}", places.partial.display()))?;
    let scratch = crate::atomic::Scratch::new()?;
    let input = scratch.path().join("input.txt");
    std::fs::write(&input, &text).with_context(|| format!("writing {}", input.display()))?;
    if !conf.is_empty() {
        crate::atomic::private_file(&input.with_file_name(CONF), &conf)?;
    }
    let (ok, said) = stream(runner, &cmd(&input), step, labels)?;
    let ended = (0..entries.len())
        .map(|n| match said.ended.get(&short_gid(n)) {
            Some(ended) => *ended,
            None if ok => Ended::Finished,
            None => Ended::Failed,
        })
        .collect();
    Ok((ended, said.errors))
}

/// Run `cmd`, its progress noted on `step`, each download named by its
/// label in `labels`: whether it exited successfully, and what it said.
fn stream<R: Runner>(
    runner: &R,
    cmd: &[OsString],
    step: &crate::progress::Step,
    labels: &[String],
) -> Result<(bool, Said)> {
    let mut said = Said::default();
    let mut results = false;
    let mut readouts = Readouts::default();
    let ok = runner.stream(cmd, &mut |line| {
        let text = match line {
            Line::Out(t) | Line::Err(t) => t.trim(),
        };
        if text.starts_with("Download Results:") {
            results = true;
        } else if results && text.contains('|') {
            let mut fields = text.split('|').map(str::trim);
            let (Some(gid), Some(stat)) = (fields.next(), fields.next()) else {
                return;
            };
            let ended = match stat {
                "OK" => Ended::Finished,
                "INPR" => Ended::Unfinished,
                "ERR" | "RM" => Ended::Failed,
                _ => return,
            };
            said.ended.insert(gid.to_string(), ended);
        } else if readouts.read(text) {
            step.note(&format!("aria2c: {}", readouts.said(labels)));
        } else if let Some(error) = error_of(text)
            && !said.errors.contains(&error)
        {
            said.errors.push(error);
        }
    })?;
    Ok((ok, said))
}

/// What a run's summaries have said of its downloads, each by its short
/// GID.
#[derive(Debug, Default)]
struct Readouts {
    /// The last readout of each download a summary has named.
    last: BTreeMap<String, String>,
    /// The downloads the summary being read has named so far.
    named: BTreeSet<String>,
    /// The downloads a summary named and a later one did not.
    stopped: BTreeSet<String>,
}

impl Readouts {
    /// Read `line` of aria2c's: whether it changed what the run has got
    /// to.
    fn read(&mut self, line: &str) -> bool {
        if line.starts_with(SUMMARY) {
            let gone: Vec<String> = self
                .last
                .keys()
                .filter(|gid| !self.named.contains(*gid) && !self.stopped.contains(*gid))
                .cloned()
                .collect();
            self.named.clear();
            self.stopped.extend(gone.iter().cloned());
            return !gone.is_empty();
        }
        let Some((gid, readout)) = line.strip_prefix("[#").and_then(|r| r.split_once(' ')) else {
            return false;
        };
        self.last
            .insert(gid.to_string(), readout.trim_end_matches(']').to_string());
        self.named.insert(gid.to_string());
        self.stopped.remove(gid);
        true
    }

    /// What the readouts say of the run, `labels` naming each download:
    /// the one download's whole, or each one's share done by its label.
    fn said(&self, labels: &[String]) -> String {
        if labels.len() < 2 {
            return self
                .last
                .keys()
                .next()
                .map_or_else(String::new, |gid| self.of(gid, whole));
        }
        self.last
            .keys()
            .map(|gid| {
                let label = (0..labels.len())
                    .find(|&n| short_gid(n) == *gid)
                    .map_or(gid.as_str(), |n| labels[n].as_str());
                format!("{label} {}", self.of(gid, |r| share_done(r).to_string()))
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// What `say` says of the last readout of `gid`, or, of a download
    /// stopped short of all done, that it stopped.
    fn of(&self, gid: &str, say: impl Fn(&str) -> String) -> String {
        let readout = &self.last[gid];
        if self.stopped.contains(gid) && share_done(readout) != "100%" {
            return "stopped".to_string();
        }
        say(readout)
    }
}

/// How much of its download `readout` says is done, by its first field:
/// the share of a known size, all of it while seeding, else the bytes
/// arrived.
fn share_done(readout: &str) -> &str {
    let size = readout.split(' ').next().unwrap_or(readout);
    if size.starts_with(SEEDING) {
        return "100%";
    }
    size.split_once('(')
        .and_then(|(_, share)| share.strip_suffix(')'))
        .unwrap_or_else(|| size.split_once('/').map_or(size, |(done, _)| done))
}

/// `readout` as said of a run's one download, a seeding one as all done.
fn whole(readout: &str) -> String {
    match readout
        .strip_prefix(SEEDING)
        .and_then(|r| r.split_once(')'))
    {
        Some((_, rest)) => format!("100%{rest}"),
        None => readout.to_string(),
    }
}

/// What an error or warning of aria2c's log says, without its date, time
/// and connection number, each address in it cut to its scheme and host;
/// none for a line of anything else.
fn error_of(line: &str) -> Option<String> {
    static LOGGED: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"^[0-9]{2}/[0-9]{2} [0-9]{2}:[0-9]{2}:[0-9]{2} \[(?:ERROR|WARN)\] (.*)$")
            .expect("valid")
    });
    let rest = LOGGED.captures(line)?.get(1)?.as_str().trim();
    let rest = rest
        .strip_prefix("CUID#")
        .and_then(|r| r.split_once(" - "))
        .map_or(rest, |(_, r)| r);
    Some(without_paths(rest.trim()))
}

/// `text`, each `scheme://` address in it cut to its scheme and host, its
/// login ([`crate::secret::credentials`]), path and query, where a
/// private tracker's passkey is, left out.
fn without_paths(text: &str) -> String {
    static ADDRESS: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"([A-Za-z][A-Za-z0-9+.-]*://)([^/?#\s]*)([/?#]\S*)?").expect("valid")
    });
    let text = crate::secret::credentials(text, |_| String::new());
    ADDRESS
        .replace_all(&text, |c: &regex::Captures<'_>| {
            let cut = if c.get(3).is_some() { "/…" } else { "" };
            format!("{}{}{cut}", &c[1], &c[2])
        })
        .into_owned()
}

/// Why a fetch of a torrent's files did not bring them all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// Nothing arrived for `[torrent] stall`; what did waits to resume.
    Stalled(std::time::Duration),
    /// aria2c ended it in an error: the one it reported, or, of several
    /// downloads failing at once, how many.
    Aria2c(Option<String>, usize),
    /// A torrent of `BitTorrent` v2 alone, which aria2c cannot fetch.
    V2Only,
    /// Files aria2c finished that the store could not take, and why.
    Unplaced(Vec<String>),
}

impl Failure {
    /// Whether giving the torrent to `add` again may bring the rest.
    #[must_use]
    pub fn resumes(&self) -> bool {
        matches!(self, Self::Stalled(_) | Self::Aria2c(..))
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Stalled(stall) => write!(
                f,
                "no peer sent anything for {}; what arrived waits to be resumed",
                crate::units::Time(stall.as_millis() as i64).exact()
            ),
            Self::Aria2c(Some(e), 1) => write!(f, "aria2c: {e}"),
            Self::Aria2c(Some(_), failed) => {
                write!(
                    f,
                    "aria2c failed on {failed} torrents at once; its errors are above"
                )
            }
            Self::Aria2c(None, _) => write!(f, "aria2c failed"),
            Self::V2Only => write!(
                f,
                "a v2 torrent alone, and no fetcher here reads v2 torrents"
            ),
            Self::Unplaced(why) => write!(f, "{}", why.join("; ")),
        }
    }
}

/// Why a download that ended as `ended` failed, `errors` what the run
/// reported and `failed` how many of its downloads ended in an error.
fn failure(places: &Places<'_>, ended: Ended, errors: &[String], failed: usize) -> Failure {
    if ended == Ended::Unfinished {
        return Failure::Stalled(places.options.stall);
    }
    Failure::Aria2c(errors.last().cloned(), failed)
}

/// Say each of `errors` once, where any download of a run failed.
fn warn<W: Write>(out: &mut W, ended: &[Ended], errors: &[String]) -> Result<()> {
    if ended.iter().any(|e| *e != Ended::Finished) {
        for e in errors {
            crate::ui::warning(out, &format!("aria2c: {e}"))?;
        }
    }
    Ok(())
}

/// The metainfo of the torrent each of `magnets` names, from its peers,
/// in one run: its bytes, or why they did not arrive.
// Drops the metainfo a magnet link's peers sent, once read.
#[expect(clippy::disallowed_methods)]
pub fn metainfos<R: Runner, W: Write>(
    runner: &R,
    out: &mut W,
    places: &Places<'_>,
    magnets: &[&Magnet],
) -> Result<Vec<Result<Vec<u8>, String>>> {
    let label = |m: &Magnet| {
        m.name.as_deref().map_or_else(
            || m.hash().to_string(),
            |n| crate::ui::inline(n).into_owned(),
        )
    };
    let mut asked: Vec<&Magnet> = Vec::new();
    for magnet in magnets {
        if magnet.v1.is_some() && !asked.iter().any(|a| a.v1 == magnet.v1) {
            asked.push(magnet);
        }
    }
    let mut ended = Vec::new();
    let mut errors = Vec::new();
    if !asked.is_empty() {
        let entries: Vec<Entry> = asked
            .iter()
            .map(|m| Entry {
                uri: m.link().into(),
                options: Vec::new(),
            })
            .collect();
        let labels: Vec<String> = asked.iter().map(|m| label(m)).collect();
        let step = crate::progress::step_beneath("Fetching metainfo", None);
        (ended, errors) = run(
            runner,
            places,
            |input| metainfo_command(places, entries.len(), input),
            &entries,
            &labels,
            &step,
        )?;
        warn(out, &ended, &errors)?;
    }
    let failed = ended.iter().filter(|e| **e == Ended::Failed).count();
    let found = magnets
        .iter()
        .map(|magnet| {
            let Some(v1) = &magnet.v1 else {
                return Err(format!(
                    "{} names a v2 torrent alone, and no fetcher here reads v2 torrents",
                    label(magnet)
                ));
            };
            let n = asked.iter().position(|a| a.v1.as_ref() == Some(v1));
            let ended = n.map_or(Ended::Failed, |n| ended[n]);
            let saved = places.partial.join(format!("{v1}.torrent"));
            let bytes = (ended == Ended::Finished)
                .then(|| std::fs::read(&saved).ok())
                .flatten();
            bytes.ok_or_else(|| {
                format!(
                    "the metainfo of {} did not arrive: {}",
                    label(magnet),
                    failure(places, ended, &errors, failed)
                )
            })
        })
        .collect();
    for v1 in asked.iter().filter_map(|m| m.v1.as_ref()) {
        let _ = std::fs::remove_file(places.partial.join(format!("{v1}.torrent")));
    }
    Ok(found)
}

/// The metainfo of the torrent `magnet` names, from its peers.
pub fn metainfo_of<R: Runner, W: Write>(
    runner: &R,
    out: &mut W,
    places: &Places<'_>,
    magnet: &Magnet,
) -> Result<Vec<u8>> {
    metainfos(runner, out, places, &[magnet])?
        .pop()
        .unwrap_or_else(|| Err("aria2c failed".to_string()))
        .map_err(anyhow::Error::msg)
}

/// What a fetch of a torrent's files brought.
#[derive(Debug, Default)]
pub struct Fetched {
    /// The key of each file placed in the store.
    pub arrived: Vec<SourceKey>,
    /// Of `arrived`, each whose bytes the store held already, left as it
    /// was: a damaged copy fetched again that its torrent holds so.
    pub same: Vec<SourceKey>,
    /// Why the fetch did not bring every file, where it did not.
    pub failure: Option<Failure>,
}

/// The files of one torrent a fetch asks for.
#[derive(Debug, Clone)]
pub struct Wanted<'a> {
    /// Its metainfo, which the store keeps.
    pub meta: &'a Metainfo,
    pub files: Vec<&'a File>,
}

/// Fetch the files each of `wanted` names, in one run, and place each
/// at its key's place: what each brought, in order. Each torrent is
/// named once.
pub fn fetch_all<R: Runner, W: Write>(
    runner: &R,
    out: &mut W,
    places: &Places<'_>,
    wanted: &[Wanted<'_>],
) -> Result<Vec<Fetched>> {
    let mut fetched: Vec<Fetched> = wanted.iter().map(|_| Fetched::default()).collect();
    let mut asked = Vec::new();
    for (n, w) in wanted.iter().enumerate() {
        ensure!(
            !wanted[..n].iter().any(|o| o.meta.hash() == w.meta.hash()),
            "{} is asked for twice in one fetch",
            w.meta.name
        );
        if !w.meta.fetchable() {
            fetched[n].failure = Some(Failure::V2Only);
        } else if !w.files.is_empty() {
            asked.push(n);
        }
    }
    if asked.is_empty() {
        return Ok(fetched);
    }
    let mut entries = Vec::new();
    let mut besides = Vec::new();
    for &n in &asked {
        let meta = wanted[n].meta;
        let dir = places.partial.join(meta.hash());
        std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
        let beside = crate::torrent::sharing(meta, &wanted[n].files);
        let metainfo = crate::store::metainfo_path(places.store, meta.hash());
        entries.push(fetch_entry(&metainfo, &dir, &wanted[n].files, &beside));
        let left = unfinished(places, meta, &wanted[n].files);
        besides.push((beside, left));
    }
    let labels: Vec<String> = asked.iter().map(|&n| wanted[n].meta.name.clone()).collect();
    let step = crate::progress::step_beneath("Fetching torrents", None);
    let (ended, errors) = run(
        runner,
        places,
        |input| fetch_command(places, entries.len(), input),
        &entries,
        &labels,
        &step,
    )?;
    drop(step);
    warn(out, &ended, &errors)?;
    let failed = ended.iter().filter(|e| **e == Ended::Failed).count();
    for ((&n, ended), (beside, left)) in asked.iter().zip(ended).zip(&besides) {
        fetched[n] = if ended == Ended::Finished {
            place(out, places, &wanted[n], (beside, left))?
        } else {
            Fetched {
                failure: Some(failure(places, ended, &errors, failed)),
                ..place_checked(places, &wanted[n])
            }
        };
    }
    Ok(fetched)
}

/// The files of `meta` another fetch left unfinished, as an `add` whose
/// fetch stalled leaves one, to be resumed: of all the torrent's folder
/// holds, wherever each lies, a song or what one brings that the store
/// lacks, but those of `asked`, which this fetch finishes.
fn unfinished<'m>(places: &Places<'_>, meta: &'m Metainfo, asked: &[&File]) -> Vec<&'m File> {
    let asked: HashSet<usize> = asked.iter().map(|f| f.index).collect();
    let held: Vec<&File> = in_folder(&places.partial.join(meta.hash()), meta)
        .into_iter()
        .filter(|f| match meta.key(f) {
            SourceKey::Torrent(key) => {
                !asked.contains(&f.index)
                    && !crate::store::torrent_path(places.store, &key).is_file()
            }
            _ => false,
        })
        .collect();
    if held.is_empty() {
        return held;
    }
    let selected: HashSet<usize> = (crate::torrent::selected(meta).into_iter())
        .map(|f| f.index)
        .collect();
    held.into_iter()
        .filter(|f| selected.contains(&f.index))
        .collect()
}

/// The files of `meta` that `dir`, its folder of unfinished fetches,
/// holds at their [`index_path`], read from one listing of the folder
/// rather than looked for one by one among the torrent's.
fn in_folder<'m>(dir: &Path, meta: &'m Metainfo) -> Vec<&'m File> {
    let Ok(listed) = std::fs::read_dir(dir.join(FILES)) else {
        return Vec::new();
    };
    listed
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let name = entry.file_name();
            let index: usize = name.to_str()?.split('.').next()?.parse().ok()?;
            let at = (meta.files)
                .binary_search_by_key(&index, |f| f.index)
                .ok()?;
            let file = &meta.files[at];
            let named = index_path(file).file_name() == Some(name.as_os_str());
            (named && entry.path().is_file()).then_some(file)
        })
        .collect()
}

/// Place each file of `wanted` a finished fetch wrote at its key's
/// place, but one whose pieces do not all check, which stays to be
/// fetched again. Once every one is placed, what the fetch wrote goes,
/// the files of `beside` sharing a piece with them among it, but for
/// those of `left`, which another fetch left unfinished, and what they
/// need ([`clear`]).
fn place<W: Write>(
    out: &mut W,
    places: &Places<'_>,
    wanted: &Wanted<'_>,
    (beside, left): (&[&File], &[&File]),
) -> Result<Fetched> {
    let meta = wanted.meta;
    let dir = places.partial.join(meta.hash());
    let at = |f: &File| dir.join(index_path(f));
    // Each is checked before any moves: a piece may span the next.
    let whole: Vec<bool> = (wanted.files.iter())
        .map(|f| crate::torrent::checks(meta, f, at))
        .collect();
    let mut fetched = Fetched::default();
    let mut unplaced = Vec::new();
    for (file, whole) in wanted.files.iter().zip(whole) {
        let from = at(file);
        let SourceKey::Torrent(key) = meta.key(file) else {
            continue;
        };
        if !from.is_file() {
            crate::ui::warning(
                out,
                &format!("aria2c finished without {}", file.path.display()),
            )?;
            continue;
        }
        if !whole {
            unplaced.push(format!(
                "aria2c finished {}, but its pieces do not check",
                file.path.display()
            ));
            continue;
        }
        if let Err(e) = put(places, key, &from, &mut fetched) {
            unplaced.push(format!("{e:#}"));
        }
    }
    // A file the store could not take stays to be placed by a later run.
    if unplaced.is_empty() {
        let wrote: Vec<&File> = wanted.files.iter().chain(beside).copied().collect();
        clear(&dir, meta, &wrote, left);
    }
    fetched.failure = (!unplaced.is_empty()).then_some(Failure::Unplaced(unplaced));
    Ok(fetched)
}

/// Remove from `dir`, the folder of `meta`'s unfinished fetches, each of
/// `wrote` but a file of `left`, which another fetch left unfinished, or
/// one sharing a piece with it, so that fetch resumes with its pieces
/// checked whole; then the folder, once nothing is left in it. What stays
/// waits as long as `[torrent] keep_partial` keeps it.
// Removes what a fetch wrote once its files are placed.
#[expect(clippy::disallowed_methods)]
fn clear(dir: &Path, meta: &Metainfo, wrote: &[&File], left: &[&File]) {
    let kept: HashSet<usize> = (left.iter().copied())
        .chain(crate::torrent::sharing(meta, left))
        .map(|f| f.index)
        .collect();
    for file in wrote.iter().filter(|f| !kept.contains(&f.index)) {
        let _ = std::fs::remove_file(dir.join(index_path(file)));
    }
    let _ = std::fs::remove_dir(dir.join(FILES));
    let _ = std::fs::remove_dir(dir);
}

/// Place the file at `from` at `key`'s place, adding it to `fetched`'s
/// arrivals, unless the store holds the same bytes there already: that
/// file is left as it was, so it is not measured again.
fn put(places: &Places<'_>, key: TorrentKey, from: &Path, fetched: &mut Fetched) -> Result<()> {
    if same_bytes(from, &crate::store::torrent_path(places.store, &key)) {
        fetched.same.push(SourceKey::Torrent(key.clone()));
    } else {
        crate::store::place_torrent(places.store, &key, from)?;
    }
    fetched.arrived.push(SourceKey::Torrent(key));
    Ok(())
}

/// Whether the files at `a` and `b` hold the same bytes, read a chunk at
/// a time.
fn same_bytes(a: &Path, b: &Path) -> bool {
    use std::io::Read as _;
    const CHUNK: usize = 1 << 16;
    let open = |p: &Path| {
        let file = std::fs::File::open(p).ok()?;
        let len = file.metadata().ok()?.len();
        Some((file, len))
    };
    let (Some((mut a, len)), Some((mut b, other))) = (open(a), open(b)) else {
        return false;
    };
    if len != other {
        return false;
    }
    let (mut x, mut y) = (vec![0; CHUNK], vec![0; CHUNK]);
    let mut left = len;
    while left > 0 {
        let take = usize::try_from(left).map_or(CHUNK, |n| n.min(CHUNK));
        let read = a.read_exact(&mut x[..take]).is_ok() && b.read_exact(&mut y[..take]).is_ok();
        if !read || x[..take] != y[..take] {
            return false;
        }
        left -= take as u64;
    }
    true
}

/// Place each file of `wanted` an unfinished fetch wrote whole, every
/// piece of it checking, at its key's place, the rest left to resume.
fn place_checked(places: &Places<'_>, wanted: &Wanted<'_>) -> Fetched {
    let meta = wanted.meta;
    let dir = places.partial.join(meta.hash());
    let at = |f: &File| dir.join(index_path(f));
    let whole: Vec<&File> = wanted
        .files
        .iter()
        .copied()
        .filter(|f| crate::torrent::checks(meta, f, at))
        .collect();
    let mut fetched = Fetched::default();
    for file in whole {
        if let SourceKey::Torrent(key) = meta.key(file) {
            let _ = put(places, key, &at(file), &mut fetched);
        }
    }
    fetched
}

/// Fetch `files` of `meta`, whose metainfo the store keeps, and place each
/// at its key's place.
pub fn fetch<R: Runner, W: Write>(
    runner: &R,
    out: &mut W,
    places: &Places<'_>,
    meta: &Metainfo,
    files: &[&File],
) -> Result<Fetched> {
    let wanted = Wanted {
        meta,
        files: files.to_vec(),
    };
    Ok(fetch_all(runner, out, places, &[wanted])?
        .pop()
        .unwrap_or_default())
}

/// Copy what `from`, a folder another client downloaded `meta` into,
/// holds of `files` and the files sharing a piece with them to where a
/// fetch writes each, for aria2c to check and finish: how many were
/// copied. `from` may be the torrent's own folder or the one holding it,
/// or the one file of a torrent of one; a link in it leading out of it is
/// left out and named ([`crate::given`]).
pub fn take_up<W: Write>(
    out: &mut W,
    places: &Places<'_>,
    meta: &Metainfo,
    files: &[&File],
    from: &Path,
) -> Result<usize> {
    let within = crate::given::Folder::new(from);
    let root = meta
        .folder_in(from)
        .filter(|f| f.is_dir())
        .unwrap_or_else(|| from.to_path_buf());
    let dir = places.partial.join(meta.hash());
    let mut copied = 0;
    let mut outside = Vec::new();
    for file in files
        .iter()
        .copied()
        .chain(crate::torrent::sharing(meta, files))
    {
        let at = if root.is_file() {
            root.clone()
        } else if let Some(at) = file.named_in(&root) {
            at
        } else {
            continue;
        };
        if within.leads_out(&at) {
            outside.push(at);
            continue;
        }
        if std::fs::metadata(&at).map(|m| m.len()).ok() != Some(file.length) || !within.holds(&at) {
            continue;
        }
        let to = dir.join(index_path(file));
        std::fs::create_dir_all(to.parent().unwrap_or(&dir))
            .with_context(|| format!("creating {}", dir.display()))?;
        within.copy(&at, &to)?;
        copied += 1;
    }
    outside.sort();
    outside.dedup();
    crate::given::say_outside(from, &outside, out)?;
    Ok(copied)
}

/// Keep the metainfo `bytes` of the torrent of `hash` in the store's
/// torrents' folder, `root`, unless it is kept.
pub fn keep_metainfo(root: &Path, hash: &str, bytes: &[u8]) -> Result<()> {
    std::fs::create_dir_all(root).with_context(|| format!("creating {}", root.display()))?;
    if !crate::store::metainfo_path(root, hash).exists() {
        crate::atomic::write(
            root,
            &crate::atomic::Name::new(format!("{hash}.torrent"))?,
            bytes,
        )?;
    }
    Ok(())
}

/// What a sync's fetch of torrent files again ended in.
#[derive(Debug, Default)]
pub struct Refetched {
    /// Each key that did not arrive, with why.
    pub failed: Vec<(SourceKey, String)>,
    /// Each key fetched back as the store held it, every piece checked: a
    /// damaged copy its torrent holds so.
    pub same: Vec<SourceKey>,
}

/// Fetch the files `by_hash` names of each torrent again, with the
/// lyrics and pictures a `listed` song file of it brings: a run for the
/// metainfo the store lost, asked by what the song list records of each
/// of `torrents`, then one for every torrent's files.
pub fn fetch_due<R: Runner, W: Write>(
    runner: &R,
    out: &mut W,
    places: &Places<'_>,
    (torrents, listed): (
        &BTreeMap<String, crate::torrent::Torrent>,
        &BTreeSet<SourceKey>,
    ),
    by_hash: &BTreeMap<String, Vec<SourceKey>>,
) -> Result<Refetched> {
    let mut failed = Vec::new();
    let lost: Vec<(&String, Magnet)> = by_hash
        .keys()
        .filter(|h| !crate::store::metainfo_path(places.store, h).is_file())
        .map(|h| (h, magnet_of(torrents, h)))
        .collect();
    let magnets: Vec<&Magnet> = lost.iter().map(|(_, m)| m).collect();
    let asked = metainfos(runner, out, places, &magnets)
        .unwrap_or_else(|e| magnets.iter().map(|_| Err(format!("{e:#}"))).collect());
    let mut metas = Vec::new();
    for (hash, keys) in by_hash {
        let found = lost.iter().position(|(h, _)| *h == hash).map(|n| &asked[n]);
        match read_kept(places, hash, found) {
            Ok(meta) => metas.push((meta, keys)),
            Err(e) => fail(out, &mut failed, keys, &format!("{e:#}"))?,
        }
    }
    let mut wanted = Vec::new();
    let mut asking = Vec::new();
    for (meta, keys) in &metas {
        let files = wanted_files(places, listed, meta, keys);
        match repair_from_store(places, meta, &files) {
            Ok(()) => {
                wanted.push(Wanted { meta, files });
                asking.push(*keys);
            }
            Err(e) => fail(out, &mut failed, keys, &format!("{e:#}"))?,
        }
    }
    let fetched = match fetch_all(runner, out, places, &wanted) {
        Ok(fetched) => fetched,
        Err(e) => {
            let keys: Vec<SourceKey> = asking.into_iter().flatten().cloned().collect();
            fail(out, &mut failed, &keys, &format!("{e:#}"))?;
            return Ok(Refetched {
                failed,
                same: Vec::new(),
            });
        }
    };
    let mut same = Vec::new();
    for (keys, fetched) in asking.into_iter().zip(fetched) {
        let (asked, arrived): (HashSet<_>, HashSet<_>) =
            (keys.iter().collect(), fetched.arrived.iter().collect());
        same.extend(fetched.same.into_iter().filter(|k| asked.contains(k)));
        if let Some(why) = fetched.failure {
            let lost: Vec<SourceKey> = keys
                .iter()
                .filter(|k| !arrived.contains(k))
                .cloned()
                .collect();
            fail(out, &mut failed, &lost, &why.to_string())?;
            continue;
        }
        for key in keys.iter().filter(|k| !arrived.contains(k)) {
            failed.push((key.clone(), "aria2c did not finish it".to_string()));
        }
    }
    Ok(Refetched { failed, same })
}

/// Say each of `keys` could not be fetched again, for `why`, and add it
/// to `failed`.
fn fail<W: Write>(
    out: &mut W,
    failed: &mut Vec<(SourceKey, String)>,
    keys: &[SourceKey],
    why: &str,
) -> Result<()> {
    for key in keys {
        crate::ui::error(out, &format!("Could not fetch {key} again: {why}"))?;
        failed.push((key.clone(), why.to_string()));
    }
    Ok(())
}

/// A magnet link of the torrent of `hash`, with what the song list
/// records of it.
fn magnet_of(torrents: &BTreeMap<String, crate::torrent::Torrent>, hash: &str) -> Magnet {
    let recorded = torrents.get(hash).cloned().unwrap_or_default();
    Magnet {
        v1: (hash.len() == crate::torrent::V1_HEX).then(|| hash.to_string()),
        v2: recorded
            .v2
            .clone()
            .or_else(|| (hash.len() == crate::torrent::V2_HEX).then(|| hash.to_string())),
        name: recorded.name.clone(),
        trackers: recorded.trackers,
    }
}

/// The metainfo of the torrent of `hash`: as the store keeps it, else as
/// `asked` of its peers, kept again.
fn read_kept(
    places: &Places<'_>,
    hash: &str,
    asked: Option<&Result<Vec<u8>, String>>,
) -> Result<Metainfo> {
    let kept = crate::store::metainfo_path(places.store, hash);
    let bytes = match asked {
        None => std::fs::read(&kept).with_context(|| format!("reading {}", kept.display()))?,
        Some(Ok(bytes)) => {
            keep_metainfo(places.store, hash, bytes)?;
            bytes.clone()
        }
        Some(Err(why)) => {
            bail!("its metainfo is gone from the store; give its .torrent to `add` again: {why}")
        }
    };
    let meta = Metainfo::read(&bytes)?;
    ensure!(
        meta.hash() == hash,
        "{} is the metainfo of another torrent",
        kept.display()
    );
    Ok(meta)
}

/// The files of `meta` to fetch for `keys`: each, and the lyrics and
/// pictures a listed song file of it brings that the store lacks. Each
/// listed file is found by its key's path, and each file's folder among
/// theirs, in lookups made once for the torrent: a pass over its files
/// for each listed one took minutes for a torrent of thousands.
fn wanted_files<'m>(
    places: &Places<'_>,
    listed: &BTreeSet<SourceKey>,
    meta: &'m Metainfo,
    keys: &[SourceKey],
) -> Vec<&'m File> {
    let hash = meta.hash();
    let mut by_path = HashMap::with_capacity(meta.files.len());
    for file in &meta.files {
        by_path
            .entry(crate::relpath::normalized(&file.path))
            .or_insert(file);
    }
    let folders: HashSet<Option<&Path>> = listed
        .iter()
        .filter_map(|k| match k {
            SourceKey::Torrent(t) if t.hash() == hash => Some(by_path.get(t.path())?.path.parent()),
            _ => None,
        })
        .collect();
    let keys: HashSet<&SourceKey> = keys.iter().collect();
    crate::torrent::selected(meta)
        .into_iter()
        .filter(|f| {
            let key = meta.key(f);
            if keys.contains(&key) {
                return true;
            }
            let SourceKey::Torrent(t) = &key else {
                return false;
            };
            crate::store::kind_of(&f.path) != Some(crate::store::Kind::Media)
                && folders.contains(&f.path.parent())
                && !crate::store::torrent_path(places.store, t).is_file()
        })
        .collect()
}

/// Copy what the store holds of `files`, a damaged copy among them, and
/// of the files sharing a piece with them, to where a fetch writes each,
/// so aria2c fetches only the pieces that do not check.
// Copies in a damaged copy to be checked.
#[expect(clippy::disallowed_methods)]
fn repair_from_store(places: &Places<'_>, meta: &Metainfo, files: &[&File]) -> Result<()> {
    let dir = places.partial.join(meta.hash());
    for file in files
        .iter()
        .copied()
        .chain(crate::torrent::sharing(meta, files))
    {
        let SourceKey::Torrent(key) = meta.key(file) else {
            continue;
        };
        let at = crate::store::torrent_path(places.store, &key);
        let to = dir.join(index_path(file));
        if !at.is_file() || to.exists() {
            continue;
        }
        std::fs::create_dir_all(to.parent().unwrap_or(&dir))
            .with_context(|| format!("creating {}", dir.display()))?;
        std::fs::copy(&at, &to)
            .with_context(|| format!("copying {} to {}", at.display(), to.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options() -> Torrent {
        Torrent {
            args: vec!["--listen-port=51413".into()],
            ..Torrent::default()
        }
    }

    fn text(cmd: &[OsString]) -> Vec<String> {
        cmd.iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    fn file(parts: &[&str], index: usize) -> File {
        File {
            path: parts.iter().collect(),
            named: parts.iter().map(ToString::to_string).collect(),
            length: 3,
            root: None,
            index,
            offset: 3 * (index as u64 - 1),
        }
    }

    #[test]
    fn a_fetch_selects_its_files_and_names_each_by_its_place() {
        let options = options();
        let places = Places {
            store: Path::new("store"),
            partial: Path::new("partial"),
            options: &options,
        };
        let files = [
            file(&["01 Paper Comets.flac"], 1),
            file(&["CD 2", "cover"], 4),
        ];
        let entry = fetch_entry(
            Path::new("store/h.torrent"),
            Path::new("partial/h"),
            &files.iter().collect::<Vec<_>>(),
            &[],
        );
        let input = String::from_utf8(input_file(&[entry]).unwrap()).unwrap();
        let out = |i: &str, p: &[&str]| {
            format!(
                "  index-out={i}={}",
                p.iter().collect::<PathBuf>().display()
            )
        };
        let dir = format!("  dir={}", Path::new("partial/h").display());
        let lines: Vec<&str> = input.lines().collect();
        assert_eq!(
            lines[..4],
            [
                "store/h.torrent",
                "  gid=0000010000000000",
                &dir,
                "  select-file=1,4"
            ]
        );
        assert_eq!(
            lines[4..],
            [out("1", &["files", "1.flac"]), out("4", &["files", "4"])]
        );

        let cmd = text(&fetch_command(&places, 1, Path::new("partial/input.txt")));
        assert_eq!(cmd[0], "aria2c");
        assert!(cmd.contains(&"--no-conf=true".to_string()));
        assert!(cmd.contains(&"--seed-time=0".to_string()));
        assert!(cmd.contains(&"--bt-stop-timeout=600".to_string()));
        assert!(cmd.contains(&"--max-concurrent-downloads=1".to_string()));
        assert_eq!(cmd.last().unwrap(), "--input-file=partial/input.txt");
        let args = cmd.iter().position(|a| a == "--listen-port=51413").unwrap();
        assert!(args > cmd.iter().position(|a| a == "--no-conf=true").unwrap());
    }

    #[test]
    fn a_login_or_header_goes_to_a_config_file_and_every_other_arg_on_the_command_line() {
        let options = Torrent {
            args: [
                "--listen-port=51413",
                "--header",
                "Cookie: uid=0001; pass=0002",
                "--http-passwd=hunter-0001",
                "-x4",
                "--bt-tracker=https://tracker.example/0001/announce",
            ]
            .map(String::from)
            .to_vec(),
            ..Torrent::default()
        };
        let places = Places {
            store: Path::new("store"),
            partial: Path::new("partial"),
            options: &options,
        };
        let input = Path::new("scratch").join("input.txt");
        let cmd = text(&fetch_command(&places, 1, &input));
        assert!(!cmd.iter().any(|a| a.contains("0001")), "{cmd:?}");
        let conf = format!("--conf-path={}", Path::new("scratch").join(CONF).display());
        assert_eq!(cmd[1], conf);
        assert!(!cmd.contains(&"--no-conf=true".to_string()));
        for kept in ["--listen-port=51413", "-x4"] {
            assert!(cmd.contains(&kept.to_string()), "{kept}");
        }
        assert_eq!(
            String::from_utf8(conf_file(&secrets_apart(&options.args).1).unwrap()).unwrap(),
            "header=Cookie: uid=0001; pass=0002\nhttp-passwd=hunter-0001\n\
             bt-tracker=https://tracker.example/0001/announce\n"
        );
        for read_otherwise in ["a\nrpc-secret=x", " padded", "padded "] {
            let secret = Secret {
                given: "--header",
                name: Some("header"),
                value: read_otherwise,
            };
            assert!(conf_file(&[secret]).is_err(), "{read_otherwise:?}");
        }
        let alone = ["--header".to_string()];
        assert_eq!(secrets_apart(&alone), (vec!["--header".into()], Vec::new()));
    }

    #[test]
    fn a_secret_option_given_in_part_goes_to_the_config_file_whole() {
        let options = Torrent {
            args: [
                "--http-pass=canary01",
                "--rpc-secr",
                "canary02",
                "--bt-tracker-timeout=60",
            ]
            .map(String::from)
            .to_vec(),
            ..Torrent::default()
        };
        let places = Places {
            store: Path::new("store"),
            partial: Path::new("partial"),
            options: &options,
        };
        let input = Path::new("scratch").join("input.txt");
        let cmd = text(&fetch_command(&places, 1, &input));
        assert!(!cmd.iter().any(|a| a.contains("canary")), "{cmd:?}");
        assert!(cmd.contains(&"--bt-tracker-timeout=60".to_string()));
        assert_eq!(
            String::from_utf8(conf_file(&secrets_apart(&options.args).1).unwrap()).unwrap(),
            "http-passwd=canary01\nrpc-secret=canary02\n"
        );
        let several = ["--http-proxy-=canary03".to_string()];
        let (kept, secret) = secrets_apart(&several);
        assert!(kept.is_empty(), "{kept:?}");
        let e = conf_file(&secret).unwrap_err().to_string();
        assert!(e.contains("--http-proxy-") && !e.contains("canary"), "{e}");
    }

    #[test]
    fn an_error_names_an_address_by_its_scheme_and_host_alone() {
        assert_eq!(
            without_paths(
                "Download aborted. URI=https://u:p@tracker.example:8443/0123/announce?passkey=4567 \
                 then udp://tracker.example:6969, magnet:?xt=urn:btih:0123"
            ),
            "Download aborted. URI=https://tracker.example:8443/… then udp://tracker.example:6969, \
             magnet:?xt=urn:btih:0123"
        );
        assert_eq!(
            without_paths("Could not connect to http://marlo:pa@ss0001@proxy.example:3128"),
            "Could not connect to http://proxy.example:3128"
        );
    }

    #[test]
    fn only_a_line_of_aria2c_s_log_is_an_error_never_a_name_it_shows() {
        // As aria2c 1.37 writes a magnet link whose name holds `[ERROR]`,
        // then one whose name holds a line break, its `/` written as `-`.
        let lines = [
            "",
            "12/15 13:07:58 [ERROR] CUID#13 - Download aborted. URI=http://tracker.example/announce?passkey=0123",
            "Exception: [AbstractCommand.cc:856] errorCode=1 Failed to establish connection, cause: Connection refused",
            " *** Download Progress Summary as of Tue Dec 15 13:07:59 2026 *** ",
            "===============================================================================",
            "[#000001 0B/0B CN:0 SD:0 DL:0B]",
            "FILE: [MEMORY][METADATA]Paper Comets [ERROR] Rooms of Salt",
            "FILE: [MEMORY][METADATA]Paper",
            "12-15 13:07:58 [WARN] Glass",
            "-------------------------------------------------------------------------------",
            "Download Results:",
            "gid   |stat|avg speed  |  %|path/URI",
            "000001|INPR|       0B/s|  -|[MEMORY][METADATA]Paper Comets [ERROR] Rooms of Salt",
            "12-15 13:07:58 [ERROR] Glass",
        ];
        let runner = crate::testing::Fake {
            lines: lines.iter().map(ToString::to_string).collect(),
            on_stream: Some(Box::new(|_: &[String]| false)),
            ..crate::testing::Fake::default()
        };
        let step = crate::progress::step("Fetching metainfo", None);
        let (ok, said) = stream(&runner, &[], &step, &["Paper Comets".to_string()]).unwrap();
        assert!(!ok);
        assert_eq!(
            said.errors,
            ["Download aborted. URI=http://tracker.example/…"]
        );
        assert_eq!(said.ended.get("000001"), Some(&Ended::Unfinished));
    }

    #[test]
    fn a_run_fetches_at_most_eight_torrents_at_once_unless_args_say_otherwise() {
        let options = options();
        let places = Places {
            store: Path::new("store"),
            partial: Path::new("partial"),
            options: &options,
        };
        let cmd = text(&fetch_command(&places, 20, Path::new("i")));
        let at_once = cmd
            .iter()
            .position(|a| a == "--max-concurrent-downloads=8")
            .unwrap();
        let args = cmd.iter().position(|a| a == "--listen-port=51413").unwrap();
        assert!(at_once < args, "[torrent] args come last, and win");
    }

    #[test]
    fn nothing_a_torrent_names_is_read_by_aria2c_as_an_option_of_its_own() {
        let sly = file(&["01 Paper Comets.flac\n  dir=elsewhere"], 1);
        assert_eq!(index_path(&sly), Path::new("files").join("1"));
        let entry = |dir: &str| Entry {
            uri: "store/h.torrent".into(),
            options: vec![("dir", dir.into())],
        };
        for dir in [
            "partial/h\n  index-out=1=/elsewhere",
            "partial/h\r",
            " partial/h",
        ] {
            assert!(input_file(&[entry(dir)]).is_err(), "{dir:?}");
        }
        assert!(input_file(&[entry("partial/h")]).is_ok());
        let comment = Entry {
            uri: "#h.torrent".into(),
            options: Vec::new(),
        };
        assert!(input_file(&[comment]).is_err());
    }

    #[test]
    fn each_download_of_a_run_ends_as_its_row_of_the_results_says() {
        let lines = [
            "10/20 10:50:27 [ERROR] CUID#12 - Download aborted. URI=http://tracker.example/announce.php?passkey=0123456789abcdef",
            "[#000001 1.2MiB/40MiB(3%) CN:4 SD:2 DL:300KiB ETA:2m]",
            "Download Results:",
            "gid   |stat|avg speed  |  %|path/URI",
            "======+====+===========+===+=====",
            "000001|INPR|       0B/s|  3|partial/h/files/1.flac",
            "   |    |           |  0|partial/h/files/2.png",
            "000002| OK |   1.2MiB/s|100|partial/g/files/1.flac",
            "000003|ERR |       0B/s|  0|partial/f/files/1.flac",
        ];
        let runner = crate::testing::Fake {
            lines: lines.iter().map(ToString::to_string).collect(),
            on_stream: Some(Box::new(|_: &[String]| false)),
            ..crate::testing::Fake::default()
        };
        let dir = tempfile::tempdir().unwrap();
        let options = options();
        let places = Places {
            store: dir.path(),
            partial: dir.path(),
            options: &options,
        };
        let entries: Vec<Entry> = ["h", "g", "f", "e"]
            .iter()
            .map(|h| Entry {
                uri: format!("{h}.torrent").into(),
                options: Vec::new(),
            })
            .collect();
        let labels: Vec<String> = ["Lantern Weather", "Rooms of Salt", "Paper Comets", "Glass"]
            .map(String::from)
            .to_vec();
        let step = crate::progress::step("Fetching", None);
        let (ended, errors) = run(
            &runner,
            &places,
            |input| fetch_command(&places, 4, input),
            &entries,
            &labels,
            &step,
        )
        .unwrap();
        assert_eq!(
            ended,
            [
                Ended::Unfinished,
                Ended::Finished,
                Ended::Failed,
                Ended::Failed
            ],
            "a download the results do not name failed with the run"
        );
        assert_eq!(errors, ["Download aborted. URI=http://tracker.example/…"]);
        let said =
            |n: usize, failed: usize| failure(&places, ended[n], &errors, failed).to_string();
        assert!(said(0, 2).starts_with("no peer sent anything for 10 min"));
        assert_eq!(
            said(2, 1),
            "aria2c: Download aborted. URI=http://tracker.example/…"
        );
        assert!(said(2, 2).contains("failed on 2 torrents at once"));
        assert!(failure(&places, ended[0], &errors, 2).resumes());
        assert_eq!(
            std::fs::read_dir(dir.path()).unwrap().count(),
            0,
            "the input file goes with the run"
        );
    }

    /// The readouts of `lines`, aria2c's, read in turn.
    fn readouts(lines: &[&str]) -> Readouts {
        let mut readouts = Readouts::default();
        for line in lines {
            readouts.read(line);
        }
        readouts
    }

    const AT: &str = "*** Download Progress Summary as of Tue Oct 20 10:50:27 2026 ***";

    #[test]
    fn a_runs_progress_names_each_torrent_by_its_share_done() {
        let labels = ["Lantern Weather".to_string(), "Rooms of Salt".to_string()];
        let readouts = readouts(&[
            AT,
            "[#000001 1.2MiB/40MiB(3%) CN:4]",
            "[#000002 20MiB/40MiB(50%) CN:2]",
        ]);
        assert_eq!(
            readouts.said(&labels),
            "Lantern Weather 3%, Rooms of Salt 50%"
        );
        assert_eq!(readouts.said(&labels[..1]), "1.2MiB/40MiB(3%) CN:4");
    }

    #[test]
    fn a_finished_torrent_seeding_reads_as_all_done_not_as_its_ratio() {
        let labels = ["Lantern Weather".to_string(), "Rooms of Salt".to_string()];
        let readouts = readouts(&[
            AT,
            "[#000001 SEED(0.0) CN:0 SD:0]",
            "[#000002 20MiB/40MiB(50%) CN:2 SD:1 DL:1MiB ETA:20s]",
        ]);
        assert_eq!(
            readouts.said(&labels),
            "Lantern Weather 100%, Rooms of Salt 50%"
        );
        assert_eq!(readouts.said(&labels[..1]), "100% CN:0 SD:0");
    }

    #[test]
    fn a_torrent_no_summary_names_any_more_reads_as_stopped_not_where_it_was() {
        // What aria2c 1.37.0 wrote of a torrent no peer seeds stalling beside
        // one fetched, a summary a second, its FILE: lines left out.
        let lines = [
            AT,
            "[#000001 0B/2.9KiB(0%) CN:0 SD:0 DL:0B]",
            "[#000002 304KiB/2.8MiB(10%) CN:1 SD:1 DL:101KiB ETA:25s]",
            AT,
            "[#000002 464KiB/2.8MiB(15%) CN:1 SD:1 DL:115KiB ETA:21s]",
            AT,
            "[#000002 2.8MiB/2.8MiB(98%) CN:1 SD:1 DL:134KiB]",
            AT,
            "[#000002 SEED(0.0) CN:0 SD:0]",
            AT,
        ];
        let labels = ["Lantern Weather".to_string(), "Rooms of Salt".to_string()];
        let mut readouts = Readouts::default();
        let mut said = Vec::new();
        for line in lines {
            if readouts.read(line) {
                said.push(readouts.said(&labels));
            }
        }
        assert_eq!(
            said,
            [
                "Lantern Weather 0%",
                "Lantern Weather 0%, Rooms of Salt 10%",
                "Lantern Weather 0%, Rooms of Salt 15%",
                "Lantern Weather stopped, Rooms of Salt 15%",
                "Lantern Weather stopped, Rooms of Salt 98%",
                "Lantern Weather stopped, Rooms of Salt 100%",
            ],
            "a summary is known whole at the next, so one gone reads as gone then"
        );
        assert_eq!(readouts.said(&labels[..1]), "stopped");
    }

    #[test]
    fn a_download_gone_once_all_done_stays_all_done() {
        let labels = ["Lantern Weather".to_string(), "Rooms of Salt".to_string()];
        // A magnet link's metainfo, as aria2c 1.37.0 says it whole before
        // the download goes.
        let readouts = readouts(&[
            AT,
            "[#000001 3.6KiB/3.6KiB(100%) CN:1 SD:1]",
            "[#000002 0B/0B CN:0 SD:0 DL:0B]",
            AT,
            "[#000002 0B/0B CN:0 SD:0 DL:0B]",
            AT,
        ]);
        assert_eq!(
            readouts.said(&labels),
            "Lantern Weather 100%, Rooms of Salt 0B"
        );
        let named_again = self::readouts(&[
            AT,
            "[#000001 0B/40MiB(0%) CN:0]",
            AT,
            AT,
            "[#000001 400KiB/40MiB(1%) CN:1]",
        ]);
        assert_eq!(named_again.said(&labels), "Lantern Weather 1%");
    }

    #[test]
    fn every_readout_aria2c_writes_reads_as_its_share_done() {
        // Each shape aria2c's ConsoleStatCalc.cc writes, with the parentheses an
        // upload adds after the size.
        for (readout, share) in [
            ("1.2MiB/40MiB(3%) CN:4 SD:2 DL:300KiB ETA:2m", "3%"),
            ("40MiB/40MiB(100%) CN:1 SD:1", "100%"),
            (
                "1.2MiB/40MiB(3%) CN:4 DL:300KiB UL:20KiB(1.1MiB) ETA:2m",
                "3%",
            ),
            ("1234B/40000B(3%) CN:1 DL:300B", "3%"),
            ("0B/0B CN:1 SD:0 DL:0B", "0B"),
            ("16KiB/0B CN:1 DL:4KiB UL:2KiB(8KiB)", "16KiB"),
            ("SEED(0.0) CN:0 SD:0", "100%"),
            ("SEED(1.5) CN:3 SD:0 UL:40KiB(60MiB)", "100%"),
            ("SEED(--) CN:0 SD:0", "100%"),
        ] {
            assert_eq!(share_done(readout), share, "{readout}");
        }
        for (readout, said) in [
            (
                "SEED(1.5) CN:3 SD:0 UL:40KiB(60MiB)",
                "100% CN:3 SD:0 UL:40KiB(60MiB)",
            ),
            ("0B/0B CN:1 SD:0 DL:0B", "0B/0B CN:1 SD:0 DL:0B"),
        ] {
            assert_eq!(whole(readout), said, "{readout}");
        }
    }

    #[test]
    fn a_refetch_of_a_few_files_of_a_torrent_of_thousands_takes_time_linear_in_its_files() {
        let dir = tempfile::tempdir().unwrap();
        let paths: Vec<String> = (0..5000)
            .map(|n| format!("Disc {:02}/{n:04} Lantern Weather.flac", n / 100))
            .collect();
        let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
        let bytes = crate::testing::metainfo("Marlo Venn", &paths);
        let meta = Metainfo::read(&bytes).unwrap();
        let store = dir.path().join("store");
        keep_metainfo(&store, meta.hash(), &bytes).unwrap();
        let options = Torrent::default();
        let places = Places {
            store: &store,
            partial: &dir.path().join("partial"),
            options: &options,
        };
        let listed: BTreeSet<SourceKey> = meta.files.iter().map(|f| meta.key(f)).collect();
        let due: Vec<SourceKey> = listed.iter().rev().take(3).cloned().collect();
        let by_hash = BTreeMap::from([(meta.hash().to_string(), due.clone())]);
        let start = std::time::Instant::now();
        let refetched = fetch_due(
            &crate::testing::Fake::default(),
            &mut Vec::new(),
            &places,
            (&BTreeMap::new(), &listed),
            &by_hash,
        )
        .unwrap();
        // Matching each listed key by a pass over every file takes minutes.
        assert!(
            start.elapsed() < std::time::Duration::from_secs(30),
            "{:?}",
            start.elapsed()
        );
        let failed: Vec<&SourceKey> = refetched.failed.iter().map(|(k, _)| k).collect();
        assert_eq!(failed, due.iter().collect::<Vec<_>>());
    }

    /// A v1 torrent of `files`, each named with its bytes, in pieces of
    /// `piece` bytes hashed as its peers hold them.
    fn torrent_of(files: &[(&str, &[u8])], piece: usize) -> Metainfo {
        use sha1::Digest as _;
        let all: Vec<u8> = files.iter().flat_map(|(_, b)| b.iter().copied()).collect();
        let mut offset = 0;
        let files = (files.iter().enumerate())
            .map(|(n, (name, bytes))| {
                let file = File {
                    path: PathBuf::from(name),
                    named: vec![(*name).to_string()],
                    length: bytes.len() as u64,
                    root: None,
                    index: n + 1,
                    offset,
                };
                offset += file.length;
                file
            })
            .collect();
        Metainfo {
            v1: Some("0123456789abcdef0123456789abcdef01234567".into()),
            v2: None,
            name: "Lantern Weather".into(),
            named: "Lantern Weather".into(),
            files,
            private: false,
            trackers: Vec::new(),
            piece_length: piece as u64,
            pieces: (all.chunks(piece))
                .map(|p| <[u8; 20]>::try_from(sha1::Sha1::digest(p).as_slice()).unwrap())
                .collect(),
            total: all.len() as u64,
        }
    }

    /// A fake aria2c whose peers hold `files`, each by its place from 1:
    /// each file a download selects is written whole, and each other it
    /// names, as a piece it shares writes it, where it is not there yet.
    fn aria2c_of(files: Vec<Vec<u8>>) -> crate::testing::Fake {
        crate::testing::Fake {
            on_stream: Some(Box::new(move |args: &[String]| {
                let input = args.iter().find_map(|a| a.strip_prefix("--input-file="));
                let input = std::fs::read_to_string(input.unwrap()).unwrap();
                let options: Vec<&str> = input.lines().map(str::trim).collect();
                let option =
                    |name: &'static str| options.iter().filter_map(move |o| o.strip_prefix(name));
                let dir = PathBuf::from(option("dir=").next().unwrap());
                let selected: Vec<&str> =
                    option("select-file=").flat_map(|s| s.split(',')).collect();
                for out in option("index-out=") {
                    let (index, path) = out.split_once('=').unwrap();
                    let at = dir.join(path);
                    if selected.contains(&index) || !at.exists() {
                        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
                        let n: usize = index.parse().unwrap();
                        std::fs::write(&at, &files[n - 1]).unwrap();
                    }
                }
                true
            })),
            ..crate::testing::Fake::default()
        }
    }

    #[test]
    fn a_fetch_finished_clears_what_it_wrote_and_keeps_what_another_left_unfinished() {
        let tracks: [(&str, &[u8]); 4] = [
            ("00 Prelude.flac", b"prelud"),
            ("01 Lantern Weather.flac", b"lanternwe"),
            ("02 Paper Comets.flac", b"paper comets"),
            ("03 Rooms of Salt.flac", b"rooms of salt"),
        ];
        // In pieces of 8 bytes, each file shares one with the file after it.
        let meta = torrent_of(&tracks, 8);
        let [prelude, lantern, paper, rooms] = [0, 1, 2, 3].map(|n| &meta.files[n]);
        assert_eq!(
            crate::torrent::sharing(&meta, &[lantern]),
            [prelude, paper],
            "{meta:?}"
        );
        let dir = tempfile::tempdir().unwrap();
        let (store, partial) = (dir.path().join("store"), dir.path().join("partial"));
        let options = Torrent::default();
        let places = Places {
            store: &store,
            partial: &partial,
            options: &options,
        };
        let folder = partial.join(meta.hash());
        let at = |f: &File| folder.join(index_path(f));
        // What an `add` left unfinished: the start of two files, one next
        // to the file fetched again.
        std::fs::create_dir_all(at(paper).parent().unwrap()).unwrap();
        std::fs::write(at(paper), b"paper").unwrap();
        std::fs::write(at(rooms), b"room").unwrap();
        let fake = aria2c_of(tracks.iter().map(|(_, b)| b.to_vec()).collect());

        let fetched = fetch(&fake, &mut Vec::new(), &places, &meta, &[lantern]).unwrap();
        assert_eq!(fetched.failure, None);
        assert_eq!(fetched.arrived, [meta.key(lantern)]);
        assert!(!at(prelude).exists(), "what this fetch alone wrote goes");
        assert_eq!(std::fs::read(at(paper)).unwrap(), b"paper");
        assert_eq!(std::fs::read(at(rooms)).unwrap(), b"room");

        let fetched = fetch(&fake, &mut Vec::new(), &places, &meta, &[paper, rooms]).unwrap();
        assert_eq!(fetched.failure, None);
        assert_eq!(fetched.arrived, [meta.key(paper), meta.key(rooms)]);
        assert!(!folder.exists(), "nothing is left to resume");
    }

    #[test]
    fn a_fetch_finished_keeps_what_shares_a_piece_with_a_file_left_unfinished_far_from_its_own() {
        let tracks: [(&str, &[u8]); 3] = [
            ("01 Glass Orchard.flac", b"orchar"),
            ("02 Liner Notes.txt", b"notes"),
            ("03 Salt Rooms.flac", b"saltrooms!"),
        ];
        // In pieces of 8 bytes the notes, which no fetch selects, share
        // piece 0 with Glass Orchard and piece 1 with Salt Rooms, and those
        // two share none.
        let meta = torrent_of(&tracks, 8);
        let [orchard, notes, rooms] = [0, 1, 2].map(|n| &meta.files[n]);
        assert_eq!(crate::torrent::sharing(&meta, &[orchard]), [notes]);
        assert_eq!(crate::torrent::sharing(&meta, &[rooms]), [notes]);
        let dir = tempfile::tempdir().unwrap();
        let (store, partial) = (dir.path().join("store"), dir.path().join("partial"));
        let options = Torrent::default();
        let places = Places {
            store: &store,
            partial: &partial,
            options: &options,
        };
        let folder = partial.join(meta.hash());
        let at = |f: &File| folder.join(index_path(f));
        // What an `add` left once Salt Rooms stalled: its start, and the
        // notes, whose end its piece 1 holds.
        std::fs::create_dir_all(at(rooms).parent().unwrap()).unwrap();
        std::fs::write(at(rooms), b"saltr").unwrap();
        std::fs::write(at(notes), b"notes").unwrap();
        let fake = aria2c_of(tracks.iter().map(|(_, b)| b.to_vec()).collect());

        let fetched = fetch(&fake, &mut Vec::new(), &places, &meta, &[orchard]).unwrap();
        assert_eq!(fetched.failure, None);
        assert_eq!(fetched.arrived, [meta.key(orchard)]);
        assert_eq!(std::fs::read(at(rooms)).unwrap(), b"saltr");
        assert_eq!(
            std::fs::read(at(notes)).ok().as_deref(),
            Some(&b"notes"[..]),
            "Salt Rooms' piece 1 checks only with the notes beside it"
        );

        let fetched = fetch(&fake, &mut Vec::new(), &places, &meta, &[rooms]).unwrap();
        assert_eq!(fetched.arrived, [meta.key(rooms)]);
        assert!(!folder.exists(), "nothing is left to resume");
    }
}
