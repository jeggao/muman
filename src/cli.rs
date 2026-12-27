//! Command line: what to add, sync or show, and where the home and the
//! library are.
//!
//! Help is wrapped to the terminal's width, up to clap's 100 columns, and
//! colored in muman's palette ([`STYLES`]): headings green, what is typed
//! cyan, values to fill in yellow, defaults dimmed. The tables after a
//! command's options, written laid out for 80 columns, are laid out again
//! for the width (`laid_out`); [`command`] does both for `run`, while
//! the generated reference reads [`Cli`] as written.

use std::ffi::OsString;
use std::fmt::Write as _;
use std::path::PathBuf;

use clap::builder::styling::{AnsiColor, Effects, Styles};
use clap::{Args, CommandFactory, FromArgMatches, Parser, Subcommand, ValueHint};
use clap_complete::{Generator, Shell};

/// Help's colors, those of `ui::Style`: a heading as a success, what is
/// typed as an accent, a value as a path, a default muted.
pub const STYLES: Styles = Styles::styled()
    .header(AnsiColor::Green.on_default().effects(Effects::BOLD))
    .usage(AnsiColor::Green.on_default().effects(Effects::BOLD))
    .literal(AnsiColor::Cyan.on_default().effects(Effects::BOLD))
    .placeholder(AnsiColor::Yellow.on_default())
    .valid(AnsiColor::Green.on_default())
    .invalid(AnsiColor::Yellow.on_default().effects(Effects::BOLD))
    .error(AnsiColor::Red.on_default().effects(Effects::BOLD))
    .context(anstyle::Style::new().effects(Effects::DIMMED))
    .context_value(AnsiColor::Yellow.on_default());

/// The fewest columns a table's text is wrapped to beside its terms;
/// narrower, it goes under them.
const BESIDE_FROM: usize = 30;
/// How far a table's text is indented under its term.
const UNDER: usize = 6;

pub const EXIT_CODES_HELP: &str = "\
Exit codes:
  0  Every song was written, or nothing needed to be; or a change was
     declined
  2  yt-dlp, aria2c, ffmpeg or ffprobe is missing, does not run or is
     older than muman runs, the system names no home folder, the command
     line does not parse, or a setting it or the song list gives does
     not read
  4  yt-dlp failed, at least one song could not be written, the song
     list or state could not be read or written, the song list is no
     TOML or a song, album or removed song in it does not read, or check
     found a problem
  5  A query did not read, or one for a change matched no song, a change
     needs a terminal, -y or --all, a file added matched no song for sure
     and was left out, a change, an undo or an export's output was
     refused, another run changed a song while a change to it waited,
     the library template cannot name every song, the song list sets
     commands or servers not trusted, with no terminal to ask on, or a
     hook ran muman on its run's library under another home
  130  Stopped by Ctrl-C or a signal to stop, with every program
       muman started";

pub use crate::errors::Invalid;

#[derive(Debug, Parser)]
#[command(
    name = env!("CARGO_PKG_NAME"),
    about = "Keep a music library made from YouTube and files of your own, each song from the best of its sources.",
    long_about = "Keep a music library made from YouTube and files of your own, each song from the best of its sources.\n\n\
        songs.toml in the home folder lists every song and the sources it may be made from: \
        what yt-dlp fetched, kept whole in sources/yt-dlp, and files dropped into sources/manual. \
        Each source is measured — its audio's real bandwidth, stereo and clipping, how much of it \
        is not the song, its pictures' content and real detail, its lyrics, its tags — and for \
        each song the best audio, cover, lyrics and tags are picked from among them by those \
        measures alone. The song is written to the library where the song list's [library] template puts it, \
        <album artist>/<album>/<track title> by default, its audio copied or encoded, tagged \
        and covered, with its lyrics. \
        A song is written again only when what it is made from changes, and a file muman \
        wrote that no listed song makes any more is deleted.\n\n\
        A new source the same recording as a listed song, by its fingerprint, is added to that \
        song; one that may be is asked about.",
    version,
    after_help = EXIT_CODES_HELP,
    styles = STYLES,
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,

    /// The home folder: the song list, the state file and the sources
    /// [default: the platform's local data folder, then `muman`].
    #[arg(
        long,
        global = true,
        env = "MUMAN_HOME",
        hide_env_values = true,
        value_name = "DIR",
        value_hint = ValueHint::DirPath
    )]
    pub home: Option<PathBuf>,

    /// Folder the songs are written to [default: the song list's
    /// `[library] path`, else the platform's music folder, then `muman`].
    #[arg(
        long,
        global = true,
        env = "MUMAN_LIBRARY",
        hide_env_values = true,
        value_name = "DIR",
        value_hint = ValueHint::DirPath
    )]
    pub library: Option<PathBuf>,

    /// Reach no network: make no lookup, fetch nothing missing, and
    /// refuse URLs and torrents, which aria2c checks and finishes even
    /// with `--from`; what is on disk is written as ever.
    #[arg(
        long,
        global = true,
        env = "MUMAN_OFFLINE",
        value_parser = clap::builder::FalseyValueParser::new()
    )]
    pub offline: bool,

    /// Trust the commands and servers the song list sets, as it sets them
    /// now, without asking: its hooks, its programs, yt-dlp's and
    /// aria2c's arguments, the providers' servers and keys, and the
    /// sites' fetch addresses. A list setting any not trusted yet is
    /// asked about on a terminal and refused without one; -y does not
    /// trust it.
    #[arg(
        long,
        global = true,
        env = "MUMAN_TRUST",
        value_parser = clap::builder::FalseyValueParser::new()
    )]
    pub trust: bool,

    /// Say each yt-dlp, aria2c, ffmpeg and ffprobe command as it runs,
    /// logins, passwords, headers and tokens hidden, and how close each
    /// new source came to every song it was compared with.
    #[arg(short, long, global = true)]
    pub verbose: bool,

    /// How a long step says how far it has got, on stderr: `auto`, a
    /// status line on a terminal and plain lines elsewhere; `plain`
    /// lines; `json` events, one a line, each message one too; or `none`.
    #[arg(
        long,
        global = true,
        env = "MUMAN_PROGRESS",
        value_name = "MODE",
        value_enum,
        default_value_t
    )]
    pub progress: crate::progress::Mode,
}

