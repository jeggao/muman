//! What cleaning takes out of the tags a source offers: what a store or
//! an uploader wrapped around the song's name, read by rules in a fixed
//! order. Each rule is a switch in the song list's `[tags.clean.<tier>]`, its
//! tier saying how far it may stray from the value it was given.
//!
//! Cleaning is what lets `Song (Album Version)` agree with `Song`, and a
//! title read off a video compete as the song's name. Measured on uploads
//! matched to their releases, under two in five titles agreed with the
//! release before cleaning, and all did after, romanization aside.
//!
//! Lyrics have rules of their own, in [`lyrics`], switched under
//! `[lyrics.clean.<tier>]` in the same tiers.
//!
//! Three switches are no rule over a value: [`VETTING`], which lets the
//! resolver set aside a source that names another recording than the
//! song's other sources, so a MusicBrainz record of another song lends
//! the song nothing; and [`PLACEHOLDER`] and [`WATERMARK`], which drop a
//! value standing for none and one naming whoever shared the files
//! ([`crate::detect`]). They are switched with the rules so the song list
//! lists them beside them and `status` names them as it names them.
//!
//! Offers are cleaned at each resolve, never when read: the raw offers
//! stay in the state, so changing a rule or a switch needs nothing read
//! again, and a song whose tags it changes renders again. Tags set in
//! a song's or an album's `tags` are never cleaned.
//!
//! A *structured* value comes from a field kept for it: a release's track
//! and artists, a file's own tags. A *derived* one is read off a video's
//! title or its channel's name, and only a derived title is split by
//! convention. Its credit goes when one side of a ` - ` or ` / ` names
//! someone the song's sources credit; with neither side named, a slash
//! keeps its left side, a list of names is the credit, and a dash keeps
//! its right side, YouTube's `Artist - Title`. With both sides named, or
//! a right side that only qualifies, as ` - Acoustic Version`, the title
//! stays whole.
//!
//! What the rules leave alone matters as much as what they take:
//!
//! - artists are split at `;` only, since a comma belongs to names such
//!   as `Venn, Hale & Orchard`; genres split at `,`, `;` and `/`, never at
//!   `&`, as in `Rock & Roll`, inside a bracket but one around them all,
//!   or inside an item standing for none, as `N/A` in `N/A; Jazz`: a list
//!   is parted into its items first, and an item at `/` only after;
//! - a remaster note goes from a title, never from an album, whose
//!   remaster is another release;
//! - a bracket naming the video stays when it also says live, demo, mix,
//!   edit, acoustic, instrumental, cover or karaoke: that names another
//!   recording;
//! - an alias after a slash goes from a derived artist always, a channel
//!   having one owner, but from a structured one only when the two read as
//!   one person's, so a duet `Paper Comets / Marlo Venn` stays whole;
//! - the ideographic space, and a symbol before the Dingbats block shown
//!   as text, as `☆`, `♪` or a `♥` not asked to show as an emoji, are
//!   part of a name;
//! - an en or em dash stays as written, as in `1971–1975`.
//!
//! MusicBrainz writes `’`, `“ ”` and the hyphen U+2010, where files and
//! uploads mostly write `'`, `"` and `-`, so one album's songs would mix
//! the two. `tidy.typography` writes each value one way, as `[tags]
//! typography` says: `ascii`, or `typographic`, which spells a value's
//! ASCII form again so both sources' come out alike. A mark opens a word
//! at the start or after a space, an opening bracket or an opening quote.
//! A `'` opening a word is `‘` when a later `'` closes it and no digit or
//! elision such as `'til` follows it; every other `'` is `’`. A `"`
//! opening a word is `“`, any other `”`. A `-` between letters
//! or digits, though not between two digits, is `‐`. The rule runs last,
//! so the rules reading quotes read them as the source wrote them.
//!
//! `brackets`, which writes `((x))` once as `(x)`, and the tidying after
//! every rule read nested brackets in one pass, however deep. A source may
//! offer 64 values of 4 KiB for a field, read again at every resolve, so
//! no rule holds each part of a value against every other: `restated`
//! reads the first `MOST_QUALIFIERS` qualifiers alone.

use std::collections::{BTreeMap, BTreeSet};

use icu_properties::props::{Emoji, EmojiPresentation, ExtendedPictographic, Script};
use icu_properties::script::ScriptWithExtensions;
use icu_properties::{CodePointMapData, CodePointSetData};
use serde::Deserialize;
use unicode_segmentation::UnicodeSegmentation;

use crate::tags::{Field, Offer, Offers};

pub mod lyrics;

/// The tiers, least invasive first, each with what its rules may do.
pub const TIERS: [(&str, &str); 4] = [
    ("tidy", "Spacing and punctuation only; never removes a word"),
    (
        "packaging",
        "Removes words or lines that name the release or the video, not the recording",
    ),
    (
        "structure",
        "Splits, merges or reorders whole values by their shape and the library",
    ),
    (
        "guesswork",
        "Reads a video's title or subtitles by convention and known names; can misread",
    ),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    Any,
    /// A value from a field kept for it.
    Structured,
    /// A value read off a video's title or channel.
    Derived,
}

