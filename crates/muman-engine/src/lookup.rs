//! A song looking other sources up: each provider a song asks until it
//! has what that provider's `until` names, unless a `skip` query or the
//! song's own `lookups` leaves it out, made unless one made the same way
//! found something, or found nothing lately. What a lookup finds joins
//! the song, and may start lookups of its own in the next round.
//!
//! Each lookup is recorded in the state by the source it was made from,
//! the provider looked up and that provider's `method`, with when and
//! what came of it; an AcoustID lookup that found a record keeps too every
//! recording AcoustID named, with the releases each is on
//! ([`State::candidates`]), which no pick reads. A song's record of a
//! provider is the newest made from any of its sources. It is made again:
//!
//! | Recorded | Made again |
//! |---|---|
//! | Nothing | At once |
//! | Made another way | At once, unless it found a source the song lists |
//! | Found nothing, or an instrumental | After the provider's `recheck` |
//! | Failed | After an hour, doubling with each failure, up to a week |
//! | Found a source the song lists that falls short | After `recheck`, doubling each time it is found again unchanged, up to 90 days |
//! | Found a source, or declined | Never |
//!
//! A source the song lists from the provider is judged by what it gives
//! itself, not by what the song resolves to: it falls short when it
//! lacks a condition of `until` the song lacks too. A cover that loses to
//! a square one, or lyrics a pin passes over, never makes a lookup that
//! would find the same record again. A record that falls short is asked
//! about again in its provider's own way: LRCLIB is searched again, as a
//! better record may have joined it; a MusicBrainz record or a Cover Art
//! Archive cover is fetched again by its ID, which a search would find
//! again; a YouTube video is never looked for again, a search costing a
//! listing and downloads that find the same upload. A record asked about
//! again replaces the stored copy when it differs, and its songs follow
//! it; one another song's lookup finds stays as kept, so no song's record
//! changes behind it. A MusicBrainz record fetched again that answers
//! under another ID, its recording merged into that one, takes the old
//! one's place in the song that asked. A record's wait counts from its
//! song's newest lookup of the provider, whatever that found.
//!
//! A lookup a service refused for going too fast, after the retries
//! [`crate::http::Service`] makes, or that reached no server, as when the
//! network is down ([`crate::http::Unreachable`]), is recorded as nothing
//! at all: it and the provider's other lookups that run, in its later
//! rounds too, are put off to the next run, rather than each waiting out
//! its timeout and then a failure's backoff. A lookup put off is still
//! due, so one that waits for it, as a search by name waits for AcoustID,
//! waits to the next run too. A service that answered with an error, or
//! with what does not read, failed that lookup alone.
//!
//! A listed record the store no longer holds is fetched again by its ID
//! ([`refetch`]); one that fails, or that its service no longer has,
//! waits as a source yt-dlp fetches does, an hour doubling, recorded in
//! the state's `failures`. One answered under another ID is kept under
//! that ID, which every song listing it takes in its place, so it is not
//! fetched again on every run; a record the store holds under that ID
//! stays as kept.
//!
//! A song makes at most one lookup per provider a run, so a release and
//! its upload never look each other up in turn. A MusicBrainz record the
//! song lists counts for AcoustID too, so a search by name never follows
//! a fingerprint's find. Its MusicBrainz lookup waits while its AcoustID
//! lookup is due, since both find a MusicBrainz record and the
//! fingerprint names the recording surer than its names do; its Cover Art
//! Archive lookup waits while either is due, so it asks for the release
//! group the record names rather than searching for the album by its
//! names. A round AcoustID or MusicBrainz answered is followed by another
//! even when nothing joined, so a song AcoustID could not place is
//! searched for by name, and its cover looked up, in the same run. Each
//! round measures what the conditions read, makes its lookups and fetches
//! what they found, without holding the run's lock; what one round adds
//! may make the next due. A provider's `per_run` cap lets a backlog, as
//! the first sync of a library never looked up has, drain over several
//! runs rather than all at once on a free service. `sync --until-done`
//! lifts the cap and the number of rounds, and asks again at once what
//! failed, so one run leaves nothing due; it still makes each lookup once
//! a run, at each service's pace.
//!
//! `sync --rematch` also renews what a song's MusicBrainz record was
//! found by, however full the song is: a record AcoustID found is asked
//! of AcoustID again, whose find takes its place in that song alone,
//! another song sharing it keeping it, and goes when AcoustID now names
//! none; any other is fetched again by its ID. So records kept by an
//! earlier muman, or picked by an earlier ranking, catch up in one run.
//!
//! A YouTube Music track found later is fetched beside its upload and
//! joins the song; the upload stays a source when the two are one
//! recording, else the track takes its key. An LRCLIB or MusicBrainz
//! record found is kept in the store and joins the song, even when
//! another song lists it already, as another release of one recording
//! does: a record is data songs share. A video the run already knows,
//! listed, removed or replaced, is recorded found but never added again.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::io::Write;
use std::path::{Path, PathBuf};

use std::sync::OnceLock;

use crate::http::{self, HttpTransport, Throttle};
use anyhow::{Context, Result, anyhow};

use crate::acoustid;
use crate::acquire::{self, Acquire};
use crate::align::Alignment;
use crate::coverart;
use crate::dirs::Dirs;
use crate::facts::Facts;
use crate::lrclib::{self, Found, Query, Record};
use crate::manifest::LookupsOff;
use crate::manifest::{Edit, Manifest};
use crate::music::watch_url;
use crate::music::{self, Entry};
use crate::musicbrainz::{self, Mbid};
use crate::parallel;
use crate::provider::{COVERART, LRCLIB, MUSICBRAINZ, Provider};
use crate::providers::ProviderRules;
use crate::query::{self as songs, View};
use crate::query::{Holds, QueryMatch};
use crate::reconcile::{self, Measuring};
use crate::resolve::{self, Resolved};
use crate::runner::Runner;
use crate::source::SourceKey;
use crate::state::{self, Looked, Outcome, State};
use crate::store::{Located, Store};
use crate::tags::Field;

/// The recordings AcoustID names that an AcoustID lookup fetches at most,
/// passing over those whose comment names the other mix than the song's.
const MIX_TRIES: usize = 3;

/// Rounds of lookups one run makes: what one round finds starts lookups
/// of the next, as an upload's release then finds the release's lyrics.
/// `sync --until-done` goes on until a round has nothing left to ask.
pub const ROUNDS: usize = 3;

pub use crate::provider::ORDER;

/// How a provider's lookups are made; a lookup made another way is due
/// again.
#[must_use]
pub fn method(p: Provider) -> &'static str {
    match p {
        Provider::YouTubeMusic => "youtube-music/2",
        Provider::YouTube => "youtube/1",
        Provider::Lrclib => "lrclib/2",
        Provider::MusicBrainz => "musicbrainz/1",
        Provider::AcoustId => "acoustid/1",
        Provider::CoverArt => "coverart/2",
        Provider::Manual => "manual",
    }
}

/// A lookup due: the song, the source it is made from, and what it finds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Due {
    pub song: usize,
    pub from: SourceKey,
    pub find: Provider,
    /// The record the song lists from the provider, which falls short,
    /// with how many times it was found again unchanged: fetched again by
    /// its ID, or for LRCLIB searched for again.
    pub again: Option<(SourceKey, u32)>,
}

/// How a run asks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Ask {
    /// Make every lookup now, whatever its record says: `sync --rematch`.
    pub rematch: bool,
    /// Ask until nothing is due: no `per_run` cap, no limit of rounds,
    /// and what failed asked again at once: `sync --until-done`.
    pub persist: bool,
}