/// How new sources that may be a listed song are decided.
#[derive(Debug, Clone, Copy, Default, Args)]
pub struct Matching {
    /// Decide without asking: a new source joins the listed song it may
    /// be the same recording as, and a lyrics, picture or tag file goes
    /// to the song it is clearly nearest.
    #[arg(short = 'y', long, conflicts_with = "new")]
    pub yes: bool,

    /// Make every new source a song of its own, without comparing it.
    #[arg(long)]
    pub new: bool,
}

/// Which groups of one recording `duplicates --merge` merges.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Merging {
    /// Each group an album holds twice, the copies on that album.
    Twice,
}

/// How a change to songs a query selects is confirmed.
#[derive(Debug, Clone, Copy, Default, Args)]
pub struct Confirm {
    /// Make the change without asking; needed without a terminal.
    #[arg(short = 'y', long)]
    pub yes: bool,

    /// Act on every song the query matches, without picking among them.
    #[arg(long)]
    pub all: bool,

    /// Say what would change; change nothing.
    #[arg(short = 'n', long)]
    pub dry_run: bool,
}

/// Tags set in the `tags` of every song an `add` lists or adds to,
/// over what its sources offer.
#[derive(Debug, Clone, Default, Args)]
#[command(next_help_heading = "Tags")]
pub struct TagArgs {
    #[arg(long, value_name = "TEXT", help = "The song's title")]
    pub title: Option<String>,

    /// Given again, one more artist.
    #[arg(long, value_name = "NAME")]
    pub artist: Vec<String>,

    #[arg(long, value_name = "TEXT", help = "The album's title")]
    pub album: Option<String>,

    #[arg(
        long,
        value_name = "NAME",
        help = "The album's artist, where the library's folders are named from"
    )]
    pub album_artist: Option<String>,

    /// Given again, one more genre.
    #[arg(long, value_name = "TEXT")]
    pub genre: Vec<String>,

    /// The release date, as YYYY-MM-DD or a year.
    #[arg(long, value_name = "DATE", value_parser = date)]
    pub date: Option<String>,

    #[arg(long, value_name = "N", help = "The track number on its disc",
          value_parser = clap::value_parser!(u32).range(1..))]
    pub track: Option<u32>,

    #[arg(long, value_name = "N", help = "The disc number",
          value_parser = clap::value_parser!(u32).range(1..))]
    pub disc: Option<u32>,

    /// Any Vorbis comment; given again with one name, one more value.
    #[arg(long, value_name = "NAME=VALUE", value_parser = name_value)]
    pub tag: Vec<(String, String)>,
}

impl TagArgs {
    /// Each tag given, by its song-list name, with its values in order.
    #[must_use]
    pub fn tags(&self) -> Vec<(String, Vec<String>)> {
        let one = |s: &Option<String>| s.iter().cloned().collect::<Vec<_>>();
        let number = |n: &Option<u32>| n.iter().map(u32::to_string).collect::<Vec<_>>();
        let mut tags = vec![
            ("title".to_string(), one(&self.title)),
            ("artist".to_string(), self.artist.clone()),
            ("album".to_string(), one(&self.album)),
            ("album_artist".to_string(), one(&self.album_artist)),
            ("genre".to_string(), self.genre.clone()),
            ("date".to_string(), one(&self.date)),
            ("track".to_string(), number(&self.track)),
            ("disc".to_string(), number(&self.disc)),
        ];
        for (name, value) in &self.tag {
            let field = crate::tags::vorbis_key(name);
            match tags
                .iter_mut()
                .find(|(n, _)| crate::tags::vorbis_key(n) == field)
            {
                Some((_, values)) => values.push(value.clone()),
                None => tags.push((name.clone(), vec![value.clone()])),
            }
        }
        tags.retain(|(_, values)| !values.is_empty());
        tags
    }
}

fn name_value(text: &str) -> Result<(String, String), String> {
    match text.split_once('=') {
        Some((name, value)) if !name.trim().is_empty() => {
            if let Some(why) = crate::tags::bad_value(name.trim(), value) {
                return Err(why);
            }
            Ok((name.trim().to_string(), value.to_string()))
        }
        _ => Err(format!("`{text}` is not NAME=VALUE")),
    }
}