/// One value in, its replacements out; `None` leaves it be.
type Edit = fn(&str, &At<'_>) -> Option<Vec<String>>;

struct Rule {
    /// `<tier>.<key>`, as the song list switches it.
    name: &'static str,
    fields: &'static [Field],
    scope: Scope,
    edit: Edit,
}

const TEXT: &[Field] = &[
    Field::Title,
    Field::Artist,
    Field::Album,
    Field::AlbumArtist,
    Field::Genre,
];
const TITLE: &[Field] = &[Field::Title];
const NAMED: &[Field] = &[Field::Title, Field::Album];
const ARTISTS: &[Field] = &[Field::Artist, Field::AlbumArtist];

/// In the order run: packaging goes before a title is split, so a
/// ` - Full Song` tail is never read as an artist.
const RULES: &[Rule] = &[
    rule("tidy.spacing", TEXT, Scope::Any, spacing),
    rule("tidy.brackets", TEXT, Scope::Any, brackets),
    rule("tidy.contractions", NAMED, Scope::Any, contractions),
    rule("packaging.album_version", TITLE, Scope::Any, album_version),
    rule("packaging.explicit", NAMED, Scope::Any, explicit),
    rule("packaging.remaster", TITLE, Scope::Any, remaster),
    rule("packaging.restated", NAMED, Scope::Any, restated),
    rule("packaging.video_frame", TITLE, Scope::Derived, video_frame),
    rule("packaging.video_tags", TITLE, Scope::Derived, video_tags),
    rule("packaging.emoji", TITLE, Scope::Derived, emoji),
    rule("packaging.pipe_tail", TITLE, Scope::Derived, pipe_tail),
    rule(
        "guesswork.title_artist",
        TITLE,
        Scope::Derived,
        title_artist,
    ),
    rule("guesswork.credits", TITLE, Scope::Derived, credits),
    rule("packaging.quotes", TITLE, Scope::Derived, quotes),
    rule(
        "structure.channel_alias",
        ARTISTS,
        Scope::Any,
        channel_alias,
    ),
    rule(
        "packaging.channel_suffix",
        &[Field::Artist],
        Scope::Derived,
        channel_suffix,
    ),
    rule(
        "structure.joined_artists",
        ARTISTS,
        Scope::Structured,
        joined_artists,
    ),
    rule(
        "structure.album_as_artist",
        &[Field::Artist],
        Scope::Structured,
        album_as_artist,
    ),
    rule(
        "structure.disc_in_album",
        &[Field::Album],
        Scope::Structured,
        disc_in_album,
    ),
    rule(
        "structure.joined_genres",
        &[Field::Genre],
        Scope::Any,
        joined_genres,
    ),
    rule("tidy.typography", TEXT, Scope::Any, typography),
];

const fn rule(name: &'static str, fields: &'static [Field], scope: Scope, edit: Edit) -> Rule {
    Rule {
        name,
        fields,
        scope,
        edit,
    }
}

/// The rule whose disc number the album's name gave up.
pub const DISC_IN_ALBUM: &str = "structure.disc_in_album";

/// The switch of the vetting of a song's sources, which sets aside one
/// that names another recording.
pub const VETTING: &str = "structure.vetting";

/// The switch dropping a value that stands for no value, as `[no label]`
/// ([`crate::detect::placeholder`]).
pub const PLACEHOLDER: &str = "packaging.placeholder";

/// The switch dropping a value naming whoever shared the files, written
/// into a field naming the work ([`crate::detect::Watermarks`]).
pub const WATERMARK: &str = "packaging.watermark";

/// The switches that are no rule over a value, after the rules of their
/// tier.
const OTHERS: [&str; 3] = [VETTING, PLACEHOLDER, WATERMARK];

/// Every tag rule's name and every other switch's, `<tier>.<key>`.
fn switch_names() -> impl Iterator<Item = &'static str> {
    RULES.iter().map(|r| r.name).chain(OTHERS)
}

/// Every switch as `(tier, key)`, grouped by tier in the order of
/// `TIERS`, and within one in the order run.
pub fn switches() -> impl Iterator<Item = (&'static str, &'static str)> {
    TIERS.iter().flat_map(|(tier, _)| {
        switch_names()
            .filter_map(|n| n.split_once('.'))
            .filter(move |(t, _)| t == tier)
    })
}

/// Which rules the song list switched off.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Settings {
    off: BTreeSet<&'static str>,
    /// Keys under `[tags.clean]` and `[lyrics.clean]` naming no rule, as
    /// written.
    pub unknown: Vec<String>,
    /// What `[[tags.from]]` says of each torrent's or channel's sources,
    /// before any rule cleans them.
    pub from: Vec<crate::overrides::Override>,
}

impl Settings {
    /// Turn the rule named `<tier>.<key>` on or off; whether there is one.
    pub fn set(&mut self, name: &str, on: bool) -> bool {
        let Some(rule) = switch_names()
            .chain(lyrics::switch_names())
            .find(|r| *r == name)
        else {
            return false;
        };
        if on {
            self.off.remove(rule);
        } else {
            self.off.insert(rule);
        }
        true
    }

    #[must_use]
    pub fn is_on(&self, name: &str) -> bool {
        !self.off.contains(name)
    }

    /// Every rule off.
    #[must_use]
    pub fn none() -> Self {
        Self {
            off: switch_names().chain(lyrics::switch_names()).collect(),
            unknown: Vec::new(),
            from: Vec::new(),
        }
    }
}

/// A name some source credits, as compared with part of a title.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Name {
    normalized: String,
    initials: Option<String>,
}

impl Name {
    fn of(s: &str) -> Self {
        Self {
            normalized: normalize(s),
            initials: initials(s),
        }
    }
}

/// The names a song's sources credit, each also without a channel's
/// suffix and split into the aliases a slash joins.
pub fn names<'a>(values: impl IntoIterator<Item = &'a str>) -> Vec<Name> {
    let mut out: Vec<Name> = Vec::new();
    let mut seen = BTreeSet::new();
    for v in values {
        let mut forms = vec![v, without_channel_suffix(v).unwrap_or(v)];
        if let Some((a, b)) = alias_split(v) {
            forms.extend([a, b]);
        }
        for name in forms.into_iter().map(Name::of) {
            if name.normalized.chars().count() >= 2 && seen.insert(name.clone()) {
                out.push(name);
            }
        }
    }
    out
}

/// Every album artist with each album of theirs the library holds, by
/// the fields kept for them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Albums(BTreeSet<(String, String)>);

impl Albums {
    pub fn of<'a>(offers: impl IntoIterator<Item = &'a Offers>) -> Self {
        let mut set = BTreeSet::new();
        for o in offers {
            let (Some(artist), Some(album)) = (o.get(&Field::AlbumArtist), o.get(&Field::Album))
            else {
                continue;
            };
            if !(artist.structured && album.structured) {
                continue;
            }
            for a in &artist.values {
                for b in &album.values {
                    set.insert((normalize(a), normalize(b)));
                }
            }
        }
        Self(set)
    }

    fn has(&self, artist: &str, album: &str) -> bool {
        self.0.contains(&(artist.to_string(), album.to_string()))
    }
}

/// How `tidy.typography` writes quotes, apostrophes and hyphens.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Typography {
    /// `’ ‘ “ ”` and `‐`, as MusicBrainz writes them.
    #[default]
    Typographic,
    /// `' "` and `-`.
    Ascii,
}