/// What a song's lookup of one provider comes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Due(Due),
    /// Waits while the song's lookup of this provider is due.
    Waits(Provider),
    /// Asked again then, in seconds since the Unix epoch.
    Later(u64),
    /// Asked no more: declined, or found a source the song took out.
    Never,
    /// Nothing left to ask: the song has what `until` names (`None`), or
    /// the source it lists from the provider gives all it can.
    Done(Option<SourceKey>),
    /// Left out by this `skip` query, or the song's own `lookups`.
    Skipped(String),
    /// The provider is turned off.
    Off,
    /// No output writes what it finds, or the song pins its own.
    Unwritten,
    /// Why the song cannot ask it.
    CannotAsk(&'static str),
}

impl fmt::Display for Verdict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Due(d) => match &d.again {
                Some((key, _)) => write!(f, "asks now about {key}, which falls short"),
                None => f.write_str("asks now"),
            },
            Self::Waits(p) => write!(f, "waits for {p}"),
            Self::Later(at) => write!(f, "again on {}", date_of(*at)),
            Self::Never => f.write_str("never again: declined, or what it found was taken out"),
            Self::Done(None) => f.write_str("done: the song has what `until` names"),
            Self::Done(Some(key)) => write!(f, "done: {key} gives what it can"),
            Self::Skipped(why) => write!(f, "skipped: {why}"),
            Self::Off => f.write_str("off"),
            Self::Unwritten => f.write_str("not sought: no output writes it, or the song pins it"),
            Self::CannotAsk(why) => write!(f, "cannot ask: {why}"),
        }
    }
}

/// What a Cover Art Archive lookup asks for a resolved song: its album
/// and album artist, and the MusicBrainz IDs it names of them.
#[must_use]
pub fn cover_query_of(r: &Resolved) -> Option<coverart::Query> {
    let tag = |f: Field| {
        r.plan
            .tags
            .iter()
            .find(|(k, _)| k == f.vorbis())
            .and_then(|(_, v)| v.first().cloned())
            .filter(|v| !v.trim().is_empty())
    };
    Some(coverart::Query {
        album: tag(Field::Album)?,
        album_artist: tag(Field::AlbumArtist).or_else(|| tag(Field::Artist))?,
        release_group: tag(Field::MusicBrainzReleaseGroupId),
        release: tag(Field::MusicBrainzAlbumId),
    })
}

/// Whether a song resolves to an album a source or the song list names,
/// rather than a single named for its title.
fn album_of(r: Option<&Resolved>) -> bool {
    r.is_some_and(|r| {
        r.why
            .tags
            .iter()
            .any(|t| t.key == Field::Album.vorbis() && t.from != resolve::SINGLE)
    })
}

/// What an LRCLIB or MusicBrainz lookup asks for a resolved song: its
/// title, first artist, album and length; no album for a single named
/// for its title, which no source names. A song lacking any but the
/// album is asked of neither.
#[must_use]
pub fn query_of(r: &Resolved, facts: &BTreeMap<SourceKey, Facts>) -> Option<Query> {
    Some(Query {
        title: tag_of(r, Field::Title)?,
        artist: tag_of(r, Field::Artist)?,
        album: tag_of(r, Field::Album).filter(|_| album_of(Some(r))),
        seconds: facts.get(&r.plan.audio.key)?.length()?,
        mono: facts.get(&r.plan.audio.key).and_then(mono_of),
    })
}

/// Whether a source's audio is mono: one channel, or two that the default
/// stereo measure finds alike. Audio past two channels is not.
fn mono_of(facts: &Facts) -> Option<bool> {
    let audio = facts.audio.as_ref()?;
    if audio.channels != 2 {
        return Some(audio.channels == 1);
    }
    Some(!audio.quality?.is_stereo(crate::quality::STEREO_INCOHERENCE))
}

/// What an AcoustID lookup asks for a resolved song: the print and length
/// of its audio, with what names and album its own sources give it
/// ([`own_tag`]). A song whose audio lacks either is not asked.
#[must_use]
pub fn print_query_of(r: &Resolved, facts: &BTreeMap<SourceKey, Facts>) -> Option<acoustid::Query> {
    let audio = facts.get(&r.plan.audio.key)?;
    Some(acoustid::Query {
        print: audio.print.clone()?,
        seconds: audio.length()?,
        title: own_tag(r, audio, Field::Title),
        artist: own_tag(r, audio, Field::Artist),
        album: own_tag(r, audio, Field::Album).filter(|_| album_of(Some(r))),
        mono: mono_of(audio),
    })
}

/// The first value of `f` a resolved song writes, where it is its own
/// sources' or set by hand; else, as a MusicBrainz record or the songs
/// agreeing on a spelling gave it, the one its audio's source offers: a
/// record found by the last lookup would hold the next to itself, so
/// asking again could only ever refuse the right recording.
fn own_tag(r: &Resolved, audio: &Facts, f: Field) -> Option<String> {
    let own = r.why.tags.iter().find(|w| w.key == f.vorbis()).is_none_or(|w| {
        // A value written in the house style is the style's, not a source's.
        let styled = w.cleaned.contains(&"style");
        let sourced = matches!(w.from.as_str(), "song.tags" | "album.tags")
            || SourceKey::parse(&w.from).is_ok_and(
                |k| !matches!(k, SourceKey::Remote { site, .. } if site == crate::provider::MUSICBRAINZ),
            );
        !styled && sourced
    });
    if own {
        return tag_of(r, f);
    }
    audio
        .tags
        .get(&f)
        .filter(|o| o.structured)
        .and_then(|o| o.values.first().cloned())
}

/// The first value a resolved song writes for `f`.
fn tag_of(r: &Resolved, f: Field) -> Option<String> {
    r.plan
        .tags
        .iter()
        .find(|(k, _)| k == f.vorbis())
        .and_then(|(_, v)| v.first().cloned())
}

/// The day `secs` after the Unix epoch falls on, in UTC, as `2026-11-04`.
fn date_of(secs: u64) -> String {
    i64::try_from(secs)
        .ok()
        .and_then(|s| chrono::DateTime::<chrono::Utc>::from_timestamp(s, 0))
        .unwrap_or(chrono::DateTime::<chrono::Utc>::MAX_UTC)
        .format("%Y-%m-%d")
        .to_string()
}

/// Every lookup due, a song's for each provider at most once.
pub fn due(
    manifest: &Manifest,
    state: &State,
    planned: &[(usize, Resolved)],
    now: u64,
    ask: Ask,
) -> Result<Vec<Due>> {
    Ok(verdicts(manifest, state, planned, now, ask)?
        .into_iter()
        .filter_map(|(_, _, v)| match v {
            Verdict::Due(d) => Some(d),
            _ => None,
        })
        .collect())
}

/// What each song's lookup of each provider comes to, by song, in
/// [`ORDER`].
pub fn verdicts(
    manifest: &Manifest,
    state: &State,
    planned: &[(usize, Resolved)],
    now: u64,
    ask: Ask,
) -> Result<Vec<(usize, Provider, Verdict)>> {
    judge(manifest, state, planned, now, ask, &BTreeSet::new())
}

/// The lookups due that a run has not made yet, `asked` those it made.
fn due_in(
    manifest: &Manifest,
    state: &State,
    planned: &[(usize, Resolved)],
    ask: Ask,
    asked: &BTreeSet<(SourceKey, Provider)>,
) -> Result<Vec<Due>> {
    Ok(
        judge(manifest, state, planned, state::now_secs(), ask, asked)?
            .into_iter()
            .filter_map(|(_, _, v)| match v {
                Verdict::Due(d) => Some(d),
                _ => None,
            })
            .collect(),
    )
}