fn date(text: &str) -> Result<String, String> {
    crate::tags::Kind::Date
        .read(text)
        .map_err(|why| format!("`{}` is {why}", text.trim()))
}

const QUERY_HELP: &str = "\
Query:
  lumo fenn             Every word in the title, artist, album or album
                        artist, or a source's ID or file name whole
  artist:fenn           A field containing the text
  'artist:=Lumo Fenn'   A field equal to the text, quoted with spaces
  title::^one           A field matching a regular expression
  ^lyrics:yes           Not matching the term
  youtube.com:<id>      The song listing that source
Fields are any tag, and key, path, format (the extension: opus, ogg,
flac, mp3, m4a), cover and lyrics (yes, none). Case is ignored.";

const EXPORT_HELP: &str = "\
Examples:
  --codec mp3 --set audio.mp3_bitrate=192kb/s
                     Every song in MP3: an MP3 copied as it is, any other
                     encoded at 192 kb/s
  --template '{{ artist }} - {{ title }}' --set library.restrict=ascii
                     One folder of songs, named in ASCII
  --set loudness.mode=audio
                     Each song's gain applied to its samples
  --set 'cover.out=[{ to = \"file\", scope = \"folder\", name = \"cover\" }]'
                     Each album's cover as a file in its folder, not in its songs
A song changed since muman wrote it, or whose sources are gone, is
written as the library holds it, and said.";

const SET_HELP: &str = "\
Assignments:
  genre=House        Set a tag; given again, one more value
  genre!             Clear the tag set, so the sources' value shows
  audio=<key>        Pin the audio, cover or lyrics to one of its sources
  lyrics=false       Take no lyrics
  audio!             Unpin
  lyrics_offset=80ms Move the lyrics later; a negative time, earlier
  release=<ID>       Pin it to that MusicBrainz release; release! unpins
Every other word is a query, as `muman list` reads it. A query alone, on
a terminal, sets them step by step: each field with where its value comes
from and what the sources offer.";

const COMPLETIONS_HELP: &str = "\
Loading the script:
  bash        In ~/.bashrc: `eval \"$(muman completions bash)\"`
  zsh         In ~/.zshrc, after compinit: `source <(muman completions zsh)`
  fish        `muman completions fish > ~/.config/fish/completions/muman.fish`
  powershell  In $PROFILE: `muman completions powershell | Out-String |
              Invoke-Expression`
  elvish      In rc.elv: `eval (muman completions elvish | slurp)`