/// Which kind of source a song believes first, as `[tags] believe` says:
/// for its artists when its sources credit different ones, and for how a
/// value they agree on is spelled.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Believe {
    /// A MusicBrainz record its vetting believes, then a file's own tags,
    /// a site's release, an upload.
    #[default]
    MusicbrainzFirst,
    /// A file's own tags, then a MusicBrainz record, a site's release, an
    /// upload.
    FilesFirst,
    /// No kind before another: the order of the song's `sources`, as
    /// muman picked before it grouped values that agree.
    Sources,
}

/// Which script an artist known by names in several is written in, as
/// `[tags] script` says.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Spelling {
    /// The artist's own name, as MusicBrainz keeps it.
    #[default]
    Original,
    /// A name of theirs in Latin letters, where MusicBrainz knows one.
    Latin,
}

/// What a rule may look at besides the value: the song's names, the
/// library's albums, the source's other offers, and how punctuation is
/// written.
#[derive(Debug, Clone, Copy)]
pub struct Context<'a> {
    pub names: &'a [Name],
    pub albums: &'a Albums,
    pub offers: &'a Offers,
    pub typography: Typography,
}

struct At<'a> {
    ctx: &'a Context<'a>,
    structured: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cleaned {
    pub values: Vec<String>,
    /// The rules that changed a value, in the order run.
    pub rules: Vec<&'static str>,
}

/// An offer cleaned by every rule switched on for its field. A rule that
/// would leave nothing of a value leaves it as it was.
#[must_use]
pub fn clean(field: Field, offer: &Offer, ctx: &Context<'_>, settings: &Settings) -> Cleaned {
    let at = At {
        ctx,
        structured: offer.structured,
    };
    let mut values = offer.values.clone();
    let mut rules = Vec::new();
    for rule in RULES {
        let admitted = match rule.scope {
            Scope::Any => true,
            Scope::Structured => offer.structured,
            Scope::Derived => !offer.structured,
        };
        if !admitted || !rule.fields.contains(&field) || !settings.is_on(rule.name) {
            continue;
        }
        let mut next = Vec::new();
        let mut changed = false;
        for v in &values {
            let raw = (rule.edit)(v, &at).unwrap_or_default();
            let out: Vec<String> = raw
                .iter()
                .map(|o| tidy(o))
                .filter(|o| !o.is_empty())
                .collect();
            // Any rule leaves its own spacing tidy, so only a tidy rule's
            // raw output tells whether it changed something itself.
            let same = if rule.name.starts_with("tidy.") {
                raw == [v.clone()]
            } else {
                out == [tidy(v)]
            };
            if out.is_empty() || same {
                next.push(v.clone());
            } else {
                changed = true;
                next.extend(out);
            }
        }
        if changed {
            rules.push(rule.name);
            let mut seen = BTreeSet::new();
            next.retain(|v| seen.insert(v.clone()));
            values = next;
        }
    }
    Cleaned { values, rules }
}

// ---- Scanning ----

const BRACKETS: [(char, char); 6] = [
    ('(', ')'),
    ('[', ']'),
    ('（', '）'),
    ('【', '】'),
    ('「', '」'),
    ('『', '』'),
];

const QUOTES: [(char, char); 6] = [
    ('"', '"'),
    ('\'', '\''),
    ('“', '”'),
    ('‘', '’'),
    ('「', '」'),
    ('『', '』'),
];

const SLASHES: [&str; 3] = [" / ", "／", " ⧸ "];
const DASHES: [&str; 3] = [" - ", " – ", " — "];

/// A bracketed stretch, by byte offsets: from its opening bracket to
/// just past its closing one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Span {
    start: usize,
    end: usize,
    open: char,
}

impl Span {
    fn close(self) -> char {
        BRACKETS
            .iter()
            .find(|(o, _)| *o == self.open)
            .map_or(')', |(_, c)| *c)
    }

    fn inner(self, s: &str) -> &str {
        &s[self.start + self.open.len_utf8()..self.end - self.close().len_utf8()]
    }

    /// A round or square bracket, where a qualifier is written.
    fn is_qualifier(self) -> bool {
        matches!(self.open, '(' | '[' | '（')
    }
}

/// The brackets not inside another, nesting-aware; one left open
/// encloses nothing.
fn spans(s: &str) -> Vec<Span> {
    (pairs(s).into_iter())
        .filter_map(|(span, top)| top.then_some(span))
        .collect()
}

/// Every bracket that closes, as [`spans`] pairs them, in the order
/// closed, and whether it is inside no other.
fn pairs(s: &str) -> Vec<(Span, bool)> {
    let mut out = Vec::new();
    let mut open: Vec<(usize, usize)> = Vec::new();
    // How many of each kind are open, so a close of none is passed over
    // without looking through those of the others.
    let mut waiting = [0_usize; BRACKETS.len()];
    for (i, c) in s.char_indices() {
        if let Some(kind) = BRACKETS.iter().position(|(o, _)| *o == c) {
            open.push((i, kind));
            waiting[kind] += 1;
        } else if let Some(kind) = BRACKETS.iter().position(|(_, close)| *close == c)
            && waiting[kind] > 0
        {
            while let Some((start, inner)) = open.pop() {
                waiting[inner] -= 1;
                if inner == kind {
                    let span = Span {
                        start,
                        end: i + c.len_utf8(),
                        open: BRACKETS[kind].0,
                    };
                    out.push((span, open.is_empty()));
                    break;
                }
            }
        }
    }
    out
}

fn inside(spans: &[Span], at: usize) -> bool {
    spans.iter().any(|s| s.start <= at && at < s.end)
}

/// The first of `seps` outside every bracket, and which.
fn find_top<'s>(s: &str, seps: &[&'s str]) -> Option<(usize, &'s str)> {
    let sp = spans(s);
    seps.iter()
        .flat_map(|sep| s.match_indices(sep).map(move |(i, _)| (i, *sep)))
        .filter(|(i, _)| !inside(&sp, *i))
        .min_by_key(|(i, _)| *i)
}

/// The last of `seps` outside every bracket, and which.
fn rfind_top<'s>(s: &str, seps: &[&'s str]) -> Option<(usize, &'s str)> {
    let sp = spans(s);
    seps.iter()
        .flat_map(|sep| s.match_indices(sep).map(move |(i, _)| (i, *sep)))
        .filter(|(i, _)| !inside(&sp, *i))
        .max_by_key(|(i, _)| *i)
}