/// [`verdicts`], a lookup in `asked`, made already this run, no longer
/// due, nor waited for.
fn judge(
    manifest: &Manifest,
    state: &State,
    planned: &[(usize, Resolved)],
    now: u64,
    ask: Ask,
    asked: &BTreeSet<(SourceKey, Provider)>,
) -> Result<Vec<(usize, Provider, Verdict)>> {
    let config = &manifest.providers;
    let records = Records::of(state);
    let resolved: HashMap<usize, &Resolved> = planned.iter().map(|(n, r)| (*n, r)).collect();
    let views: Vec<View> = manifest
        .songs
        .iter()
        .enumerate()
        .map(|(n, song)| songs::view_of(song, resolved.get(&n).copied(), &state.facts))
        .collect();
    let extractors = songs::extractors(manifest);
    let mut skips: BTreeMap<Provider, Vec<(&str, songs::Query)>> = BTreeMap::new();
    for p in ORDER {
        for text in config.skips(p) {
            // The song list refused a field no song has as it was read;
            // `status` names the query whatever it skips.
            let q = songs::parse_text(text, &extractors)
                .with_context(|| format!("[providers] skip: `{text}`"))?;
            skips.entry(p).or_default().push((text, q));
        }
    }
    let out = Outputs {
        lyrics: !manifest.settings.lyrics.out.is_empty(),
        cover: !manifest.settings.cover.out.is_empty(),
    };
    let mut found = Vec::new();
    for (n, song) in manifest.songs.iter().enumerate() {
        let asking = Asking {
            n,
            song,
            view: &views[n],
            resolved: resolved.get(&n).copied(),
            state,
            records: &records,
            now,
            ask,
        };
        let mut mine: Vec<(Provider, Verdict)> = ORDER
            .into_iter()
            .map(|p| {
                let skipped = skips
                    .get(&p)
                    .and_then(|s| s.iter().find(|(_, q)| q.matches(&views[n])))
                    .map(|(text, _)| (*text).to_string());
                (p, asking.verdict(p, config, skipped, out))
            })
            .collect();
        for (_, v) in &mut mine {
            if let Verdict::Due(d) = v
                && asked.contains(&(d.from.clone(), d.find))
            {
                *v = Verdict::Later(now);
            }
        }
        let is_due = |mine: &[(Provider, Verdict)], p: Provider| {
            mine.iter()
                .any(|(q, v)| *q == p && matches!(v, Verdict::Due(_)))
        };
        let waits = [
            (Provider::MusicBrainz, vec![Provider::AcoustId]),
            (
                Provider::CoverArt,
                vec![Provider::AcoustId, Provider::MusicBrainz],
            ),
        ];
        for (p, after) in waits {
            if let Some(first) = after.into_iter().find(|a| is_due(&mine, *a))
                && let Some((_, v)) = mine
                    .iter_mut()
                    .find(|(q, v)| *q == p && matches!(v, Verdict::Due(_)))
            {
                *v = Verdict::Waits(first);
            }
        }
        found.extend(mine.into_iter().map(|(p, v)| (n, p, v)));
    }
    Ok(found)
}

/// Whether any output writes lyrics, and covers.
#[derive(Debug, Clone, Copy)]
struct Outputs {
    lyrics: bool,
    cover: bool,
}

/// One song as its lookups are decided.
struct Asking<'a> {
    n: usize,
    song: &'a crate::manifest::Song,
    view: &'a View,
    resolved: Option<&'a Resolved>,
    state: &'a State,
    records: &'a Records<'a>,
    now: u64,
    ask: Ask,
}

/// A state's lookups by the source each was made from.
struct Records<'a>(HashMap<&'a SourceKey, Vec<&'a Looked>>);

impl<'a> Records<'a> {
    fn of(state: &'a State) -> Self {
        let mut by: HashMap<&SourceKey, Vec<&Looked>> = HashMap::new();
        for l in &state.lookups {
            by.entry(&l.from).or_default().push(l);
        }
        Self(by)
    }

    /// The newest lookup of any of `finds` made from any of `sources`: a
    /// song's record of a provider, whichever of its sources it was made
    /// from.
    fn newest(&self, sources: &[SourceKey], finds: &[Provider]) -> Option<&'a Looked> {
        sources
            .iter()
            .filter_map(|k| self.0.get(k))
            .flatten()
            .copied()
            .filter(|l| finds.iter().any(|p| l.find == p.name()))
            .max_by_key(|l| l.at)
    }
}