Write a script saved to a file again after updating muman.";

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Add songs: fetch what URLs name, or copy files into the manual
    /// folder, list each as a song or as a source of the song it is the
    /// same recording as, set any tags given on each, then sync. Lyrics,
    /// pictures and tag files are matched to the songs they belong to,
    /// and asked about when that is not sure.
    Add {
        /// Video, playlist, album or channel URLs, as yt-dlp reads them;
        /// magnet links and .torrent files, on disk or at an http or https
        /// address, whose song files aria2c fetches; or audio files and
        /// folders of them, copied into the manual folder, an original
        /// yt-dlp fetched among them into sources/yt-dlp under its key; or
        /// lyrics (.lrc, .txt, .srt, .vtt), pictures, tag files (NAME=value
        /// .txt, .ffmeta, .json) and cue sheets, each given to its songs.
        #[arg(required = true, value_name = "URL|MAGNET|FILE", value_hint = ValueHint::AnyPath)]
        inputs: Vec<String>,

        /// Give every lyrics, picture and tag file to the songs this
        /// query names instead of matching them by what they hold: one
        /// song, or for a picture every one, or for a cue sheet those its
        /// tracks go among. The query is split into terms as a shell
        /// splits words, so quote it whole: --to "artist:venn lantern" is
        /// two terms, --to 'album:="The Glass Orchards"' one.
        #[arg(long = "to", value_name = "QUERY")]
        to: Vec<String>,

        /// Keep each video as uploaded, never looking for its YouTube
        /// Music track; other lookups are still made.
        #[arg(long)]
        no_match: bool,

        /// Take up each torrent given from this folder, where another
        /// client downloaded it: its files are copied in and checked
        /// piece by piece, and only what is missing or wrong is fetched.
        #[arg(long, value_name = "FOLDER", value_hint = ValueHint::DirPath)]
        from: Option<PathBuf>,

        #[command(flatten)]
        matching: Matching,

        #[command(flatten)]
        tags: TagArgs,
    },
    /// Bring the library in line with the song list: fetch any missing
    /// source, add files dropped into the manual folder, make every
    /// lookup due, write every song whose sources or tags changed, and
    /// delete what no song makes.
    Sync {
        /// Make every lookup a song still wants now, whatever an earlier
        /// one found: a song that has what a provider's `until` names, or
        /// whose record from it gives all it can, asks it nothing, but
        /// every MusicBrainz record a song lists is fetched again by its
        /// ID, and AcoustID asked again for one it found, its find now in
        /// that record's place.
        #[arg(long)]
        rematch: bool,

        /// Keep going until the library is up to date: make every lookup
        /// due, however many `per_run` allows and over as many rounds as
        /// what one finds starts, ask again at once what failed, and fetch
        /// again what failed to arrive, as --retry does. Each service is
        /// still asked at its own pace.
        #[arg(long)]
        until_done: bool,

        /// Write every song again, changed or not, a library file changed
        /// since muman wrote it included.
        #[arg(long)]
        force: bool,

        /// Read again sources that could not be read before, and fetch
        /// again at once those that failed to.
        #[arg(long)]
        retry: bool,

        /// Take what each fetched source holds now, its audio, cover,
        /// lyrics or tags, where it differs from what its song was built
        /// from, as after a fetch again, and record it in the song list.
        #[arg(long)]
        accept: bool,

        /// Move each setting still at the default of the edition the song
        /// list names to this muman's default, and raise the edition;
        /// settings you changed stay.
        #[arg(long)]
        update_defaults: bool,

        #[command(flatten)]
        matching: Matching,
    },
    /// List the songs a query matches, one per line: its first key, then
    /// its artist, title and album, separated by tabs.
    #[command(after_help = QUERY_HELP)]
    List {
        /// Terms every song listed matches; none lists every song.
        #[arg(value_name = "QUERY")]
        query: Vec<String>,

        /// Write each song by a template of `{field}`s instead.
        #[arg(short, long, value_name = "TEMPLATE", conflicts_with = "keys")]
        format: Option<String>,

        /// Write each song's first key alone.
        #[arg(long)]
        keys: bool,

        /// List removed songs instead, each by the key, artist, title and
        /// album it had.
        #[arg(long)]
        removed: bool,
    },
    /// Remove the songs a query matches: their library files go, and they
    /// are kept under `[[removed]]` so no playlist or dropped file lists
    /// them again.
    #[command(after_help = QUERY_HELP)]
    Remove {
        /// Terms every song removed matches.
        #[arg(required = true, value_name = "QUERY")]
        query: Vec<String>,

        /// Also delete their sources: fetched files outright, files of
        /// your own to the trash.
        #[arg(long)]
        purge: bool,

        #[command(flatten)]
        confirm: Confirm,
    },
    /// List again the removed songs a query matches, fetching any source
    /// purged.
    #[command(after_help = QUERY_HELP)]
    Restore {
        /// Terms every removed song listed again matches; its tags and
        /// its sources' are read as when it was listed.
        #[arg(required = true, value_name = "QUERY")]
        query: Vec<String>,

        #[command(flatten)]
        confirm: Confirm,
    },
    /// Walk each song a query matches whose picks are in doubt, as `check`
    /// lists them, and settle it: change its tags and pins, pin its
    /// release, or leave a field out of what one torrent or channel
    /// offers. Needs a terminal.
    #[command(after_help = QUERY_HELP)]
    Review {
        /// Terms every song reviewed matches; none reviews every song.
        #[arg(value_name = "QUERY")]
        query: Vec<String>,
    },
    /// Set tags, pins, the release or the lyrics offset on the songs a query matches:
    /// each `NAME=VALUE` sets, `NAME!` clears, the other words query.
    #[command(after_help = SET_HELP)]
    Set {
        /// Assignments, and terms every song changed matches.
        #[arg(required = true, value_name = "QUERY|NAME=VALUE|NAME!")]
        terms: Vec<String>,

        #[command(flatten)]
        confirm: Confirm,
    },
    /// Edit the songs a query matches in $VISUAL or $EDITOR, as their
    /// song-list entries, then apply what changed. Needs a terminal.
    #[command(after_help = QUERY_HELP)]
    Edit {
        /// Terms every song edited matches; none offers every song.
        #[arg(value_name = "QUERY")]
        query: Vec<String>,

        /// Act on every song the query matches, without picking among them.
        #[arg(long)]
        all: bool,
    },
    /// Put the song list and the library back as they were before the
    /// last run that changed them; how many runs are kept is the song
    /// list's `[history] runs`.
    Undo {
        /// Put back without asking; needed without a terminal.
        #[arg(short = 'y', long)]
        yes: bool,

        /// Say what would be put back; change nothing.
        #[arg(short = 'n', long)]
        dry_run: bool,
    },
    /// Delete fetched sources, lookup records and copies `add` made in
    /// `sources/manual/added` no song uses: an upload a release took the
    /// place of, a source taken out of its song. A removed song's sources
    /// stay for `restore`, and a file of your own is never touched, a copy
    /// you changed included. A source listed again is fetched again.
    Purge {
        /// Delete without asking; needed without a terminal.
        #[arg(short = 'y', long)]
        yes: bool,

        /// Say what would be deleted; change nothing.
        #[arg(short = 'n', long)]
        dry_run: bool,
    },
    /// Check the library against what muman recorded: files missing,
    /// empty or changed since written, left by an interrupted run, or
    /// not muman's; sources missing, unreadable or damaged; and picks in
    /// doubt: a title won by the order of sources, a source set aside, a
    /// song holding two recordings or playing another length than its
    /// record, a video's title read two ways, a name spelled two ways.
    Check {
        /// Decode every source in full again, to find audio cut off or
        /// missing in a file changed since it was measured.
        #[arg(long)]
        decode: bool,

        /// Also ask each site whether it still serves each fetched source
        /// as its song records, downloading nothing: a source re-encoded,
        /// no longer served in its format, or taken down.
        #[arg(long)]
        upstream: bool,

        /// Print how often each kind of evidence vetting weighs agrees for
        /// records of a song's recording, by its files' IDs or its own
        /// AcoustID lookup, and for records of other songs, with the points
        /// those counts suggest; checks and changes nothing else.
        #[arg(long, conflicts_with_all = ["decode", "upstream"])]
        calibrate: bool,
    },
    /// Say what a sync would write, and for each song where each of its
    /// aspects comes from and why; the song list and the library are left
    /// as they are, and what it measures is kept for the next sync. A song
    /// a sync leaves as it is is counted, not shown, unless a query
    /// matches it.
    #[command(after_help = QUERY_HELP)]
    Status {
        /// Terms every song shown matches; none shows every song changed.
        #[arg(value_name = "QUERY")]
        query: Vec<String>,

        /// Show every song, those up to date too.
        #[arg(long)]
        all: bool,
    },
    /// Write the song list and the library, as the last run left them,
    /// into one zip, or with --folder into a new folder: songs.toml at its
    /// root, the songs under library/.
    /// The library's settings may be changed for the export alone: each
    /// song the change touches is made again from its sources, as a
    /// library under those settings would hold it. With --max-size, songs
    /// are encoded again at lower bitrates, the least audible loss first,
    /// until the export fits. The library and the song list are left as they
    /// are.
    #[command(after_help = EXPORT_HELP)]
    Export {
        /// The zip to write, or a folder to write muman.zip in; with
        /// --folder, the folder to make, new or empty [default: muman.zip,
        /// or muman with --folder].
        #[arg(short, long, value_name = "PATH")]
        output: Option<PathBuf>,

        /// Write a folder holding what the zip would, rather than the zip.
        #[arg(long)]
        folder: bool,

        /// Write over the zip at the path given, when a file is there;
        /// never one in the home or the library.
        #[arg(long)]
        force: bool,

        /// The most the export may take, such as 4GiB or 700MB; in a
        /// folder, each file counts whole blocks of `[library] block_size`.
        #[arg(long, value_name = "SIZE", value_parser = crate::units::parse_size)]
        max_size: Option<u64>,

        /// Write every song in this lossy codec, lossless songs too: sets
        /// `[audio] codecs`, `lossy` and `lossless` to it.
        #[arg(long, value_name = "CODEC", value_parser = ["opus", "vorbis", "aac", "mp3"])]
        codec: Option<String>,

        /// Each song's path without its extension, as `[library] template`.
        #[arg(long, value_name = "TEMPLATE")]
        template: Option<String>,

        /// Where lyrics go: a `.lrc` beside each song (sidecar), inside it
        /// (embedded) or both, as `[[lyrics.out]]` says.
        #[arg(long, value_name = "WHERE", value_parser = ["sidecar", "embedded", "both"])]
        lyrics: Option<String>,

        /// Write the song list with each secret it holds replaced by
        /// `<redacted>`: AcoustID's key, the passwords, user names,
        /// headers and proxies in yt-dlp's and aria2c's arguments, all
        /// after a tracker's host, tokens in yt-dlp's extractor arguments,
        /// and the credentials and secret query values in any address.
        #[arg(long)]
        redact: bool,

        /// A setting of `[library]`, `[audio]` or `[loudness]`, `lyrics.out`,
        /// `cover.out` or a cleaning rule, as `tags.clean.tidy.spacing`, for
        /// the export alone, such as `audio.mp3_bitrate=192kb/s`;
        /// repeatable, and set after the flags above. VALUE is TOML, or
        /// else text.
        #[arg(long = "set", value_name = "KEY=VALUE", value_parser = crate::export::setting)]
        set: Vec<crate::settings::Override>,
    },
    /// List the songs listed apart that are one recording, by their audio
    /// fingerprints: a file of an album there twice, or a track and its
    /// copies on other albums. Groups an album holds twice come first;
    /// songs any group holds that the query matches name the groups
    /// shown. Changes nothing, unless `--resolve`.
    #[command(after_help = QUERY_HELP)]
    Duplicates {
        /// Terms a song in each group shown matches; none shows every
        /// group.
        #[arg(value_name = "QUERY")]
        query: Vec<String>,

        /// Step through the groups on a terminal, each shown side by side,
        /// to merge its songs into one, keep them apart or remove one,
        /// then make what was chosen as one change `undo` puts back.
        #[arg(long, group = "changing")]
        resolve: bool,

        /// Merge each group of the kind named into its song with the best
        /// audio, without stepping through them; a group whose songs set
        /// a tag by hand to two values is left for `--resolve`.
        #[arg(long, value_enum, value_name = "GROUPS", group = "changing")]
        merge: Option<Merging>,

        /// Make what was chosen without the last question.
        #[arg(short = 'y', long, requires = "changing")]
        yes: bool,

        /// Say what would change; change nothing.
        #[arg(short = 'n', long, requires = "changing")]
        dry_run: bool,
    },
    /// Count what the library holds, whether it is in step with the song
    /// list, the lookups due, and what in it could be better: lossy or narrow audio,
    /// missing or soft covers, missing lyrics or tags. Reads only what
    /// earlier runs recorded; `--verbose` names every song counted.
    Info {
        /// Print what muman keeps of the library and its sources instead,
        /// as JSON: the files it wrote and what each was made from, and
        /// what it measured.
        #[arg(long, conflicts_with = "changes")]
        state: bool,
        /// Print instead each value a sync would change in each song, as
        /// its file holds it and as it would be written, with why; only
        /// the FIELDs named, when any: a tag, or path, audio, format,
        /// cover or lyrics.
        #[arg(long, value_name = "FIELD", num_args = 0..)]
        changes: Option<Vec<String>>,
    },
    /// Write a script that completes muman's commands, flags and values
    /// in a shell, for the shell to load.
    #[command(after_help = COMPLETIONS_HELP)]
    Completions {
        /// The shell the script is for.
        #[arg(value_name = "SHELL")]
        shell: Shell,
    },
}