/// `s` without the stretches given.
fn cut(s: &str, doomed: &[Span]) -> String {
    let mut out = String::new();
    let mut from = 0;
    for d in doomed {
        out.push_str(&s[from..d.start]);
        out.push(' ');
        from = d.end;
    }
    out.push_str(&s[from..]);
    out
}

fn is_space(c: char) -> bool {
    c.is_whitespace() && c != '\u{3000}'
}

fn collapse(s: &str) -> String {
    s.split(is_space)
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// What a rule leaves, tidied: spaces collapsed, none just inside a
/// bracket, no empty bracket. A bracket emptied by one inside it going is
/// empty too, so the value is read once, whatever its nesting: a title
/// of a thousand `(` and as many `)` is tidied in one pass, not one a
/// level.
fn tidy(s: &str) -> String {
    let opens = |c: char| BRACKETS.iter().any(|(o, _)| *o == c);
    let mut out = String::with_capacity(s.len());
    for c in collapse(s).chars() {
        if c == ' ' {
            if !(out.is_empty() || out.ends_with(' ') || out.ends_with(opens)) {
                out.push(c);
            }
            continue;
        }
        if let Some((o, _)) = BRACKETS.iter().find(|(_, close)| *close == c) {
            if out.ends_with(' ') {
                out.pop();
            }
            if out.ends_with(*o) {
                out.pop();
                continue;
            }
        }
        out.push(c);
    }
    out.truncate(out.trim_end_matches(' ').len());
    out
}

/// Lower-cased runs of letters and digits.
fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

fn normalize(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Whether `c` is a letter of Chinese, Japanese or Korean: Han, kana or
/// Hangul by its script extensions, so `ー`, which kana share, counts, and
/// `、`, which is no letter, does not.
fn is_cjk_letter(c: char) -> bool {
    let scripts = ScriptWithExtensions::new();
    c.is_alphabetic()
        && [
            Script::Han,
            Script::Hiragana,
            Script::Katakana,
            Script::Hangul,
        ]
        .into_iter()
        .any(|s| scripts.has_script(c, s))
}

fn has_cjk(s: &str) -> bool {
    s.chars().any(is_cjk_letter)
}

/// Letters only of the Latin script, and at least one: Vietnamese and
/// full-width ones too.
#[must_use]
pub fn latin_only(s: &str) -> bool {
    let script = CodePointMapData::<Script>::new();
    let mut letters = s.chars().filter(|c| c.is_alphabetic()).peekable();
    letters.peek().is_some() && letters.all(|c| script.get(c) == Script::Latin)
}

/// The first letter of each word, splitting at spaces, punctuation and a
/// change from lower to upper case: `PaperBoatsWander` is `pbw`.
fn initials(s: &str) -> Option<String> {
    let mut letters = String::new();
    let mut prev: Option<char> = None;
    for c in s.chars() {
        let starts = c.is_alphanumeric()
            && prev.is_none_or(|p| !p.is_alphanumeric() || (p.is_lowercase() && c.is_uppercase()));
        if starts {
            letters.extend(c.to_lowercase());
        }
        prev = Some(c);
    }
    (letters.chars().count() >= 3 && letters.is_ascii()).then_some(letters)
}

/// Whether a part of a title names someone the song's sources credit:
/// it is the name, holds a name of four or more letters, or abbreviates
/// one. A name holding the part is not enough, so `Kiri` is no credit
/// for `Kiri Hoshino`.
fn names_someone(side: &str, names: &[Name]) -> bool {
    let n = normalize(side);
    if n.is_empty() {
        return false;
    }
    let trimmed = side.trim();
    let caps = (trimmed.chars().count() >= 3 && trimmed.chars().all(|c| c.is_ascii_uppercase()))
        .then(|| trimmed.to_ascii_lowercase());
    let spelled = initials(side);
    names.iter().any(|name| {
        n == name.normalized
            || (name.normalized.chars().count() >= 4 && n.contains(&name.normalized))
            || caps.is_some() && caps == name.initials
            || spelled.as_ref() == Some(&name.normalized)
    })
}

/// A list of several names: `A & B`, `A x B`, `A・B`.
fn is_name_list(s: &str) -> bool {
    s.contains(['&', '・', '、', '+', '×', ',']) || s.to_lowercase().contains(" x ")
}

// ---- Packaging words ----

/// Words that mark a bracket as a video's packaging, not the song's name.
const PACKAGING: [&str; 19] = [
    "official",
    "mv",
    "m/v",
    "pv",
    "video",
    "lyric",
    "lyrics",
    "audio",
    "hd",
    "hq",
    "4k",
    "visualizer",
    "subtitles",
    "subtitle",
    "subs",
    "sub",
    "reupload",
    "kara",
    "256k",
];

/// Phrases that do the same across words.
const PACKAGING_PHRASES: [&str; 2] = ["full ver", "full song"];

/// Words that name another recording, which no packaging word outweighs.
const KEEP: [&str; 11] = [
    "live",
    "demo",
    "remix",
    "mix",
    "edit",
    "acoustic",
    "instrumental",
    "inst",
    "cover",
    "karaoke",
    "remastered",
];

/// Whether a bracket's text names a video's packaging, as `Official
/// Video` or `Lyrics`, and no other recording.
#[must_use]
pub fn is_packaging(inner: &str) -> bool {
    let lower = inner.to_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric() && c != '/')
        .filter(|w| !w.is_empty())
        .collect();
    let packaged = PACKAGING.iter().any(|p| words.contains(p))
        || PACKAGING_PHRASES.iter().any(|p| lower.contains(p));
    packaged && !KEEP.iter().any(|k| words.contains(k))
}

// ---- Credits ----

/// What opens a credit to featured artists, lower-case.
const MARKERS: [&str; 5] = ["feat.", "feat ", "ft.", "ft ", "featuring "];

fn starts_with_marker(s: &str) -> bool {
    let lower = s.trim_start().to_ascii_lowercase();
    MARKERS.iter().any(|m| lower.starts_with(m))
}

/// Where a credit opens outside every bracket, after a space.
fn top_marker(s: &str) -> Option<usize> {
    let sp = spans(s);
    let lower = s.to_ascii_lowercase();
    MARKERS
        .iter()
        .chain(&["w/ "])
        .flat_map(|m| lower.match_indices(m).map(|(i, _)| i))
        .filter(|&i| i > 0 && !inside(&sp, i))
        .filter(|&i| s[..i].ends_with(is_space))
        .min()
}

/// A track's name without the featured artists a release credits in it,
/// `ルララリ (feat. Kiri Hoshino)` → `ルララリ`: an upload credits them
/// in its own words and script, or not at all.
#[must_use]
pub fn without_credits(name: &str) -> &str {
    // ASCII lower-casing keeps every byte offset of the original.
    let lower = name.to_ascii_lowercase();
    let cut = [
        "(feat", "[feat", "(ft.", "[ft.", " feat.", " ft.", "(with ", "[with ",
    ]
    .iter()
    .filter_map(|marker| lower.find(marker))
    .min();
    match cut.map(|at| name[..at].trim()) {
        Some(bare) if !bare.is_empty() => bare,
        _ => name,
    }
}

/// A Latin-only bracket right after a title in another script, as
/// `'ルララリ' (RURARARI)`: the name's romanization, kept with it.
fn romanization_after(title: &str, rest: &str) -> Option<String> {
    let rest = rest.trim_start();
    let first = spans(rest).into_iter().next()?;
    let inner = first.inner(rest);
    (has_cjk(title)
        && first.start == 0
        && matches!(first.open, '(' | '（')
        && latin_only(inner)
        && !is_packaging(inner)
        && !starts_with_marker(inner))
    .then(|| rest[..first.end].to_string())
}

// ---- Rules ----

/// `r` in place of `v`, when it differs.
fn changed(v: &str, r: impl Into<String>) -> Option<Vec<String>> {
    let r = r.into();
    (r != v).then(|| vec![r])
}

fn spacing(v: &str, _: &At<'_>) -> Option<Vec<String>> {
    let s: String = v
        .chars()
        .filter(|c| !matches!(c, '\u{200B}' | '\u{2060}' | '\u{FEFF}'))
        .map(|c| match c {
            '\u{A0}' | '\u{202F}' | '\u{2007}' => ' ',
            c => c,
        })
        .collect();
    changed(v, tidy(&s))
}

fn brackets(v: &str, _: &At<'_>) -> Option<Vec<String>> {
    let pairs = pairs(v);
    let ends: BTreeMap<usize, usize> = pairs.iter().map(|(p, _)| (p.start, p.end)).collect();
    let mut s = String::with_capacity(v.len());
    let mut from = 0;
    for (outer, _) in pairs.into_iter().filter(|(_, top)| *top) {
        let (open, close) = (outer.open.len_utf8(), outer.close().len_utf8());
        let (mut lo, mut hi) = (outer.start + open, outer.end - close);
        loop {
            let inner = &v[lo..hi];
            let start = lo + inner.len() - inner.trim_start().len();
            let end = start + inner.trim().len();
            if !v[start..end].starts_with(outer.open) || ends.get(&start) != Some(&end) {
                break;
            }
            (lo, hi) = (start + open, end - close);
        }
        s.push_str(&v[from..outer.start]);
        s.push(outer.open);
        s.push_str(&v[lo..hi]);
        s.push(outer.close());
        from = outer.end;
    }
    s.push_str(&v[from..]);
    for (o, c) in BRACKETS {
        s = s.replace(&format!("{o}{c}"), "");
    }
    changed(v, s)
}

/// The letters after an apostrophe a title-caser capitalized.
const CONTRACTIONS: [&str; 7] = ["s", "t", "d", "m", "ll", "re", "ve"];

fn contractions(v: &str, _: &At<'_>) -> Option<Vec<String>> {
    let chars: Vec<char> = v.chars().collect();
    let mut out = chars.clone();
    for i in 1..chars.len() {
        if !matches!(chars[i], '\'' | '’') || !chars[i - 1].is_alphabetic() {
            continue;
        }
        let start = (0..i)
            .rev()
            .take_while(|&j| chars[j].is_alphabetic())
            .last()
            .unwrap_or(i);
        let before: String = chars[start..i].iter().collect();
        // An all-caps word is shouted, not title-cased.
        if before != "I" && before.chars().all(char::is_uppercase) {
            continue;
        }
        let after: String = chars[i + 1..]
            .iter()
            .take_while(|c| c.is_alphanumeric())
            .collect();
        let lower = after.to_lowercase();
        if after != lower && CONTRACTIONS.contains(&lower.as_str()) {
            for (k, c) in lower.chars().enumerate() {
                out[i + 1 + k] = c;
            }
        }
    }
    changed(v, out.into_iter().collect::<String>())
}

/// `v` without each qualifier, bracketed or a final ` - ` tail, whose
/// words are wholly what `is` matches.
fn drop_qualifier(v: &str, is: fn(&[String]) -> bool) -> Option<Vec<String>> {
    let doomed: Vec<Span> = spans(v)
        .into_iter()
        .filter(|s| s.is_qualifier() && is(&words(s.inner(v))))
        .collect();
    let mut out = cut(v, &doomed);
    if let Some((at, sep)) = rfind_top(&out, &DASHES)
        && is(&words(&out[at + sep.len()..]))
    {
        out.truncate(at);
    }
    changed(v, out)
}

fn album_version(v: &str, _: &At<'_>) -> Option<Vec<String>> {
    drop_qualifier(
        v,
        |w| matches!(w, [kind, version] if ["album", "lp", "original"].contains(&kind.as_str()) && version == "version"),
    )
}

fn explicit(v: &str, _: &At<'_>) -> Option<Vec<String>> {
    drop_qualifier(v, |w| {
        matches!(w, [kind] | [kind, _] if kind == "explicit" || kind == "clean")
            && w.get(1).is_none_or(|v| v == "version")
    })
}

fn is_year(w: &str) -> bool {
    w.len() == 4
        && (w.starts_with("19") || w.starts_with("20"))
        && w.bytes().all(|b| b.is_ascii_digit())
}

fn remaster(v: &str, _: &At<'_>) -> Option<Vec<String>> {
    drop_qualifier(v, |w| {
        w.iter()
            .filter(|w| *w == "remaster" || *w == "remastered")
            .count()
            == 1
            && w.iter().all(|w| {
                is_year(w)
                    || [
                        "remaster",
                        "remastered",
                        "digitally",
                        "digital",
                        "version",
                        "edition",
                    ]
                    .contains(&w.as_str())
            })
    })
}

/// Words a restatement may add to what an earlier qualifier said.
const RESTATING: [&str; 5] = ["remaster", "remastered", "digitally", "version", "edition"];

/// The most qualifiers read for one said before, as the module says.
const MOST_QUALIFIERS: usize = 64;

fn restated(v: &str, _: &At<'_>) -> Option<Vec<String>> {
    let qualifiers: Vec<Span> = (spans(v).into_iter())
        .filter(|s| s.is_qualifier())
        .take(MOST_QUALIFIERS)
        .collect();
    let mut doomed: Vec<Span> = Vec::new();
    for (i, later) in qualifiers.iter().enumerate() {
        let said: BTreeSet<String> = words(later.inner(v))
            .into_iter()
            .filter(|w| !RESTATING.contains(&w.as_str()))
            .collect();
        if said.is_empty() {
            continue;
        }
        let restates = qualifiers[..i]
            .iter()
            .filter(|e| !doomed.contains(e))
            .any(|e| said.is_subset(&words(e.inner(v)).into_iter().collect()));
        if restates {
            doomed.push(*later);
        }
    }
    changed(v, cut(v, &doomed))
}

fn video_frame(v: &str, _: &At<'_>) -> Option<Vec<String>> {
    let doomed: Vec<Span> = spans(v).into_iter().filter(|s| s.open == '【').collect();
    changed(v, cut(v, &doomed))
}

fn video_tags(v: &str, _: &At<'_>) -> Option<Vec<String>> {
    let doomed: Vec<Span> = spans(v)
        .into_iter()
        .filter(|s| s.is_qualifier() && is_packaging(s.inner(v)))
        .collect();
    let mut out = cut(v, &doomed);
    if let Some((at, sep)) = rfind_top(&out, &DASHES) {
        let tail = &out[at + sep.len()..];
        if is_packaging(tail) && words(tail).len() <= 4 {
            out.truncate(at);
        }
    }
    changed(v, out)
}

/// Whether `grapheme` is a picture an uploader drew beside a name: an
/// emoji Unicode presents so by default, as `🎵` or a flag, or one asked
/// to by U+FE0F, as `♥️`; a dingbat, as `❆`, which no emoji property
/// holds; or a pictograph past U+1F000, which systems draw as emoji
/// either way. A symbol shown as text is part of a name, as the module
/// says.
#[must_use]
pub fn is_emoji(grapheme: &str) -> bool {
    grapheme.chars().next().is_some_and(|first| {
        CodePointSetData::new::<EmojiPresentation>().contains(first)
            || (CodePointSetData::new::<Emoji>().contains(first) && grapheme.contains('\u{FE0F}'))
            || ('\u{2700}'..='\u{27BF}').contains(&first)
            || (first >= '\u{1F000}'
                && CodePointSetData::new::<ExtendedPictographic>().contains(first))
    })
}

fn emoji(v: &str, _: &At<'_>) -> Option<Vec<String>> {
    let parts: Vec<&str> = v.graphemes(true).collect();
    let kept = |g: &&str| !is_emoji(g) && !g.chars().all(is_space);
    let start = parts.iter().position(kept).unwrap_or(parts.len());
    let end = parts.iter().rposition(kept).map_or(start, |i| i + 1);
    changed(v, parts[start..end].concat())
}

fn pipe_tail(v: &str, at: &At<'_>) -> Option<Vec<String>> {
    let (i, sep) = find_top(v, &[" | ", "｜"])?;
    let (left, right) = (&v[..i], &v[i + sep.len()..]);
    let names = at.ctx.names;
    if names_someone(left, names) && !names_someone(right, names) {
        changed(v, right)
    } else {
        changed(v, left)
    }
}

/// The text of a quoted title: a quote that opens the value or follows a
/// separator, as in `PBW - 'Song' feat. Kiri`. A straight quote closes
/// only before a space, punctuation or the end, so the apostrophe in
/// `I'm` closes nothing.
fn quoted_title(v: &str) -> Option<String> {
    for (i, c) in v.char_indices() {
        let Some(&(_, close)) = QUOTES.iter().find(|(o, _)| *o == c) else {
            continue;
        };
        let before = v[..i].trim_end();
        if !(before.is_empty() || before.ends_with(['-', '–', '—', '/', '／', '|', '｜', ':']))
        {
            continue;
        }
        let from = i + c.len_utf8();
        let Some((j, _)) = v[from..].char_indices().find(|&(j, ch)| {
            ch == close
                && j > 0
                && (matches!(close, '」' | '』' | '”')
                    || v[from + j + ch.len_utf8()..]
                        .chars()
                        .next()
                        .is_none_or(|n| {
                            is_space(n)
                                || n.is_ascii_punctuation()
                                || BRACKETS.iter().any(|(o, _)| *o == n)
                        }))
        }) else {
            continue;
        };
        let quoted = v[from..from + j].trim();
        let rest = &v[from + j + close.len_utf8()..];
        if before.is_empty() && rest.trim().is_empty() {
            return None;
        }
        return Some(match romanization_after(quoted, rest) {
            Some(r) => format!("{quoted} {r}"),
            None => quoted.to_string(),
        });
    }
    None
}

/// A part that only qualifies the song, as ` - Acoustic Version`.
fn is_qualifier_text(s: &str) -> bool {
    let w = words(s);
    !w.is_empty()
        && w.iter().all(|w| {
            KEEP.contains(&w.as_str()) || ["version", "ver", "remaster"].contains(&w.as_str())
        })
}

fn title_artist(v: &str, at: &At<'_>) -> Option<Vec<String>> {
    if let Some(title) = quoted_title(v) {
        return changed(v, title);
    }
    let (i, sep) = find_top(v, &[SLASHES.as_slice(), DASHES.as_slice()].concat())?;
    let (left, right) = (v[..i].trim(), v[i + sep.len()..].trim());
    if left.is_empty() || right.is_empty() {
        return None;
    }
    let names = at.ctx.names;
    let credit = |s: &str| (names_someone(s, names), is_name_list(s));
    let slash = SLASHES.contains(&sep);
    let title = match (credit(left), credit(right)) {
        ((true, _), (true, _)) => return None,
        ((true, _), _) => right,
        (_, (true, _)) => left,
        _ if slash => left,
        ((false, true), (false, false)) => right,
        ((false, false), (false, true)) => left,
        _ if is_qualifier_text(right) => return None,
        // YouTube's own convention: `Artist - Title`.
        _ => right,
    };
    changed(v, title)
}

fn credits(v: &str, at: &At<'_>) -> Option<Vec<String>> {
    let doomed: Vec<Span> = spans(v)
        .into_iter()
        .filter(|s| {
            let inner = s.inner(v).trim_start().to_ascii_lowercase();
            s.is_qualifier()
                && (starts_with_marker(&inner)
                    || inner.starts_with("with ")
                    || inner.starts_with("w/"))
        })
        .collect();
    let s = cut(v, &doomed);
    let Some(i) = top_marker(&s) else {
        return changed(v, s);
    };
    let mut out = s[..i].to_string();
    // A bracket after the credit is kept unless it lists names or spells
    // the credit's own: `feat. 星野キリ(Kiri Hoshino)`.
    for after in spans(&s[i..]) {
        let text = &s[i..][after.start..after.end];
        let spaced = s[i..][..after.start].ends_with(is_space);
        let inner = after.inner(&s[i..]);
        if spaced
            && after.is_qualifier()
            && !is_name_list(inner)
            && !names_someone(inner, at.ctx.names)
        {
            out.push(' ');
            out.push_str(text);
        }
    }
    changed(v, out)
}

fn quotes(v: &str, _: &At<'_>) -> Option<Vec<String>> {
    QUOTES.iter().find_map(|&(o, c)| {
        let inner = v.strip_prefix(o)?.strip_suffix(c)?;
        (!inner.is_empty() && !inner.contains(c)).then(|| vec![inner.to_string()])
    })
}

/// A name and its alias: `Marlo Venn / MarloV`, `くもりび/ kumoribi`. A
/// slash between letters, as in `QR/ZX`, joins one name.
fn alias_split(v: &str) -> Option<(&str, &str)> {
    let (i, sep) = find_top(v, &[" / ", "/ ", " /", "／"])?;
    let (a, b) = (v[..i].trim(), v[i + sep.len()..].trim());
    (!a.is_empty() && !b.is_empty()).then_some((a, b))
}

/// Whether two names read as one person's: one in another script, one
/// the start of the other, or one the other's initials.
fn aliases(a: &str, b: &str) -> bool {
    let (na, nb) = (normalize(a), normalize(b));
    let (short, long) = if na.len() <= nb.len() {
        (&na, &nb)
    } else {
        (&nb, &na)
    };
    (has_cjk(a) && latin_only(b))
        || (latin_only(a) && has_cjk(b))
        || (short.chars().count() >= 4 && long.starts_with(short.as_str()))
        || initials(a).is_some_and(|i| i == nb)
        || initials(b).is_some_and(|i| i == na)
}

fn channel_alias(v: &str, at: &At<'_>) -> Option<Vec<String>> {
    let (a, b) = alias_split(v)?;
    // A channel is one owner, so its slash always joins aliases.
    (!at.structured || aliases(a, b)).then(|| vec![a.to_string()])
}

/// What a channel's name adds to its owner's.
const CHANNEL_SUFFIXES: [&str; 8] = [
    "official youtube channel",
    "official channel",
    "official",
    "vevo",
    "オフィシャルチャンネル",
    "公式チャンネル",
    "オフィシャル",
    "公式",
];

fn without_channel_suffix(v: &str) -> Option<&str> {
    CHANNEL_SUFFIXES.iter().find_map(|suffix| {
        let at = v.len().checked_sub(suffix.len())?;
        let rest = v.get(..at)?;
        let ends = v.get(at..)?.eq_ignore_ascii_case(suffix);
        let apart = *suffix == "vevo" || has_cjk(suffix) || rest.ends_with(is_space);
        let rest = rest.trim_end_matches(|c: char| is_space(c) || c == '-');
        (ends && apart && !rest.is_empty()).then_some(rest)
    })
}

fn channel_suffix(v: &str, _: &At<'_>) -> Option<Vec<String>> {
    without_channel_suffix(v).map(|s| vec![s.to_string()])
}

fn joined_artists(v: &str, _: &At<'_>) -> Option<Vec<String>> {
    let parts: Vec<String> = v.split([';', '；']).map(str::to_string).collect();
    (parts.len() > 1).then_some(parts)
}

fn album_as_artist(v: &str, at: &At<'_>) -> Option<Vec<String>> {
    let artist = at
        .ctx
        .offers
        .get(&Field::AlbumArtist)
        .filter(|o| o.structured)?
        .values
        .first()?;
    let (album, owner) = (normalize(v), normalize(artist));
    (album != owner && at.ctx.albums.has(&owner, &album)).then(|| vec![artist.clone()])
}

/// The disc an album's name says it is, `Live (CD2)`, `Live - Disc 2`,
/// `Live / CD 2` or `Live CD2` closing it, and where that begins, a
/// separator before it included.
#[must_use]
pub fn disc_in(album: &str) -> Option<(usize, u32)> {
    let disc = |text: &str| -> Option<u32> {
        let w = words(text);
        let (kind, number) = match w.as_slice() {
            [kind, n] | [kind, n, _, _] => (kind.as_str(), n.as_str()),
            [joined] => {
                let at = joined.find(|c: char| c.is_ascii_digit())?;
                (&joined[..at], &joined[at..])
            }
            _ => return None,
        };
        if w.len() == 4 && w[2] != "of" {
            return None;
        }
        ["cd", "disc", "disk"]
            .contains(&kind)
            .then(|| number.parse().ok())
            .flatten()
    };
    let trimmed = album.trim_end();
    if let Some(last) = spans(trimmed)
        .last()
        .filter(|s| s.is_qualifier() && s.end == trimmed.len())
        && let Some(n) = disc(last.inner(trimmed))
    {
        return Some((last.start, n));
    }
    if let Some((at, sep)) = rfind_top(trimmed, &DASHES)
        && let Some(n) = disc(&trimmed[at + sep.len()..])
    {
        return Some((at, n));
    }
    // A disc a folder's name or a tag closes the album with, after a space
    // or a slash, as `Live 1966 CD 2`; the album's name must be left, and
    // a bracket is never cut into.
    if BRACKETS.iter().any(|(_, close)| trimmed.ends_with(*close)) {
        return None;
    }
    let last_word = |s: &str| {
        s.char_indices()
            .rev()
            .find(|(_, c)| c.is_whitespace())
            .map_or(0, |(i, c)| i + c.len_utf8())
    };
    let last = last_word(trimmed);
    let before = last_word(trimmed[..last].trim_end());
    let (start, n) = match disc(&trimmed[before..]) {
        Some(n) if before < last => (before, n),
        _ => (last, disc(&trimmed[last..])?),
    };
    if inside(&spans(trimmed), start) {
        return None;
    }
    let kept = trimmed[..start].trim_end_matches(|c: char| {
        c.is_whitespace() || matches!(c, '/' | '／' | '⧸' | '⧹' | '\\' | '|' | '｜')
    });
    (!kept.is_empty() && kept.len() < start).then_some((kept.len(), n))
}

fn disc_in_album(v: &str, _: &At<'_>) -> Option<Vec<String>> {
    disc_in(v).map(|(at, _)| vec![v[..at].to_string()])
}

/// The brackets a genre's separator inside stays in: `Rock (Hard/Soft)`
/// is one genre.
const GENRE_BRACKETS: [(char, char); 7] = [
    ('(', ')'),
    ('[', ']'),
    ('{', '}'),
    ('（', '）'),
    ('［', '］'),
    ('【', '】'),
    ('〔', '〕'),
];

/// Genres joined in one value ([`genres_in`]), or in a bracket around
/// them all, which it drops: `[Rock/Pop]` is `Rock` and `Pop`. A value
/// whose brackets do not pair is no list.
fn joined_genres(v: &str, _: &At<'_>) -> Option<Vec<String>> {
    let trimmed = v.trim();
    let mut parts = genres_in(trimmed)?;
    if parts.len() < 2 {
        let mut chars = trimmed.chars();
        let (first, last) = (chars.next()?, chars.next_back()?);
        if !GENRE_BRACKETS.contains(&(first, last)) {
            return None;
        }
        parts = genres_in(chars.as_str())?;
    }
    (parts.len() > 1).then(|| parts.into_iter().map(str::to_string).collect())
}

/// The genres `s` joins outside every bracket: its items, parted at `,`,
/// `;`, `；` or `、`, and each item that stands for a genre parted again at `/`,
/// but one that stands for none, as `N/A` ([`crate::detect::placeholder`]),
/// which stays whole; none where its brackets do not pair.
fn genres_in(s: &str) -> Option<Vec<&str>> {
    let mut parts = Vec::new();
    for item in parted(s, &[',', ';', '；', '、'])? {
        if crate::detect::placeholder(Field::Genre, item) {
            parts.push(item);
        } else {
            parts.extend(parted(item, &['/'])?);
        }
    }
    Some(parts)
}

/// `s` parted at each of `seps` outside every bracket; none where its
/// brackets do not pair.
fn parted<'s>(s: &'s str, seps: &[char]) -> Option<Vec<&'s str>> {
    let mut open: Vec<char> = Vec::new();
    let (mut parts, mut from) = (Vec::new(), 0);
    for (i, c) in s.char_indices() {
        if let Some((_, close)) = GENRE_BRACKETS.iter().find(|(o, _)| *o == c) {
            open.push(*close);
        } else if GENRE_BRACKETS.iter().any(|(_, close)| *close == c) {
            if open.pop() != Some(c) {
                return None;
            }
        } else if open.is_empty() && seps.contains(&c) {
            parts.push(&s[from..i]);
            from = i + c.len_utf8();
        }
    }
    parts.push(&s[from..]);
    open.is_empty().then_some(parts)
}