impl Asking<'_> {
    /// What the song's lookup of `p` comes to, `skipped` naming the
    /// `skip` query that leaves it out, if any.
    fn verdict(
        &self,
        p: Provider,
        config: &crate::providers::Config,
        skipped: Option<String>,
        out: Outputs,
    ) -> Verdict {
        let song = self.song;
        let facts = &self.state.facts;
        let settings = config.settings(p);
        if !config.on(p) {
            return Verdict::Off;
        }
        match &song.lookups_off {
            LookupsOff::All => return Verdict::Skipped("the song sets lookups = false".into()),
            off if off.covers(p) => {
                return Verdict::Skipped(format!("the song sets lookups.{p} = false"));
            }
            _ => {}
        }
        if let Some(query) = skipped {
            return Verdict::Skipped(format!("[providers] skip '{query}'"));
        }
        let lyrics = matches!(p, Provider::YouTube | Provider::Lrclib);
        if (lyrics && (!out.lyrics || song.lyrics.is_some()))
            || (p == Provider::CoverArt && (!out.cover || song.cover.is_some()))
        {
            return Verdict::Unwritten;
        }
        let kinds: Vec<(&SourceKey, Provider)> = song
            .sources
            .iter()
            .filter_map(|k| Some((k, Provider::of(k, facts.get(k))?)))
            .collect();
        // Rematched, a record from MusicBrainz is fetched again however full.
        let renews = self.ask.rematch
            && matches!(p, Provider::MusicBrainz | Provider::AcoustId)
            && kinds.iter().any(|(_, q)| *q == p.yields());
        if !renews && settings.until.iter().all(|c| c.holds(self.view)) {
            return Verdict::Done(None);
        }
        let of = |wanted: &[Provider]| {
            kinds
                .iter()
                .find(|(_, q)| wanted.contains(q))
                .map(|(k, _)| (*k).clone())
        };
        // What yt-dlp fetched from another site is of no provider, and asks
        // as a file of the user's own does.
        let fetched = || {
            song.sources
                .iter()
                .find(|k| k.site().is_some_and(|s| s != crate::source::YOUTUBE))
                .cloned()
        };
        let from = match p {
            Provider::YouTubeMusic => of(&[Provider::YouTube]),
            Provider::YouTube => of(&[Provider::YouTubeMusic]),
            _ => {
                of(&[Provider::Manual, Provider::YouTube, Provider::YouTubeMusic]).or_else(fetched)
            }
        };
        let Some(from) = from else {
            return Verdict::CannotAsk(match p {
                Provider::YouTubeMusic => "no YouTube upload to search from",
                Provider::YouTube => "no YouTube Music release to search from",
                _ => "no source of its own to ask from",
            });
        };
        let recheck = settings.recheck;
        if let Some(record) = of(&[p.yields()]) {
            return self.again(p, settings, from, record);
        }
        let r = self.resolved;
        let askable = match p {
            Provider::CoverArt => r.and_then(cover_query_of).is_some(),
            Provider::AcoustId => r
                .and_then(|r| print_query_of(r, &self.state.facts))
                .is_some(),
            p if p.kept() => self.query().is_some(),
            _ => true,
        };
        if !askable {
            return Verdict::CannotAsk(match p {
                Provider::CoverArt => "the song names no album and album artist",
                Provider::AcoustId => "its audio has no fingerprint or length",
                _ => "the song has no title, artist or length",
            });
        }
        let last = self.records.newest(&song.sources, &[p]);
        if !self.ask.rematch
            && let Some(l) = last
        {
            let failed = matches!(l.outcome, Outcome::Failed { .. });
            match l.again_at(recheck, &|k| song.has(k)) {
                _ if failed && self.ask.persist => {}
                None => return Verdict::Never,
                Some(at) if self.now < at => return Verdict::Later(at),
                Some(_) => {}
            }
        }
        Verdict::Due(Due {
            song: self.n,
            from,
            find: p,
            again: None,
        })
    }

    /// What the song's lookup of `p` comes to when it lists `record`, a
    /// source from it, asked from `from`: done when the record its newest
    /// lookup found, else `record`, gives what it can, else asked about
    /// again in the provider's own way, when that lookup's record says.
    fn again(
        &self,
        p: Provider,
        settings: &crate::providers::Settings,
        from: SourceKey,
        record: SourceKey,
    ) -> Verdict {
        let by_print = self
            .records
            .newest(&self.song.sources, &[Provider::AcoustId])
            .is_some_and(|l| l.outcome == Outcome::Found(record.clone()));
        if p == Provider::AcoustId && self.ask.rematch && by_print {
            return Verdict::Due(Due {
                song: self.n,
                from,
                find: p,
                again: Some((record, 0)),
            });
        }
        if matches!(
            p,
            Provider::YouTube | Provider::YouTubeMusic | Provider::AcoustId
        ) {
            return Verdict::Done(Some(record));
        }
        let facts = &self.state.facts;
        let finds: &[Provider] = if p == Provider::MusicBrainz {
            &[Provider::MusicBrainz, Provider::AcoustId]
        } else {
            &[p]
        };
        let last = self.records.newest(&self.song.sources, finds);
        let record = match last.map(|l| &l.outcome) {
            Some(Outcome::Found(k))
                if self.song.has(k) && Provider::of(k, facts.get(k)) == Some(p.yields()) =>
            {
                k.clone()
            }
            _ => record,
        };
        // A record not measured yet is judged once the round measures it.
        let Some(kept) = facts.get(&record) else {
            return Verdict::Done(Some(record));
        };
        let own = songs::source_view(&record, Some(kept));
        let short = settings
            .until
            .iter()
            .any(|c| !c.holds(self.view) && !c.holds(&own));
        let refetched = self.ask.rematch && p == Provider::MusicBrainz && !by_print;
        if !short && !refetched {
            return Verdict::Done(Some(record));
        }
        if p == Provider::Lrclib && self.query().is_none() {
            return Verdict::CannotAsk("the song has no title, artist or length");
        }
        let found = Outcome::Found(record.clone());
        let at = match last {
            None => Some(0),
            Some(l) if l.outcome == found => Some(l.short_again_at(settings.recheck)),
            Some(l) if self.ask.persist && matches!(l.outcome, Outcome::Failed { .. }) => Some(0),
            Some(l) => l.again_at(settings.recheck, &|k| self.song.has(k)),
        };
        if !self.ask.rematch {
            match at {
                None => return Verdict::Never,
                Some(at) if self.now < at => return Verdict::Later(at),
                Some(_) => {}
            }
        }
        Verdict::Due(Due {
            song: self.n,
            from,
            find: p,
            again: Some((
                record,
                last.filter(|l| l.outcome == found)
                    .map_or(0, |l| l.unchanged),
            )),
        })
    }

    fn query(&self) -> Option<Query> {
        self.resolved.and_then(|r| query_of(r, &self.state.facts))
    }
}

/// What one lookup found.
// Short-lived, so its size matters little.
#[expect(clippy::large_enum_variant)]
#[derive(Clone)]
enum Hit {
    /// The release of an upload: the upload's entry, the release's, and
    /// how their audio compared.
    Track(Entry, Entry, Option<Alignment>),
    /// An upload of a release with subtitles, the same recording.
    Upload(Entry, Alignment),
    Lyrics(Box<Record>),
    Instrumental,
    /// A MusicBrainz recording, and every recording AcoustID named when
    /// it found it by a print.
    Tags(Box<musicbrainz::Record>, Vec<acoustid::Candidate>),
    /// The front of the song's album, by its ID, and the file in scratch
    /// it waits in for its turn: a round may find hundreds.
    Cover(Mbid, PathBuf),
    Nothing,
}

/// A copy of `hit` for another song that asked the same: a song of the
/// same album.
fn again(hit: &Result<Hit>) -> Result<Hit> {
    match hit {
        Ok(h) => Ok(h.clone()),
        Err(e) => Err(http::put_off(e).unwrap_or_else(|| anyhow!("{e:#}"))),
    }
}

fn entry_of<R: Runner>(runner: &R, clients: &Clients<'_>, key: &SourceKey) -> Result<Entry> {
    let id = key.id().context("not a video")?;
    music::entries(
        &runner.output(&music::video_command(id, clients.ytdlp))?,
        clients.sites,
    )
    .into_iter()
    .next()
    .ok_or_else(|| anyhow!("yt-dlp listed nothing for {key}"))
}

/// The pace of a run's requests to each service, shared by every
/// thread, and the releases the run has looked up, so an album's songs
/// ask for theirs once a run, whichever round or refetch asks.
#[derive(Debug)]
pub struct Throttles {
    pub lrclib: Throttle,
    pub musicbrainz: Throttle,
    pub acoustid: Throttle,
    pub coverart: Throttle,
    pub releases: musicbrainz::Releases,
}

impl Throttles {
    /// The pace each service asks of a client.
    #[must_use]
    pub fn polite() -> Self {
        Self {
            lrclib: lrclib::throttle(),
            musicbrainz: musicbrainz::throttle(),
            acoustid: acoustid::throttle(),
            coverart: coverart::throttle(),
            releases: musicbrainz::Releases::default(),
        }
    }

    /// No spacing, for tests.
    #[must_use]
    pub fn none() -> Self {
        Self {
            lrclib: Throttle::none(),
            musicbrainz: Throttle::none(),
            acoustid: Throttle::none(),
            coverart: Throttle::none(),
            releases: musicbrainz::Releases::default(),
        }
    }
}

/// The services a run asks, at the addresses the song list sets.
struct Clients<'a> {
    lrclib: lrclib::Client<'a>,
    musicbrainz: musicbrainz::Client<'a>,
    /// Whether `[providers.musicbrainz]` is on.
    musicbrainz_on: bool,
    acoustid: acoustid::Client<'a>,
    coverart: &'a str,
    transport: &'a (dyn HttpTransport + Sync),
    throttle: &'a Throttle,
    sites: &'a crate::sites::Sites,
    ytdlp: &'a crate::download::Passed,
}

impl Clients<'_> {
    /// The Cover Art Archive, searching MusicBrainz for what a song's
    /// tags do not name while it is on.
    fn coverart(&self) -> coverart::Client<'_> {
        coverart::Client {
            base: self.coverart,
            transport: self.transport,
            throttle: self.throttle,
            musicbrainz: self.musicbrainz_on.then_some(&self.musicbrainz),
        }
    }
}

/// The base address the song list sets for a provider.
fn base(manifest: &Manifest, p: Provider) -> String {
    manifest
        .providers
        .settings(p)
        .url
        .clone()
        .unwrap_or_default()
}

/// What a song's lookups ask, of each kind it can be asked.
struct Asked<'a> {
    query: Option<&'a Query>,
    cover: Option<&'a coverart::Query>,
    print: Option<&'a acoustid::Query>,
    /// The album a MusicBrainz record asked about again named when kept,
    /// so it is fetched on the same release.
    album: Option<&'a str>,
}