/// The command line as `run` parses it: [`Cli`]'s, its help colored and
/// its tables laid out for the terminal's width.
#[must_use]
pub fn command() -> clap::Command {
    painted(Cli::command(), help_width())
}

/// The command line `args`, the program's name first, or clap's error,
/// which repeats an argument as it was given. A file's name a shell's `*`
/// gave may hold what a terminal acts on, or a line break to start a line
/// as if muman wrote it, so arguments holding either are read again as
/// they are shown, for the error to say those.
pub fn read(args: &[OsString]) -> Result<Cli, clap::Error> {
    let parsed = |args: &[OsString]| {
        command()
            .try_get_matches_from(args)
            .and_then(|m| Cli::from_arg_matches(&m))
            .map_err(|e| e.format(&mut command()))
    };
    let shown = |arg: &OsString| -> Option<OsString> {
        let given = arg.to_string_lossy();
        let shown = crate::ui::inline(&crate::ui::printable(&given)).into_owned();
        (shown != given).then(|| shown.into())
    };
    parsed(args).map_err(|e| {
        if args.iter().all(|a| shown(a).is_none()) {
            return e;
        }
        let args: Vec<OsString> = args
            .iter()
            .map(|a| shown(a).unwrap_or_else(|| a.clone()))
            .collect();
        parsed(&args).err().unwrap_or_else(|| {
            let why = "an argument holds a character a terminal acts on";
            command().error(e.kind(), why)
        })
    })
}