/// Words a `'` opening them shortens, lower-case: `'til`, `rock 'n' roll`.
const ELISIONS: [&str; 12] = [
    "n", "til", "cause", "cos", "em", "round", "bout", "tis", "twas", "neath", "nuff", "kay",
];

/// `c` as written before typography respelled it, as `’` is `'`: a
/// query compares the two alike.
#[must_use]
pub fn plain_punctuation(c: char) -> char {
    ascii(c)
}

fn ascii(c: char) -> char {
    match c {
        '’' | '‘' => '\'',
        '“' | '”' => '"',
        '\u{2010}' | '\u{2011}' => '-',
        c => c,
    }
}

/// Whether a quote after `prev` opens a word rather than closes one.
fn opens(prev: Option<char>) -> bool {
    prev.is_none_or(|p| {
        is_space(p) || matches!(p, '“' | '‘') || BRACKETS.iter().any(|(o, _)| *o == p)
    })
}

fn typographic(v: &str) -> String {
    let chars: Vec<char> = v.chars().map(ascii).collect();
    let last_close = (1..chars.len()).rev().find(|&j| {
        chars[j] == '\''
            && !opens(Some(chars[j - 1]))
            && chars.get(j + 1).is_none_or(|n| !n.is_alphanumeric())
    });
    let mut out = String::with_capacity(v.len());
    for (i, &c) in chars.iter().enumerate() {
        let (prev, next) = (out.chars().last(), chars.get(i + 1).copied());
        out.push(match c {
            '\'' if !opens(prev) => '’',
            '\'' => {
                let word: String = chars[i + 1..]
                    .iter()
                    .take_while(|c| c.is_alphabetic())
                    .flat_map(|c| c.to_lowercase())
                    .collect();
                let elided =
                    next.is_some_and(|n| n.is_ascii_digit()) || ELISIONS.contains(&word.as_str());
                let closed = last_close.is_some_and(|j| j > i);
                if closed && !elided { '‘' } else { '’' }
            }
            '"' if opens(prev) => '“',
            '"' => '”',
            '-' if prev.zip(next).is_some_and(|(p, n)| {
                p.is_alphanumeric()
                    && n.is_alphanumeric()
                    && !(p.is_ascii_digit() && n.is_ascii_digit())
            }) =>
            {
                '\u{2010}'
            }
            c => c,
        });
    }
    out
}

fn typography(v: &str, at: &At<'_>) -> Option<Vec<String>> {
    match at.ctx.typography {
        Typography::Ascii => changed(v, v.chars().map(ascii).collect::<String>()),
        Typography::Typographic => changed(v, typographic(v)),
    }
}

#[cfg(test)]
mod tests;