fn look<R: Runner>(
    runner: &R,
    d: &Due,
    located: Option<&Located>,
    asked: &Asked<'_>,
    clients: &Clients<'_>,
    audio: &Path,
) -> Result<Hit> {
    let query = || {
        asked
            .query
            .context("the song has no title, artist or length")
    };
    Ok(match d.find {
        Provider::YouTubeMusic => {
            let entry = entry_of(runner, clients, &d.from)?;
            match acquire::lookup(runner, clients.sites, clients.ytdlp, &entry, audio)? {
                Some((track, a)) => Hit::Track(entry, track, a),
                None => Hit::Nothing,
            }
        }
        Provider::YouTube => {
            let entry = entry_of(runner, clients, &d.from)?;
            let path = &located.context("its file is not in the store")?.path;
            let own = acquire::local_envelope(runner, path)?;
            match acquire::reverse_lookup(
                runner,
                clients.sites,
                clients.ytdlp,
                &entry,
                &own,
                audio,
            )? {
                Some((upload, a)) => Hit::Upload(upload, a),
                None => Hit::Nothing,
            }
        }
        Provider::Lrclib => match clients.lrclib.find(query()?)? {
            Found::Lyrics(r) => Hit::Lyrics(Box::new(r)),
            Found::Instrumental(_) => Hit::Instrumental,
            Found::Nothing => Hit::Nothing,
        },
        Provider::MusicBrainz => {
            let found = match &d.again {
                Some((key, _)) => {
                    let id = key.id().and_then(Mbid::parse).context("not a record ID")?;
                    clients.musicbrainz.by_id(&id, asked.album)?
                }
                None => clients.musicbrainz.find(query()?)?,
            };
            found.map_or(Hit::Nothing, |r| Hit::Tags(Box::new(r), Vec::new()))
        }
        Provider::AcoustId => {
            let q = asked
                .print
                .context("the song's audio has no print or length")?;
            let candidates = clients.acoustid.find(q)?;
            let mut found = None;
            for c in candidates.iter().take(MIX_TRIES) {
                if let Some(r) = clients.musicbrainz.by_id(&c.id, q.album.as_deref())?
                    && !musicbrainz::other_mix(&r.comment, q.mono)
                {
                    found = Some(r);
                    break;
                }
            }
            found.map_or(Hit::Nothing, |r| Hit::Tags(Box::new(r), candidates))
        }
        Provider::CoverArt => {
            let found = match &d.again {
                Some((key, _)) => {
                    let id = key.id().and_then(Mbid::parse).context("not a record ID")?;
                    clients.coverart().by_id(&id)?
                }
                None => clients
                    .coverart()
                    .find(asked.cover.context("the song names no album")?)?,
            };
            match found {
                Some(c) => Hit::Cover(c.id().clone(), coverart::keep(audio, &c)?),
                None => Hit::Nothing,
            }
        }
        Provider::Manual => Hit::Nothing,
    })
}

/// `key` added to the song listing `from`.
fn join(
    manifest: &mut Manifest,
    known: &mut BTreeSet<SourceKey>,
    from: &SourceKey,
    key: &SourceKey,
) {
    manifest.edit(Edit::Add {
        sources: vec![from.clone(), key.clone()],
        album: None,
    });
    known.insert(key.clone());
}

/// What a run has made of its lookups across its rounds, and so what a
/// round may still make: each provider's lookups against its `per_run`,
/// the lookups each source has made, and the providers whose service
/// refused or could not be reached. A round asks [`ThisRun::admit`] alone,
/// so a song makes at most one lookup per provider a run, such a provider
/// is asked nothing more, and `per_run` counts the whole run. A lookup
/// such a provider put off counts as not made, so it is still due and
/// what waits for it, as a search by name waits for AcoustID, waits on.
#[derive(Debug, Default)]
struct ThisRun {
    made: BTreeMap<Provider, usize>,
    asked: BTreeSet<(SourceKey, Provider)>,
    refusing: BTreeSet<Provider>,
    /// Lookups the last round left past `per_run`, by provider.
    waiting: BTreeMap<Provider, usize>,
}

impl ThisRun {
    /// The lookups of `due` this run may still make, each counted as
    /// made; `per_run` gives each provider's cap, 0 for none.
    fn admit(&mut self, due: Vec<Due>, per_run: impl Fn(Provider) -> usize) -> Vec<Due> {
        self.waiting.clear();
        let mut admitted = Vec::new();
        for d in due {
            if self.refusing.contains(&d.find) || self.asked.contains(&(d.from.clone(), d.find)) {
                continue;
            }
            let limit = per_run(d.find);
            let n = self.made.entry(d.find).or_insert(0);
            if limit > 0 && *n >= limit {
                *self.waiting.entry(d.find).or_insert(0) += 1;
                continue;
            }
            *n += 1;
            self.asked.insert((d.from.clone(), d.find));
            admitted.push(d);
        }
        admitted
    }

    /// `d`'s service refused for going too fast, or could not be reached:
    /// nothing more is asked of it, and `d`, not made, stays due, so a
    /// lookup that waits for it waits on to the next run.
    fn put_off(&mut self, d: &Due) {
        self.asked.remove(&(d.from.clone(), d.find));
        self.refusing.insert(d.find);
    }
}