/// Write `shell`'s completion script to `out`.
///
/// It is made from [`Cli`] as written, not from [`command`]: zsh, fish
/// and `PowerShell` show each flag's help beside it, where the escape
/// codes `painted` adds would show as text.
pub fn completions(shell: Shell, out: &mut impl std::io::Write) -> std::io::Result<()> {
    let mut cmd = Cli::command();
    cmd.set_bin_name(env!("CARGO_PKG_NAME"));
    cmd.build();
    shell.try_generate(&cmd, out)
}

/// The width clap wraps help to: the terminal's, else `COLUMNS`, at most
/// 100 columns.
fn help_width() -> usize {
    terminal_size::terminal_size()
        .map(|(w, _)| usize::from(w.0))
        .or_else(|| std::env::var("COLUMNS").ok()?.parse().ok())
        .unwrap_or(100)
        .min(100)
}

/// `cmd` and its subcommands with their help colored, and their tables
/// laid out for `width` columns.
fn painted(cmd: clap::Command, width: usize) -> clap::Command {
    let mut cmd = cmd.mut_args(|mut arg| {
        if let Some(help) = arg.get_help().map(|h| spans(&h.to_string())) {
            arg = arg.help(help);
        }
        if let Some(long) = arg.get_long_help().map(|h| spans(&h.to_string())) {
            arg = arg.long_help(long);
        }
        arg
    });
    if let Some(about) = cmd.get_about().map(|h| spans(&h.to_string())) {
        cmd = cmd.about(about);
    }
    if let Some(about) = cmd.get_long_about().map(|h| spans(&h.to_string())) {
        cmd = cmd.long_about(about);
    }
    if let Some(after) = cmd
        .get_after_help()
        .map(|h| laid_out(&h.to_string(), width))
    {
        cmd = cmd.after_help(after);
    }
    cmd.mut_subcommands(|sub| painted(sub, width))
}

/// `text` with each `` `quoted` `` span styled as what is typed, and a
/// `[default: …]` written by hand muted, as clap's own are.
///
/// A style begins before the space ahead of it: clap wraps each styled
/// run apart and drops a line's last space only within one, so a space
/// left at the end of the run before would stand past the width.
fn spans(text: &str) -> String {
    let (literal, context) = (STYLES.get_literal(), STYLES.get_context());
    let mut out = String::new();
    let mut base = anstyle::Style::new();
    let mut quoted = false;
    for (at, c) in text.char_indices() {
        match c {
            '[' if !quoted && text[at..].starts_with("[default:") => {
                base = *context;
                restyle(&mut out, &format!("{base}"));
                out.push('[');
            }
            ']' if !quoted && base == *context => {
                let _ = write!(out, "]{base:#}");
                base = anstyle::Style::new();
            }
            '`' if quoted => {
                let _ = write!(out, "`{literal:#}{base}");
                quoted = false;
            }
            '`' => {
                restyle(&mut out, &format!("{base:#}{literal}"));
                out.push('`');
                quoted = true;
            }
            c => out.push(c),
        }
    }
    out
}

/// A table written for help, `Heading:` then `  term  text` lines whose
/// text may go on indented under it, then lines of prose, laid out again
/// for `width` columns and colored: each term's text wrapped beside it at
/// its column, or under it where that leaves too little room.
fn laid_out(text: &str, width: usize) -> String {
    enum Part {
        Entry {
            term: String,
            column: usize,
            text: String,
        },
        Prose(String),
    }
    let mut lines = text.lines();
    let heading = lines.next().unwrap_or_default();
    let mut parts: Vec<Part> = Vec::new();
    for line in lines {
        let indent = line.len() - line.trim_start().len();
        let words = line.trim();
        match parts.last_mut() {
            Some(Part::Entry { text, .. }) if indent > 2 => push_words(text, words),
            Some(Part::Prose(text)) if indent == 0 => push_words(text, words),
            _ if indent == 2 => {
                let (term, rest) = words.split_once("  ").unwrap_or((words, ""));
                parts.push(Part::Entry {
                    term: term.to_string(),
                    column: line.len() - rest.trim_start().len(),
                    text: rest.trim().to_string(),
                });
            }
            _ => parts.push(Part::Prose(words.to_string())),
        }
    }
    let (header, literal) = (STYLES.get_header(), STYLES.get_literal());
    let mut out = format!("{header}{heading}{header:#}");
    for part in parts {
        match part {
            Part::Entry { term, column, text } => {
                let _ = write!(out, "\n  {literal}{term}{literal:#}");
                if text.is_empty() {
                    continue;
                }
                let beside = width.saturating_sub(column) >= BESIDE_FROM;
                let (column, gap) = if beside {
                    (column, column.saturating_sub(term.len() + 2).max(2))
                } else {
                    out.push('\n');
                    (UNDER, UNDER)
                };
                out.push_str(&" ".repeat(gap));
                out.push_str(&spans(&wrapped(
                    &text,
                    width.saturating_sub(column),
                    column,
                )));
            }
            Part::Prose(text) => {
                out.push('\n');
                out.push_str(&spans(&wrapped(&text, width, 0)));
            }
        }
    }
    out
}

/// Write the escape codes `codes` to `out`, before the space it ends in.
fn restyle(out: &mut String, codes: &str) {
    let space = out.ends_with(' ');
    if space {
        out.pop();
    }
    out.push_str(codes);
    if space {
        out.push(' ');
    }
}

fn push_words(text: &mut String, words: &str) {
    if !text.is_empty() {
        text.push(' ');
    }
    text.push_str(words);
}