/// Make every lookup due, joining what is found to its song, for up to
/// [`ROUNDS`] rounds, or until none is due when `ask.persist`.
/// `ask.rematch` makes the first round's lookups whatever was found
/// before; a YouTube Music lookup from a key in `declined` is recorded
/// declined instead. The song list is saved as the run `run` records.
/// Returns whether every fetch succeeded.
// The rounds and each round's steps, in the order they run.
#[expect(clippy::too_many_lines)]
pub fn run<R: Runner, W: Write>(
    acquire: &mut Acquire<'_, R, W>,
    dirs: &Dirs,
    http: &(dyn HttpTransport + Sync),
    throttles: &Throttles,
    ask: Ask,
    declined: &BTreeSet<SourceKey>,
    run: &mut dyn crate::manifest::Recorder,
) -> Result<bool> {
    let home = &dirs.home;
    let runner = acquire.runner;
    let mut ok = true;
    let mut ask = ask;
    let mut this_run = ThisRun::default();
    for round in 0.. {
        if round >= ROUNDS && !ask.persist {
            break;
        }
        let mut manifest = Manifest::load(home)?;
        let mut state = State::load(home)?;
        let mut loaded = state.caches();
        let store = Store::scan(dirs)?;
        let scratch = acquire.temp().join(format!("lookup-{round}"));
        let mut how = Measuring {
            retry: false,
            say_unread: false,
            checkpoint: &mut |s: &State| s.keep_since(home, &mut loaded),
            analyses: crate::analysis::wanted(
                &manifest.settings.loudness,
                manifest.settings.audio.pick.dynamics.enabled,
            ),
        };
        reconcile::measure(
            runner,
            &store,
            &manifest.keys(),
            &mut state,
            &scratch,
            &mut how,
            acquire.out,
        )?;
        let on_disk: BTreeSet<SourceKey> = manifest
            .keys()
            .into_iter()
            .filter(|k| store.has(k))
            .collect();
        let (planned, _) = reconcile::plan(
            &manifest,
            &state,
            &dirs.library,
            Some(&on_disk),
            &mut std::io::sink(),
        )?;
        let (refused, due): (Vec<Due>, Vec<Due>) =
            due_in(&manifest, &state, &planned, ask, &this_run.asked)?
                .into_iter()
                .partition(|d| d.find == Provider::YouTubeMusic && declined.contains(&d.from));
        let mut records: Vec<Looked> = refused
            .into_iter()
            .map(|d| Looked::now(d.from, d.find, Outcome::Declined))
            .collect();
        let due = this_run.admit(due, |p| {
            if ask.persist {
                0
            } else {
                manifest.providers.settings(p).per_run
            }
        });
        if due.is_empty() {
            State::keep_lookups(home, &records, &[])?;
            break;
        }
        let counts: Vec<String> = ORDER
            .into_iter()
            .filter_map(|p| {
                let n = due.iter().filter(|d| d.find == p).count();
                (n > 0).then(|| format!("{n} on {p}"))
            })
            .collect();
        crate::ui::info(
            acquire.out,
            &format!("Looking songs up: {}", counts.join(", ")),
        )?;

        let bases = (
            base(&manifest, Provider::Lrclib),
            base(&manifest, Provider::MusicBrainz),
            base(&manifest, Provider::CoverArt),
            base(&manifest, Provider::AcoustId),
        );
        let key = manifest
            .providers
            .settings(Provider::AcoustId)
            .key
            .clone()
            .unwrap_or_default();
        let clients = Clients {
            lrclib: lrclib::Client {
                base: &bases.0,
                transport: http,
                throttle: &throttles.lrclib,
            },
            musicbrainz: musicbrainz::Client {
                base: &bases.1,
                transport: http,
                throttle: &throttles.musicbrainz,
                releases: &throttles.releases,
            },
            musicbrainz_on: manifest.providers.on(Provider::MusicBrainz),
            acoustid: acoustid::Client {
                base: &bases.3,
                key: &key,
                transport: http,
                throttle: &throttles.acoustid,
            },
            coverart: &bases.2,
            transport: http,
            throttle: &throttles.coverart,
            sites: &manifest.settings.sites,
            ytdlp: acquire.fetcher.passed,
        };
        let audio = acquire.temp().join("audio");
        let resolved: HashMap<usize, &Resolved> = planned.iter().map(|(n, r)| (*n, r)).collect();
        let mut hits: Vec<(Due, Result<Hit>)> = Vec::new();
        let step = crate::progress::step("Looking up", Some(due.len() as u64));
        for p in ORDER {
            let group: Vec<&Due> = due.iter().filter(|d| d.find == p).collect();
            if group.is_empty() {
                continue;
            }
            let workers = manifest.providers.settings(p).concurrency;
            let covers: Vec<Option<coverart::Query>> = group
                .iter()
                .map(|d| {
                    resolved
                        .get(&d.song)
                        .filter(|_| p == Provider::CoverArt && d.again.is_none())
                        .and_then(|r| cover_query_of(r))
                })
                .collect();
            // One lookup an album, or a cover asked about again: a later song
            // of it takes the first's.
            let shared: Vec<Option<(Option<&coverart::Query>, Option<&SourceKey>)>> = group
                .iter()
                .zip(&covers)
                .map(|(d, q)| {
                    let again = d.again.as_ref().map(|(k, _)| k);
                    (p == Provider::CoverArt && (q.is_some() || again.is_some()))
                        .then_some((q.as_ref(), again))
                })
                .collect();
            let first: Vec<usize> = (0..group.len())
                .map(|i| {
                    shared[..i]
                        .iter()
                        .position(|q| q.is_some() && *q == shared[i])
                        .unwrap_or(i)
                })
                .collect();
            let asking: Vec<usize> = (0..group.len()).filter(|i| first[*i] == *i).collect();
            let stopped: OnceLock<anyhow::Error> = OnceLock::new();
            let asked = parallel::map(&asking, workers, |&i| {
                let d = group[i];
                if let Some(e) = stopped.get().and_then(http::put_off) {
                    return Err(e);
                }
                let _working = step.working(&reconcile::name_of(
                    &manifest.songs[d.song],
                    resolved.get(&d.song).copied(),
                    &state.facts,
                ));
                let r = resolved.get(&d.song);
                let query = r.and_then(|r| query_of(r, &state.facts));
                let print = r
                    .filter(|_| p == Provider::AcoustId)
                    .and_then(|r| print_query_of(r, &state.facts));
                let album = d
                    .again
                    .as_ref()
                    .and_then(|(key, _)| state.facts.get(key))
                    .and_then(|f| f.tags.get(&Field::Album))
                    .and_then(|o| o.values.first())
                    .map(String::as_str);
                let asked = Asked {
                    query: query.as_ref(),
                    cover: covers[i].as_ref(),
                    print: print.as_ref(),
                    album,
                };
                let hit = look(
                    runner,
                    d,
                    store.locate(&d.from).as_ref(),
                    &asked,
                    &clients,
                    // A folder each: two lookups downloading one candidate
                    // at once would write one file.
                    &audio.join(format!("{}-{}", d.song, d.find)),
                );
                if let Some(e) = hit.as_ref().err().and_then(http::put_off) {
                    let _ = stopped.set(e);
                }
                hit
            });
            // The songs that took another's lookup are done with it.
            step.advance((group.len() - asking.len()) as u64);
            // Copied only where songs share a lookup, as covers alone do: a
            // round's records and candidates are held once.
            let found: Vec<Result<Hit>> = if asking.len() == group.len() {
                asked
            } else {
                first
                    .iter()
                    .map(|i| again(&asked[asking.binary_search(i).unwrap_or_default()]))
                    .collect()
            };
            hits.extend(group.into_iter().cloned().zip(found));
        }

        let printed = hits.iter().any(|(d, hit)| {
            matches!(d.find, Provider::AcoustId | Provider::MusicBrainz)
                && !hit.as_ref().is_err_and(|e| http::put_off(e).is_some())
        });
        let mut replaced = Vec::new();
        // Records asked about again and kept anew this round: the songs
        // listing them follow what they hold now.
        let mut renewed: BTreeSet<SourceKey> = BTreeSet::new();
        let mut joined = 0_usize;
        let mut put_off: BTreeMap<Provider, (usize, String)> = BTreeMap::new();
        for (d, hit) in hits {
            let name = reconcile::name_of(
                &manifest.songs[d.song],
                resolved.get(&d.song).copied(),
                &state.facts,
            );
            if let Err(e) = &hit
                && let Some(why) = http::put_off(e)
            {
                this_run.put_off(&d);
                put_off.entry(d.find).or_insert((0, why.to_string())).0 += 1;
                continue;
            }
            let mut unchanged = 0;
            let mut candidates = Vec::new();
            let outcome = match hit {
                // No yt-dlp fails every lookup alike; the run stops and
                // says so, rather than putting each song off for a week.
                Err(e) if e.downcast_ref::<crate::tools::ToolError>().is_some() => {
                    return Err(e);
                }
                Err(e) => {
                    crate::ui::warning(
                        acquire.out,
                        &format!("{name}: {} lookup failed: {e:#}", d.find),
                    )?;
                    Outcome::Failed {
                        count: 1,
                        error: format!("{e:#}"),
                    }
                }
                Ok(Hit::Nothing) => {
                    // A record AcoustID found before that it now names no more goes.
                    if let Some((old, _)) =
                        d.again.as_ref().filter(|_| d.find == Provider::AcoustId)
                    {
                        crate::ui::info(
                            acquire.out,
                            &format!("{name}: AcoustID no longer names {old}, which goes"),
                        )?;
                        manifest.edit(Edit::Supersede {
                            song: d.from.clone(),
                            old: old.clone(),
                            new: None,
                        });
                    }
                    Outcome::Nothing
                }
                Ok(Hit::Instrumental) => {
                    crate::ui::info(acquire.out, &format!("{name}: an instrumental, by LRCLIB"))?;
                    Outcome::Instrumental
                }
                Ok(Hit::Lyrics(record)) => {
                    let key = SourceKey::Remote {
                        site: LRCLIB.to_string(),
                        id: record.id.to_string(),
                    };
                    let json = serde_json::to_vec_pretty(&record)?;
                    let kept = dirs.lrclib().join(format!("{}.json", record.id));
                    let found = Fetched {
                        key: &key,
                        missing: !store.has(&key),
                        kept: &kept,
                        bytes: &json,
                    };
                    if found.take(d.again.as_ref(), &mut renewed, &mut unchanged) {
                        lrclib::keep(&dirs.lrclib(), &record)?;
                    }
                    if !manifest.songs[d.song].has(&key) {
                        let timed = if record.synced_lyrics.is_some() {
                            "timed"
                        } else {
                            "untimed"
                        };
                        crate::ui::info(
                            acquire.out,
                            &format!("{name}: {timed} lyrics from LRCLIB, {key}"),
                        )?;
                        join(&mut manifest, &mut acquire.known, &d.from, &key);
                        joined += 1;
                    }
                    Outcome::Found(key)
                }
                Ok(Hit::Tags(record, named)) => {
                    candidates = named;
                    let key = SourceKey::Remote {
                        site: MUSICBRAINZ.to_string(),
                        id: record.id.to_string(),
                    };
                    let json = serde_json::to_vec_pretty(&record)?;
                    let kept = musicbrainz::path_of(&dirs.musicbrainz(), &record.id);
                    let found = Fetched {
                        key: &key,
                        missing: !store.has(&key),
                        kept: &kept,
                        bytes: &json,
                    };
                    if found.take(d.again.as_ref(), &mut renewed, &mut unchanged) {
                        musicbrainz::keep(&dirs.musicbrainz(), &record)?;
                    }
                    let on = record.release.as_ref().map_or_else(String::new, |r| {
                        format!(", on {}", crate::ui::inline(&r.title))
                    });
                    let by = if d.find == Provider::AcoustId {
                        " by its fingerprint on AcoustID"
                    } else {
                        ""
                    };
                    let superseded = d
                        .again
                        .as_ref()
                        .map(|(old, _)| old)
                        .filter(|old| **old != key);
                    if let Some(old) = superseded {
                        crate::ui::info(
                            acquire.out,
                            &format!(
                                "{name}: tags from MusicBrainz{by}, {key}{on}, in place of {old}"
                            ),
                        )?;
                        manifest.edit(Edit::Supersede {
                            song: d.from.clone(),
                            old: old.clone(),
                            new: Some(key.clone()),
                        });
                        acquire.known.insert(key.clone());
                        joined += 1;
                    } else if !manifest.songs[d.song].has(&key) {
                        crate::ui::info(
                            acquire.out,
                            &format!("{name}: tags from MusicBrainz{by}, {key}{on}"),
                        )?;
                        join(&mut manifest, &mut acquire.known, &d.from, &key);
                        joined += 1;
                    }
                    Outcome::Found(key)
                }
                Ok(Hit::Cover(id, waiting)) => {
                    let bytes = std::fs::read(&waiting)
                        .with_context(|| format!("reading {}", waiting.display()))?;
                    let cover = coverart::Cover::of(id, bytes)
                        .with_context(|| format!("{} is no image", waiting.display()))?;
                    let key = SourceKey::Remote {
                        site: COVERART.to_string(),
                        id: cover.id().to_string(),
                    };
                    let folder = dirs.kept(COVERART);
                    let kept = coverart::path_of(&folder, &cover);
                    let found = Fetched {
                        key: &key,
                        missing: !store.has(&key) && !kept.exists(),
                        kept: &kept,
                        bytes: cover.bytes(),
                    };
                    if found.take(d.again.as_ref(), &mut renewed, &mut unchanged) {
                        coverart::keep(&folder, &cover)?;
                    }
                    if !manifest.songs[d.song].has(&key) {
                        crate::ui::info(
                            acquire.out,
                            &format!("{name}: a cover from the Cover Art Archive, {key}"),
                        )?;
                        join(&mut manifest, &mut acquire.known, &d.from, &key);
                        joined += 1;
                    }
                    Outcome::Found(key)
                }
                Ok(Hit::Track(entry, track, alignment)) => {
                    let key = SourceKey::youtube(&track.id);
                    if acquire.known.contains(&key) {
                        Outcome::Found(key)
                    } else {
                        crate::ui::info(
                            acquire.out,
                            &format!(
                                "{name}: its YouTube Music track is {}",
                                watch_url(&track.id)
                            ),
                        )?;
                        if !store.has(&key) && !acquire.fetch_one(&key)? {
                            ok = false;
                            crate::ui::warning(
                                acquire.out,
                                "  the track failed; keeping the upload",
                            )?;
                            Outcome::Failed {
                                count: 1,
                                error: "the track did not arrive".into(),
                            }
                        } else {
                            let fits = alignment
                                .map_or_else(|| music::same_length(&entry, &track), |a| a.fits());
                            if fits && entry.has_subtitles() != Some(false) {
                                join(&mut manifest, &mut acquire.known, &d.from, &key);
                                joined += 1;
                            } else {
                                crate::ui::info(acquire.out, "  kept in place of the upload")?;
                                manifest.edit(Edit::Rename {
                                    from: d.from.clone(),
                                    to: key.clone(),
                                });
                                replaced.push((d.from.clone(), key.clone()));
                                acquire.known.insert(key.clone());
                                joined += 1;
                            }
                            Outcome::Found(key)
                        }
                    }
                }
                Ok(Hit::Upload(upload, alignment)) => {
                    let key = SourceKey::youtube(&upload.id);
                    if acquire.known.contains(&key) {
                        Outcome::Found(key)
                    } else {
                        crate::ui::info(
                            acquire.out,
                            &format!(
                                "{name}: {} is the same recording, {} ms apart; keeping it for its lyrics",
                                watch_url(&upload.id),
                                alignment.offset_ms
                            ),
                        )?;
                        if acquire.fetch_one(&key)? {
                            join(&mut manifest, &mut acquire.known, &d.from, &key);
                            joined += 1;
                            Outcome::Found(key)
                        } else {
                            ok = false;
                            crate::ui::warning(
                                acquire.out,
                                "  the upload failed; no lyrics for now",
                            )?;
                            Outcome::Failed {
                                count: 1,
                                error: "the upload did not arrive".into(),
                            }
                        }
                    }
                }
            };
            let mut looked = Looked::now(d.from.clone(), d.find, outcome);
            looked.unchanged = unchanged;
            looked.candidates = candidates;
            records.push(looked);
        }
        for key in renewed {
            manifest.edit(Edit::Unhold(key));
        }
        manifest.save(run)?;
        State::keep_lookups(home, &records, &replaced)?;
        let uploads: Vec<SourceKey> = replaced.iter().map(|(upload, _)| upload.clone()).collect();
        for file in store.discard(&uploads, &manifest.keys())? {
            crate::ui::info(
                acquire.out,
                &format!(
                    "Deleted an upload its release took the place of: {}",
                    file.display()
                ),
            )?;
        }
        for (p, (n, why)) in put_off {
            crate::ui::warning(
                acquire.out,
                &format!("{why}: {n} lookup(s) on {p} wait for the next run"),
            )?;
        }
        if joined == 0 && !printed {
            break;
        }
        ask.rematch = false;
    }
    for (p, n) in this_run.waiting {
        crate::ui::info(
            acquire.out,
            &format!("{n} more on {p} wait for the next run, past `per_run`"),
        )?;
    }
    Ok(ok)
}

/// A record a lookup found: its key, whether the store lacks it, where
/// its copy is kept and what that copy would hold now.
struct Fetched<'a> {
    key: &'a SourceKey,
    missing: bool,
    kept: &'a Path,
    bytes: &'a [u8],
}

impl Fetched<'_> {
    /// Whether to keep it: when the store lacks it, or when the lookup
    /// asked about it again (`again`) and it holds otherwise than the copy
    /// kept, once a round, `renewed` gaining it. A record another lookup
    /// found stays as kept, so no song's record changes behind it.
    /// `unchanged` counts on when it was asked about again and held the
    /// same.
    fn take(
        &self,
        again: Option<&(SourceKey, u32)>,
        renewed: &mut BTreeSet<SourceKey>,
        unchanged: &mut u32,
    ) -> bool {
        let Some((_, n)) = again.filter(|(k, _)| k == self.key) else {
            return self.missing;
        };
        let first = !renewed.contains(self.key);
        let kept = |path| crate::given::read(path, crate::given::MOST_READ);
        let changed = !first || kept(self.kept).map_or(true, |kept| kept != self.bytes);
        if changed {
            renewed.insert(self.key.clone());
        } else {
            *unchanged = n + 1;
        }
        self.missing || (changed && first)
    }
}

/// What [`refetch`] made of the records gone from the store.
#[derive(Debug, Default)]
pub struct Refetched {
    /// Each record its service answered under another ID, with the key
    /// kept in its place.
    pub moved: Vec<(SourceKey, SourceKey)>,
    /// Each record that could not be fetched again, with why.
    pub failed: Vec<(SourceKey, String)>,
    /// How many records wait for the next run, their service refusing or
    /// unreachable, by why.
    pub put_off: BTreeMap<String, usize>,
    /// How many records were not asked for, as their fetch failed lately.
    pub waiting: usize,
    /// How many records were not asked for, as their provider is off.
    pub off: usize,
}