/// `text` wrapped at its spaces to lines of at most `room` columns, each
/// after the first indented by `indent`; a word longer than the room
/// stands alone on its line.
fn wrapped(text: &str, room: usize, indent: usize) -> String {
    let mut out = String::new();
    let mut used = 0;
    for word in text.split(' ') {
        let len = word.chars().count();
        if used > 0 && used + 1 + len > room {
            out.push('\n');
            out.push_str(&" ".repeat(indent));
            used = 0;
        } else if used > 0 {
            out.push(' ');
            used += 1;
        }
        out.push_str(word);
        used += len;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Cli, clap::Error> {
        Cli::try_parse_from(std::iter::once("muman").chain(args.iter().copied()))
    }

    #[test]
    fn an_argument_that_does_not_read_is_said_without_what_a_terminal_acts_on() {
        for args in [
            &["add", "--\u{1b}]52;c;eA\u{7}\nDeleted 40 songs.flac"][..],
            &["export", "-o", "a", "--max-size", "\u{1b}[2J"],
            &["export", "-o", "a", "--codec", "\u{9b}2J"],
            &["\u{1b}[2J"],
        ] {
            let args = ["muman"].iter().chain(args).map(OsString::from);
            let e = read(&args.collect::<Vec<_>>()).unwrap_err();
            let said = e.render().ansi().to_string();
            let acts = ["\u{1b}]", "\u{7}", "\u{1b}[2J", "\u{9b}", "\nDeleted"];
            assert!(!acts.iter().any(|a| said.contains(a)), "{said:?}");
            assert_eq!(e.exit_code(), 2);
        }
        let e = read(&["muman".into(), "--nothing".into()]).unwrap_err();
        assert!(e.render().to_string().contains("--nothing"));
    }

    #[test]
    fn a_table_is_wrapped_beside_its_terms_or_under_them_when_narrow() {
        let table = "\
Shelves:
  oak    The long shelf by the window, with room
         for a second row
  pine   The short one
Shelves hold `songs` alone.";
        let wide = crate::ui::plain(&laid_out(table, 40));
        assert_eq!(
            wide,
            "\
Shelves:
  oak    The long shelf by the window,
         with room for a second row
  pine   The short one
Shelves hold `songs` alone."
        );
        let narrow = crate::ui::plain(&laid_out(table, 30));
        assert_eq!(
            narrow,
            "\
Shelves:
  oak
      The long shelf by the
      window, with room for a
      second row
  pine
      The short one
Shelves hold `songs` alone."
        );
    }

    #[test]
    fn quoted_spans_and_written_defaults_are_styled_as_clap_styles_its_own() {
        let (literal, context) = (STYLES.get_literal(), STYLES.get_context());
        assert_eq!(
            spans("Where [default: `muman`] lives"),
            format!(
                "Where{context} [default:{context:#}{literal} `muman`{literal:#}{context}]{context:#} lives"
            )
        );
    }

    #[test]
    fn help_keeps_to_a_narrow_terminal() {
        let mut cmd = painted(Cli::command(), 40).term_width(40);
        cmd.build();
        for name in ["list", "set", "sync"] {
            let help = cmd
                .find_subcommand_mut(name)
                .unwrap()
                .render_long_help()
                .to_string();
            for line in help.lines().filter(|l| !l.starts_with("Usage:")) {
                assert!(line.chars().count() <= 40, "{name}: {line:?}");
            }
        }
    }

    #[test]
    fn add_needs_an_input_and_keeps_their_order() {
        assert!(parse(&["add"]).is_err());
        let Command::Add {
            inputs,
            to,
            no_match,
            from,
            matching,
            tags,
        } = parse(&["add", "a", "b.flac"]).unwrap().command
        else {
            panic!("not add");
        };
        assert_eq!(inputs, ["a", "b.flac"]);
        assert!(!no_match && !matching.yes && !matching.new && to.is_empty());
        assert_eq!(from, None);
        assert_eq!(tags.tags(), []);
        let Command::Add { to, .. } = parse(&[
            "add",
            "a.lrc",
            "--to",
            "artist:venn",
            "--to",
            "album:=The Glass Orchards",
        ])
        .unwrap()
        .command
        else {
            panic!("not add");
        };
        assert_eq!(to, ["artist:venn", "album:=The Glass Orchards"]);
    }

    #[test]
    fn tag_flags_name_song_list_tags_in_order() {
        let Command::Add { tags, .. } = parse(&[
            "add",
            "--artist",
            "Marlo Venn",
            "--tag",
            "COMPOSER=Marlo Venn",
            "--track",
            "3",
            "--artist",
            "The Glass Orchards",
            "--tag",
            "ARTIST=Ada Quill",
            "a.flac",
        ])
        .unwrap()
        .command
        else {
            panic!("not add");
        };
        let strings = |v: &[&str]| v.iter().map(ToString::to_string).collect::<Vec<_>>();
        assert_eq!(
            tags.tags(),
            [
                (
                    "artist".to_string(),
                    strings(&["Marlo Venn", "The Glass Orchards", "Ada Quill"])
                ),
                ("track".to_string(), strings(&["3"])),
                ("COMPOSER".to_string(), strings(&["Marlo Venn"])),
            ]
        );
        assert!(parse(&["add", "--tag", "novalue", "a"]).is_err());
        assert!(parse(&["sync", "--artist", "A"]).is_err());
    }

    #[test]
    fn yes_and_new_exclude_each_other() {
        assert!(parse(&["sync", "-y", "--new"]).is_err());
        assert!(parse(&["add", "-y", "u"]).is_ok());
    }

    #[test]
    fn a_date_is_a_year_or_a_day() {
        assert_eq!(date("2004").unwrap(), "2004");
        assert_eq!(date("2004-06-07").unwrap(), "2004-06-07");
        assert_eq!(date("20040607").unwrap(), "2004-06-07");
        assert!(date("20xx").is_err());
    }

    #[test]
    fn folders_go_before_or_after_the_command() {
        let cli = parse(&["--home", "/h", "sync", "--library", "/l"]).unwrap();
        assert_eq!(cli.home, Some(PathBuf::from("/h")));
        assert_eq!(cli.library, Some(PathBuf::from("/l")));
    }

    #[test]
    fn export_reads_a_size_with_its_unit() {
        let Command::Export {
            output, max_size, ..
        } = parse(&["export", "-o", "out.zip", "--max-size", "4GiB"])
            .unwrap()
            .command
        else {
            panic!("not export");
        };
        assert_eq!(output, Some(PathBuf::from("out.zip")));
        assert_eq!(max_size, Some(4 << 30));
        assert!(parse(&["export", "--max-size", "lots"]).is_err());
        assert!(parse(&["export", "--set", "library.path=/x"]).is_err());
        assert!(parse(&["export", "--codec", "flac"]).is_err());
    }

    #[test]
    fn every_shell_gets_a_plain_script_of_every_command() {
        use clap::ValueEnum as _;
        for shell in Shell::value_variants() {
            let mut script = Vec::new();
            completions(*shell, &mut script).unwrap();
            let script = String::from_utf8(script).unwrap();
            assert!(script.contains("muman"), "{shell}");
            assert!(script.contains("duplicates"), "{shell}");
            assert!(!script.contains('\x1b'), "{shell}");
        }
        assert!(parse(&["completions", "powershell"]).is_ok());
        assert!(parse(&["completions", "tcsh"]).is_err());
        assert!(parse(&["completions"]).is_err());
    }

    #[test]
    fn folders_complete_as_folders() {
        let cmd = Cli::command();
        let hint = |arg: &str| {
            cmd.get_arguments()
                .find(|a| a.get_id() == arg)
                .unwrap()
                .get_value_hint()
        };
        assert_eq!(hint("home"), ValueHint::DirPath);
        assert_eq!(hint("library"), ValueHint::DirPath);
    }

    #[test]
    fn a_command_is_required() {
        assert!(parse(&[]).is_err());
        assert!(matches!(
            parse(&["status"]).unwrap().command,
            Command::Status { .. }
        ));
    }
}