/// Fetch again every listed LRCLIB, MusicBrainz or Cover Art Archive
/// record gone from the store, by its ID, asking each at the pace of
/// `throttles`; one whose fetch `failures` records waits as a fetch
/// does, unless `retry`, and one whose provider is off is not asked for.
/// One answered under another ID is kept under that ID, which every song
/// listing it takes in its place, the song list saved as `run` records.
pub fn refetch(
    dirs: &Dirs,
    manifest: &Manifest,
    http: &(dyn HttpTransport + Sync),
    throttles: &Throttles,
    failures: &BTreeMap<SourceKey, state::Failure>,
    retry: bool,
    run: &mut dyn crate::manifest::Recorder,
) -> Result<Refetched> {
    let store = Store::scan(dirs)?;
    let bases = (
        base(manifest, Provider::Lrclib),
        base(manifest, Provider::MusicBrainz),
    );
    let lrclib = lrclib::Client {
        base: &bases.0,
        transport: http,
        throttle: &throttles.lrclib,
    };
    let musicbrainz = musicbrainz::Client {
        base: &bases.1,
        transport: http,
        throttle: &throttles.musicbrainz,
        releases: &throttles.releases,
    };
    let coverart_base = base(manifest, Provider::CoverArt);
    let covers = coverart::Client {
        base: &coverart_base,
        transport: http,
        throttle: &throttles.coverart,
        musicbrainz: manifest
            .providers
            .on(Provider::MusicBrainz)
            .then_some(&musicbrainz),
    };
    let state = State::load(&dirs.home)?;
    // The album the record named when kept, so it is fetched on the
    // same release.
    let album_of_record = |key: &SourceKey| {
        state
            .facts
            .get(key)
            .and_then(|f| f.tags.get(&Field::Album))
            .and_then(|o| o.values.first().cloned())
    };
    let now = state::now_secs();
    let mut refetched = Refetched::default();
    for key in manifest.keys() {
        let SourceKey::Remote { site, id } = &key else {
            continue;
        };
        if store.has(&key) || ![LRCLIB, MUSICBRAINZ, COVERART].contains(&site.as_str()) {
            continue;
        }
        if Provider::of(&key, None).is_some_and(|p| !manifest.providers.on(p)) {
            refetched.off += 1;
            continue;
        }
        let failed_lately = failures
            .get(&key)
            .is_some_and(|f| f.step == state::Step::Fetch && !f.due(None, now));
        if failed_lately && !retry {
            refetched.waiting += 1;
            continue;
        }
        let kept = match site.as_str() {
            LRCLIB => id
                .parse::<u64>()
                .context("not a record ID")
                .and_then(|id| lrclib.by_id(id))
                .and_then(|r| {
                    let id = |r: &Record| r.id.to_string();
                    kept_as(&store, site, r, id, |r| lrclib::keep(&dirs.lrclib(), r))
                }),
            MUSICBRAINZ => Mbid::parse(id)
                .context("not a record ID")
                .and_then(|id| musicbrainz.by_id(&id, album_of_record(&key).as_deref()))
                .and_then(|r| {
                    let id = |r: &musicbrainz::Record| r.id.to_string();
                    let folder = dirs.musicbrainz();
                    kept_as(&store, site, r, id, |r| musicbrainz::keep(&folder, r))
                }),
            COVERART => Mbid::parse(id)
                .context("not a record ID")
                .and_then(|id| covers.by_id(&id))
                .and_then(|c| {
                    c.map(|c| coverart::keep(&dirs.kept(COVERART), &c).map(|_| c.id().to_string()))
                        .transpose()
                }),
            _ => continue,
        };
        match kept {
            Ok(Some(other)) if other != *id => {
                let other = SourceKey::Remote {
                    site: site.clone(),
                    id: other,
                };
                refetched.moved.push((key.clone(), other));
            }
            Ok(Some(_)) => {}
            Ok(None) => refetched
                .failed
                .push((key.clone(), "no such record".to_string())),
            Err(e) => match http::put_off(&e) {
                Some(why) => *refetched.put_off.entry(why.to_string()).or_default() += 1,
                None => refetched.failed.push((key.clone(), format!("{e:#}"))),
            },
        }
    }
    list_in_place(&dirs.home, &refetched.moved, run)?;
    Ok(refetched)
}

/// The ID, by `id`, of the record of `site` a service answered, kept by
/// `keep` unless the store holds one by that ID: another song's, which
/// stays as kept.
fn kept_as<T>(
    store: &Store,
    site: &str,
    answered: Option<T>,
    id: impl Fn(&T) -> String,
    keep: impl FnOnce(&T) -> Result<PathBuf>,
) -> Result<Option<String>> {
    let Some(record) = answered else {
        return Ok(None);
    };
    let id = id(&record);
    let key = SourceKey::Remote {
        site: site.to_string(),
        id: id.clone(),
    };
    if !store.has(&key) {
        keep(&record)?;
    }
    Ok(Some(id))
}

/// Each record of `moved` listed under its new key in place of its old
/// one, in every song listing it, the song list saved as `run` records.
fn list_in_place(
    home: &Path,
    moved: &[(SourceKey, SourceKey)],
    run: &mut dyn crate::manifest::Recorder,
) -> Result<()> {
    if moved.is_empty() {
        return Ok(());
    }
    let mut manifest = Manifest::load(home)?;
    let edits: Vec<Edit> = moved
        .iter()
        .flat_map(|(old, new)| {
            manifest
                .songs
                .iter()
                .filter(|s| s.has(old))
                .map(move |s| Edit::Supersede {
                    song: s.sources.iter().find(|k| *k != old).unwrap_or(old).clone(),
                    old: old.clone(),
                    new: Some(new.clone()),
                })
        })
        .collect();
    for edit in edits {
        manifest.edit(edit);
    }
    manifest.save(run)
}

#[cfg(test)]
mod tests;
