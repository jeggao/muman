//! Which language a subtitle is in, what a line of lyrics is, and LRC
//! moved to another cut of the recording. [`crate::clean::lyrics`] cleans
//! lyrics by what the lines are read as here.
//!
//! A preference is a language tag (`ja`, `en`, `pt-BR`, `zh-Hant`),
//! matched as [`crate::lang`] matches one. The stream it names is found
//! by title, since yt-dlp titles each embedded stream with the display
//! name its info JSON records for a person's subtitle; a generated
//! caption has no name, so speech recognition of a song never becomes
//! its lyrics. The ISO 639-2 language tag is used only when the info
//! JSON says nothing about subtitles, and it is the weaker match:
//! yt-dlp tags Filipino `fin`, the code for Finnish.
//!
//! A line is no lyric when it is a cue or a credit. A cue is blank, only
//! music symbols, or wholly in brackets of any kind and of cue words
//! (`[Chorus]`, `{Verse 2}`, `(Guitar solo)`, `（間奏）`, `*GuitarSolo*`),
//! or a short bracket naming a passage played (`(gentle piano solo)`);
//! brackets of other words hold a backing vocal, which is sung. A
//! section's heading out of brackets is a cue too when a colon closes it
//! or it is in capitals (`Verse 1:`, `CHORUS x2`); `Chorus` alone in
//! small letters may be sung. A credit is credit words, a separator and
//! a name, in the shapes `is_credit` lists, or a copyright line, and is
//! one only in a block at the start or end of the lyrics, where credits
//! sit: between two lines sung, `Music by the water` is sung too.
//!
//! Lyrics come from LRCLIB, subtitles, tags and files anyone may write,
//! up to a body of megabytes, so each line is read in time linear in its
//! length: a time is read where it stands, never by copying the rest of
//! the line, and a closing `>` or `}` found missing once is not looked
//! for again from each later `<` or `{`. A file longer than [`LONGEST`]
//! is no lyrics: matched to its song by its words, it would take a hundred
//! times its length in memory.
//!
//! Lyrics read from a file and from a tag are read alike ([`as_read`]):
//! a control character, as a DOS end-of-file mark or a terminal's colour
//! code pasted in, is dropped rather than costing the whole text, and a
//! file is refused as no lyrics only when it reads as other data
//! ([`is_text`]).
//!
//! A file names no encoding, so one in a legacy encoding is told by its
//! bytes. chardetng guesses as a browser guesses a page, by how often
//! each pair of letters is written in each language, and a few short
//! lines leave that close: two lines of kana and kanji in Shift-JIS read
//! as Windows-1251 by a few points of thousands. So its guess is weighed
//! with each family's, its guess for a site of that family's country
//! ([`FAMILIES`]), and each CJK encoding's, by how plausibly each reads
//! the bytes as text ([`oddities`]): a reading that decodes them whole,
//! or in a CJK encoding but for a few bytes, as a file cut off or holding
//! a stray byte does ([`DAMAGED`]), with the fewest oddities is taken.
//! Such a byte costs only itself, as in damaged UTF-8; chardetng counts
//! out an encoding the bytes do not decode in whole, so the CJK encodings
//! are weighed apart from its guesses. Mojibake is no text: Shift-JIS
//! read as Windows-1251 puts a `‚` between every two letters, and read
//! as GBK makes kana Han characters no one writes. Of readings as
//! plausible, the family an `[la:]` tag names comes first, then a CJK
//! encoding's, as bytes that pair into its common characters say more
//! than any reading of one byte a character can, which reads every byte
//! as some letter; then the one meeting the fewest damaged bytes, then
//! chardetng's own guess. Where neither the tag nor chardetng chose the
//! reading taken and another as plausible reads the bytes otherwise, it
//! is in doubt ([`Doubt`]), which a sync names: a line of two or three
//! CJK characters can be Chinese or Korean alike.
//! Run on short invented lines in each family, two lines of Shift-JIS
//! that chardetng read as Windows-1251, and one character of GBK or
//! three Hangul syllables it read as Latin or Cyrillic, read as written;
//! only readings alike letter for letter, as KOI8-R and KOI8-U, and a
//! Turkish line Windows-1252 reads as other Latin letters, stay as
//! chardetng guessed, the last settled by `[la:tr]`. Two lines of each
//! CJK encoding with a stray byte before a character, or cut off inside
//! their last, read as written; a stray byte inside a character, which
//! shifts the rest of its line, left two lines of EUC-KR read as Big5 in
//! doubt, and a line of a few characters so damaged reads as chardetng
//! guessed.
//!
//! [`WRITING`] names how a song's lyrics are read from their source,
//! moved and written: [`decode`], [`shift_lrc`], [`until`], ffmpeg's
//! [`LRC_ARGS`](crate::facts::LRC_ARGS) for a stream, and
//! [`cues::write`](crate::cues::write). A plan records it, so a change to
//! what these make writes every song's lyrics again, inside the song and
//! beside it, once it is raised. A test of [`crate::cues`] pins it to a
//! digest of what they make of fixed samples.

use crate::lang::{Fit, Lang};
use crate::units;
use std::borrow::Cow;
use std::fmt::{self, Write as _};

use icu_properties::CodePointMapData;
use icu_properties::props::{GeneralCategory, Script};

use serde::{Deserialize, Serialize};

use crate::info::VideoInfo;
use crate::probe::Subtitle;

/// How a song's lyrics are read, moved and written; see the module docs.
pub const WRITING: u32 = 7;

/// What a stream or file of lyrics is known to be written in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    /// The info JSON's codes whose display name a stream carries.
    Codes(Vec<String>),
    /// The stream's ISO 639-2 tag, when the info JSON lists no subtitles.
    Tag(String),
    /// A file of lyrics, which says nothing of its language; it is
    /// taken to be in the first preference.
    Unstated,
}

impl Language {
    /// The languages it may be: each code the info JSON gives the
    /// stream's display name, or the stream's tag; none for a file.
    /// YouTube lists its original track again as `<code>-orig`, and a
    /// second track in one language under the language and the track's
    /// ID, as `en-Ab1-Cd2Ef3g`, which is no language tag: such a code is
    /// read by its language alone.
    #[must_use]
    pub fn langs(&self) -> Vec<Lang> {
        match self {
            Self::Codes(codes) => codes
                .iter()
                .filter_map(|c| {
                    let c = c.strip_suffix("-orig").unwrap_or(c);
                    Lang::parse(c).or_else(|| Lang::parse(c.split('-').next()?))
                })
                .collect(),
            Self::Tag(tag) => Lang::parse(tag).into_iter().collect(),
            Self::Unstated => Vec::new(),
        }
    }
}

/// What a subtitle stream is written in; `None` for a caption the site
/// generated, which carries no display name the info JSON knows.
#[must_use]
pub fn language(sub: &Subtitle, info: &VideoInfo) -> Option<Language> {
    if info.knows_subtitles() {
        let title = sub.title.as_deref()?;
        let codes: Vec<String> = info
            .subtitles
            .keys()
            .filter(|code| info.subtitle_names(code).contains(&title))
            .cloned()
            .collect();
        return (!codes.is_empty()).then_some(Language::Codes(codes));
    }
    sub.language.clone().map(Language::Tag)
}

/// The first preference `lang` meets, and how closely.
#[must_use]
pub fn preference(prefs: &[Lang], lang: &Language) -> Option<(usize, Fit)> {
    if *lang == Language::Unstated {
        return (!prefs.is_empty()).then_some((0, Fit::Exact));
    }
    let langs = lang.langs();
    prefs.iter().enumerate().find_map(|(n, p)| {
        let fit = langs.iter().filter_map(|l| p.fit(l)).min()?;
        Some((n, fit))
    })
}

/// The subtitle stream to turn into lyrics: the first preference with a
/// match wins, a stream named for it before one only tagged with it.
#[must_use]
pub fn pick<'a>(
    prefs: &[Lang],
    subtitles: &'a [Subtitle],
    info: &VideoInfo,
) -> Option<&'a Subtitle> {
    subtitles
        .iter()
        .filter_map(|s| Some((preference(prefs, &language(s, info)?)?, s)))
        .min_by_key(|(rank, _)| *rank)
        .map(|(_, s)| s)
}

/// What a line of lyrics is, read on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Sung,
    /// Blank, only music symbols, or a bracketed cue as `[Music]`.
    Cue,
    /// Shaped as a credit, `作詞：…` or `Music by …`: one only where
    /// credits sit, before the first line sung or after the last.
    Credit,
}

/// Words that make a wholly bracketed line a cue: a section, a sound
/// that is not sung, or a repeat. A line in brackets of other words, as
/// `(Down by the river)`, is a backing vocal and sung.
const CUES: [&str; 54] = [
    "instrumental",
    "music",
    "applause",
    "laughter",
    "laughing",
    "laughs",
    "cheering",
    "cheers",
    "chorus",
    "prechorus",
    "verse",
    "intro",
    "outro",
    "bridge",
    "hook",
    "refrain",
    "rap",
    "strophe",
    "breakdown",
    "postchorus",
    "solo",
    "interlude",
    "repeat",
    "repeats",
    "spoken",
    "speaking",
    "sung",
    "singing",
    "inaudible",
    "unintelligible",
    "incomprehensible",
    "humming",
    "fade",
    "fades",
    "mv",
    "音楽",
    "間奏",
    "前奏",
    "後奏",
    "拍手",
    "笑い",
    "歓声",
    "サビ",
    "繰り返し",
    "語り",
    "セリフ",
    "台詞",
    "ソロ",
    "ギターソロ",
    "イントロ",
    "アウトロ",
    "コーラス",
    "ブリッジ",
    "間奏中",
];

/// Words a cue may hold beside its cue words, as `(Guitar solo)` or
/// `[Music fades out]`, which alone make no cue.
const CUE_FILLERS: [&str; 25] = [
    "a",
    "and",
    "the",
    "of",
    "with",
    "in",
    "out",
    "pre",
    "post",
    "part",
    "end",
    "x",
    "break",
    "fading",
    "playing",
    "plays",
    "continues",
    "ends",
    "guitar",
    "piano",
    "drum",
    "drums",
    "bass",
    "crowd",
    "only",
];

/// How a short bracket of any words ends when it names a passage played,
/// not sung, as `(gentle piano solo)` or `(Irish dance break)`.
const CUE_ENDINGS: [&[&str]; 5] = [
    &["solo"],
    &["interlude"],
    &["instrumental"],
    &["dance", "break"],
    &["instrumental", "break"],
];

/// The pairs a cue or a credit may be wholly wrapped in.
pub(crate) const WRAPPERS: [(char, char); 6] = [
    ('[', ']'),
    ('(', ')'),
    ('{', '}'),
    ('（', '）'),
    ('【', '】'),
    ('*', '*'),
];

/// What `text` holds inside one pair of [`WRAPPERS`] around all of it.
pub(crate) fn wrapped(text: &str) -> Option<&str> {
    let t = text.trim();
    WRAPPERS.iter().find_map(|(o, c)| {
        let inner = t.strip_prefix(*o)?.strip_suffix(*c)?;
        (!inner.contains(*c)).then_some(inner)
    })
}

/// Lower-cased words, split where letters run from lower to upper case
/// too, so `GuitarSolo` is `guitar solo`.
fn cue_words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut prev: Option<char> = None;
    for c in text.chars() {
        let split =
            !c.is_alphanumeric() || (c.is_uppercase() && prev.is_some_and(char::is_lowercase));
        if split && !word.is_empty() {
            words.push(std::mem::take(&mut word));
        }
        if c.is_alphanumeric() {
            word.extend(c.to_lowercase());
        }
        prev = Some(c);
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

/// Whether a word is a repeat, as `x2` or `3x`.
fn is_repeat(word: &str) -> bool {
    let digits = word
        .strip_prefix('x')
        .or_else(|| word.strip_suffix('x'))
        .unwrap_or("");
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

/// Whether the words inside a pair of brackets are a cue's: every one a
/// cue word, a filler or a number, and one at least a cue word or a
/// repeat; or at most four words ending as [`CUE_ENDINGS`] say. What
/// follows a colon names who sings, as `[Chorus: …]`.
pub(crate) fn is_cue(inner: &str) -> bool {
    let head = inner.split([':', '：']).next().unwrap_or(inner);
    let words = cue_words(&head.replace('×', "x"));
    let cue = |w: &String| CUES.contains(&w.as_str()) || is_repeat(w);
    let ends = words.len() <= 4
        && CUE_ENDINGS
            .iter()
            .any(|end| words.ends_with(&end.iter().map(|w| (*w).to_string()).collect::<Vec<_>>()));
    ends || words.iter().any(cue)
        && words.iter().all(|w| {
            cue(w) || CUE_FILLERS.contains(&w.as_str()) || w.bytes().all(|b| b.is_ascii_digit())
        })
}

/// Words that name a section of a song, which head it out of brackets
/// too, as `Verse 1:`.
const SECTIONS: [&str; 14] = [
    "verse",
    "chorus",
    "prechorus",
    "postchorus",
    "bridge",
    "hook",
    "intro",
    "outro",
    "refrain",
    "interlude",
    "rap",
    "strophe",
    "breakdown",
    "solo",
];

/// Whether `text` heads a section out of brackets: section words, as
/// `pre`, `part`, a number or a count may go with them, closed by a colon
/// or written in capitals, as `Verse 1:` or `CHORUS x2`.
fn is_heading(text: &str) -> bool {
    let (head, closed) = match text.strip_suffix([':', '：']) {
        Some(head) => (head, true),
        None => (text, false),
    };
    let words = cue_words(&head.replace('×', "x"));
    let section = |w: &String| SECTIONS.contains(&w.as_str());
    let shouted = head
        .split_whitespace()
        .filter(|w| !is_repeat(&w.to_lowercase()))
        .all(|w| !w.chars().any(char::is_lowercase));
    (closed || shouted)
        && words.iter().any(section)
        && words.iter().all(|w| {
            section(w)
                || is_repeat(w)
                || matches!(w.as_str(), "pre" | "post" | "part")
                || w.bytes().all(|b| b.is_ascii_digit())
        })
}

/// Words that name a part in making a song or its video, as `Music` in
/// `Music by …` or `作曲` in `作曲：…`.
const CREDITS: [&str; 80] = [
    "lyrics",
    "lyric",
    "lyricist",
    "words",
    "music",
    "song",
    "songwriter",
    "songwriting",
    "written",
    "writer",
    "composer",
    "composed",
    "composition",
    "arrange",
    "arranged",
    "arranger",
    "arrangement",
    "producer",
    "produced",
    "production",
    "vocal",
    "vocals",
    "voice",
    "guitar",
    "bass",
    "drums",
    "piano",
    "keyboards",
    "illust",
    "illustration",
    "illustrated",
    "illustrator",
    "animated",
    "animator",
    "choreography",
    "director",
    "directed",
    "editing",
    "edited",
    "editor",
    "proofreading",
    "assistant",
    "art",
    "artwork",
    "movie",
    "video",
    "mv",
    "pv",
    "animation",
    "mix",
    "mixed",
    "mixing",
    "mastering",
    "mastered",
    "tuning",
    "creator",
    "title",
    "translation",
    "translated",
    "translator",
    "subtitles",
    "subtitle",
    "subs",
    "cc",
    "timing",
    "romanization",
    "作詞",
    "作词",
    "詞",
    "词",
    "作曲",
    "曲",
    "編曲",
    "编曲",
    "唄",
    "絵",
    "動画",
    "翻訳",
    "翻译",
    "字幕",
];

/// Words that join credit words, as `Music and lyrics by …`.
const JOINERS: [&str; 2] = ["and", "with"];

/// A word of `text` and where it ends.
fn words_at(text: &str) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices().chain([(text.len(), ' ')]) {
        match (start, c.is_alphanumeric()) {
            (None, true) => start = Some(i),
            (Some(s), false) => {
                out.push((text[s..i].to_lowercase(), i));
                start = None;
            }
            _ => {}
        }
    }
    out
}

fn is_credit_word(word: &str) -> bool {
    CREDITS.contains(&word)
}

/// Whether a name may follow a credit: none, one starting with no
/// lowercase letter, or one word, as a handle `someone_x` is.
fn is_name(rest: &str) -> bool {
    let rest = rest.trim();
    rest.is_empty()
        || rest.chars().next().is_some_and(|c| !c.is_lowercase())
        || !rest.contains(char::is_whitespace)
}

/// Whether `text` is shaped as a credit:
///
/// - a head of credit words, at most one other word and qualifiers in
///   brackets, a colon and a name: `Translation (English) : …`,
///   `Lyrics/music: …`, `English translation: …`;
/// - credit words, at most two other words, `by` and a name, or nothing:
///   `Composed and written by …`, `Lyrics posted by …`, `Arrangement by`,
///   `English translation by …`;
/// - a copyright: `©`, `℗`, `(c)`, `(p)` or `Copyright`, then a year or a
///   name;
/// - a role of [`ROLES`] alone, or before up to four capitalized words:
///   `Voice Kasane Teto`;
/// - an address: an e-mail, a URL or an `@handle`;
/// - any of these wholly in brackets: `(Subtitles: …)`.
///
/// A name starts with no lowercase letter or is one word, so `Music by
/// the water` and `Mix: the night and the morning light` are sung.
pub(crate) fn is_credit(text: &str) -> bool {
    let t = text.trim();
    if let Some(inner) = wrapped(t)
        && is_credit(inner)
    {
        return true;
    }
    is_address(t) || headed(t) || by_credit(t) || named(t) || is_copyright(t)
}

fn is_copyright(t: &str) -> bool {
    let lower = t.to_lowercase();
    ["©", "℗", "(c) ", "(p) ", "copyright "].iter().any(|mark| {
        let rest = t.get(mark.len()..).unwrap_or_default().trim();
        lower.starts_with(mark) && rest.chars().next().is_some_and(|c| !c.is_lowercase())
    })
}

fn is_address(t: &str) -> bool {
    let lower = t.to_ascii_lowercase();
    lower.contains("://")
        || lower.contains("www.")
        || t.split('@')
            .skip(1)
            .any(|after| after.starts_with(|c: char| c.is_alphanumeric() || c == '_'))
}

/// How a credit with a colon reads: its head words, how many are credit
/// words and how many others, and what follows the colon.
fn colon(t: &str) -> Option<(Vec<String>, usize, usize, &str)> {
    let at = t.find([':', '：'])?;
    let mut depth = 0_usize;
    let head: String = t[..at]
        .chars()
        .map(|c| {
            match c {
                '(' | '（' => depth += 1,
                ')' | '）' => depth = depth.saturating_sub(1),
                _ if depth == 0 => return c,
                _ => {}
            }
            ' '
        })
        .collect();
    let words: Vec<String> = words_at(&head).into_iter().map(|(w, _)| w).collect();
    let credits = words.iter().filter(|w| is_credit_word(w)).count();
    let others = words
        .iter()
        .filter(|w| !is_credit_word(w) && !JOINERS.contains(&w.as_str()))
        .count();
    let rest = t[at..].trim_start_matches([':', '：']);
    Some((words, credits, others, rest))
}

fn headed(t: &str) -> bool {
    colon(t).is_some_and(|(words, credits, others, rest)| {
        ((credits > 0 && others <= 1 && words.len() <= 4) || is_credit_word(&words.concat()))
            && is_name(rest)
    })
}

/// Whether `text` is a credit wherever it stands: an address, or credit
/// words alone before a colon, as `Subtitles: …` or `Vocal:`, which no
/// line sung is shaped as.
pub(crate) fn is_sure_credit(text: &str) -> bool {
    let t = text.trim();
    if let Some(inner) = wrapped(t)
        && is_sure_credit(inner)
    {
        return true;
    }
    is_address(t)
        || colon(t).is_some_and(|(words, credits, others, rest)| {
            (credits > 0 && others == 0 && words.len() <= 4 || is_credit_word(&words.concat()))
                && is_name(rest)
        })
}

/// Whether `text` is a credit whose name is on the next line, as
/// `Vocal:` or `Arrangement by`.
pub(crate) fn dangles(text: &str) -> bool {
    let t = text.trim();
    is_credit(t)
        && (t.ends_with([':', '：'])
            || words_at(t)
                .last()
                .is_some_and(|(w, end)| w == "by" && t[*end..].trim().is_empty()))
}

fn by_credit(t: &str) -> bool {
    let words = words_at(t);
    let Some(by) = words.iter().position(|(w, _)| w == "by") else {
        return false;
    };
    let rest = t[words[by].1..]
        .trim_start()
        .trim_start_matches([':', '：']);
    if by == 0 {
        return false;
    }
    let before = &words[..by];
    let credits = before.iter().filter(|(w, _)| is_credit_word(w)).count();
    let others = before
        .iter()
        .filter(|(w, _)| !is_credit_word(w) && !JOINERS.contains(&w.as_str()))
        .count();
    // A qualifier may open the credit, as `English translation by`.
    let opened = is_credit_word(&before[0].0)
        || before.len() == 2 && before.last().is_some_and(|(w, _)| is_credit_word(w));
    opened && credits > 0 && others <= 2 && is_name(rest)
}

/// Credit words that never open a line sung, which may stand before a
/// name with no separator: `Voice Kasane Teto`.
const ROLES: [&str; 16] = [
    "vocal",
    "vocals",
    "voice",
    "creator",
    "illust",
    "illustration",
    "art",
    "artwork",
    "mv",
    "pv",
    "mastering",
    "tuning",
    "translation",
    "subtitles",
    "cc",
    "lyricist",
];

fn named(t: &str) -> bool {
    let words = words_at(t);
    let Some(((first, end), rest)) = words.split_first() else {
        return false;
    };
    let tail = t[*end..].trim();
    let shouted = !t.chars().any(char::is_lowercase);
    ROLES.contains(&first.as_str())
        && !shouted
        && rest.len() <= 4
        && tail
            .split_whitespace()
            .all(|w| w.chars().next().is_some_and(|c| !c.is_lowercase()))
}

/// What the line `text` is, read on its own.
pub(crate) fn kind(text: &str) -> Kind {
    let t = text.trim();
    if t.chars().all(|c| !c.is_alphanumeric()) {
        return Kind::Cue;
    }
    if wrapped(t).is_some_and(is_cue) || is_heading(t) {
        Kind::Cue
    } else if is_credit(t) {
        Kind::Credit
    } else {
        Kind::Sung
    }
}

/// Which of `kinds`, one text's lines of words in order, are no lyric:
/// the cues, and the credits in a block at its start or end. A credit's
/// shape between two lines sung is a line sung, as `Music by the water`.
pub(crate) fn unsung(kinds: &[Kind]) -> Vec<bool> {
    let first = kinds.iter().position(|k| *k == Kind::Sung);
    let last = kinds.iter().rposition(|k| *k == Kind::Sung);
    kinds
        .iter()
        .enumerate()
        .map(|(i, k)| match (k, first, last) {
            (Kind::Sung, ..) => false,
            (Kind::Credit, Some(first), Some(last)) => i < first || i > last,
            _ => true,
        })
        .collect()
}

/// The value of the first ID tag `name` in the LRC `text`, read in any
/// case and with spaces around the colon, as `[TI:]` or `[length : ]`.
fn tag<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    text.lines().find_map(|l| {
        let inner = l.trim().strip_prefix('[')?.strip_suffix(']')?;
        let (k, v) = inner.split_once(':')?;
        (k.trim().eq_ignore_ascii_case(name) && !v.trim().is_empty()).then(|| v.trim())
    })
}

/// The length an `.lrc` states with its `[length:]` tag, in ms; none
/// when it states no positive length.
#[must_use]
pub fn stated_length(text: &str) -> Option<i64> {
    let mut seconds = 0.0;
    for part in tag(text, "length")?.split(':') {
        seconds = seconds * 60.0 + part.trim().parse::<f64>().ok()?;
    }
    if !seconds.is_finite() || seconds <= 0.0 {
        return None;
    }
    Some(units::ms_of_seconds(seconds).round() as i64)
}

/// What an `.lrc`'s ID tags say of its song.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Headers {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    /// `[length:]`, in ms.
    pub length_ms: Option<i64>,
    /// `[offset:]`: how much earlier every line is meant, in ms.
    pub offset_ms: i64,
}

/// The ID tags of the LRC `text`: `[ti:]`, `[ar:]`, `[al:]`, `[length:]`
/// and `[offset:]`.
#[must_use]
pub fn headers(text: &str) -> Headers {
    let tag = |name| tag(text, name).map(str::to_string);
    Headers {
        title: tag("ti"),
        artist: tag("ar"),
        album: tag("al"),
        length_ms: stated_length(text),
        offset_ms: tag("offset").and_then(|o| o.parse().ok()).unwrap_or(0),
    }
}

/// `line` without the word timings an enhanced LRC line holds, as
/// `<00:12.30>`; any other `<` or `>` is sung.
pub(crate) fn without_word_times(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        if time_closed_by(after, &[']', '>']).is_some() {
            let close = after.find('>').map_or(after.len(), |c| c + 1);
            rest = &after[close..];
        } else {
            out.push('<');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// The words LRC or plain lyrics sing: each timed line's text, and each
/// untimed line but the ID tags, without the lines that are no lyric.
#[must_use]
pub fn sung(text: &str) -> String {
    let mut words = Vec::new();
    for line in text.lines() {
        let opened = opened(line.trim());
        if opened.damaged {
            continue;
        }
        let timed = !opened.times.is_empty();
        let line = without_word_times(opened.rest);
        let header = !timed && line.starts_with('[') && line.ends_with(']');
        if !header && !line.trim().is_empty() {
            words.push(line.trim().to_string());
        }
    }
    let kinds: Vec<Kind> = words.iter().map(|w| kind(w)).collect();
    let mut out = String::new();
    for (line, unsung) in words.iter().zip(unsung(&kinds)) {
        if !unsung {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// Whether lyrics or a subtitle sing any word ([`sung`]): what makes them
/// lyrics at all, wherever they come from. ID tags, cues and credits
/// alone sing none.
#[must_use]
pub fn sings(text: &str) -> bool {
    !sung(text).trim().is_empty()
}

/// The text of a lyrics file, whatever wrote it: UTF-8 or UTF-16 by its
/// byte-order mark, else UTF-8 when it reads as UTF-8, else the legacy
/// encoding, as GBK, Shift-JIS or Windows-1252, that reads its bytes as
/// text most plausibly (see the module docs); then read as [`as_read`]
/// reads any lyrics.
#[must_use]
pub fn decode(bytes: &[u8]) -> String {
    decode_doubting(bytes).0
}

/// [`decode`]'s text, and the doubt left where two legacy encodings read
/// the bytes equally well.
#[must_use]
pub fn decode_doubting(bytes: &[u8]) -> (String, Option<Doubt>) {
    let (text, doubt) = decoded(bytes);
    (as_read(&text), doubt)
}

/// The most bytes a file of lyrics holds: the subtitles of a recording of
/// ten hours run to a megabyte.
pub const LONGEST: usize = 8 << 20;

/// The lyrics of a file that reads as text ([`is_text`]), as [`decode`]
/// reads them; none for a file of other data, or longer than [`LONGEST`].
#[must_use]
pub fn read(bytes: &[u8]) -> Option<String> {
    if bytes.len() > LONGEST {
        return None;
    }
    let (text, _) = decoded(bytes);
    is_text(&text).then(|| as_read(&text))
}

/// Two legacy encodings that read a file's bytes as text equally well,
/// the one taken neither chardetng's guess nor one its `[la:]` tag names:
/// the one taken, and the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Doubt {
    pub taken: &'static encoding_rs::Encoding,
    pub other: &'static encoding_rs::Encoding,
}

impl fmt::Display for Doubt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "read as {}, though {} reads them as well; an [la:] line naming their language, \
             as [la:ja], says which",
            self.taken.name(),
            self.other.name()
        )
    }
}

fn decoded(bytes: &[u8]) -> (Cow<'_, str>, Option<Doubt>) {
    if let Some(utf16) = utf16_unmarked(bytes) {
        return (utf16.decode(bytes).0, None);
    }
    if is_utf8(bytes) {
        return (encoding_rs::UTF_8.decode(bytes).0, None);
    }
    let (encoding, doubt) = legacy(bytes);
    (encoding.decode(bytes).0, doubt)
}

/// The top-level domains whose sites chardetng expects a family of
/// legacy encodings from, one a family that is no Western one: its guess
/// for each is that family's best reading of the bytes.
const FAMILIES: [&[u8]; 14] = [
    b"jp", b"cn", b"tw", b"kr", b"ru", b"gr", b"il", b"sa", b"th", b"tr", b"vn", b"cz", b"pl",
    b"lt",
];

/// How much of each reading [`oddities`] counts in: enough lines of any
/// script to tell text from mojibake, and a bound on a body of megabytes.
const WEIGHED: usize = 16 * 1024;

/// How seldom a reading in a CJK encoding may meet a byte that would not
/// decode and still be one: fewer such bytes than one in this many of
/// the characters past ASCII it reads, as a file cut off or holding a
/// stray byte does. Run on two invented lines in each script, Latin,
/// Cyrillic, Greek, Hebrew and Arabic read in a CJK encoding met one in
/// two or three; two lines of CJK holding one stray byte meet one in
/// fifteen or more. A reading in one byte a character still decodes the
/// bytes whole: Windows-874 leaves a few bytes no letter, and allowed to
/// miss them it read cut-off GBK as Thai letters, one script throughout.
const DAMAGED: usize = 4;

/// The legacy encoding `bytes` read as most plausibly: of chardetng's
/// guess, each family's ([`FAMILIES`]) and each of [`cjk`]'s, which
/// chardetng leaves out where a byte would not decode, those that decode
/// them whole or, in a CJK encoding, but for a few damaged bytes
/// ([`DAMAGED`]), with the fewest [`oddities`]; among those, the one the
/// file's `[la:]` tag names a family of, else a CJK one, which decoding
/// few bytes whole and into common characters says more for than any
/// reading in one byte a character, the one meeting the fewest damaged
/// bytes, chardetng's guess first, then as [`cjk`] orders them; else
/// chardetng's guess. The one taken is in doubt where another reads the
/// bytes otherwise and neither the tag nor chardetng's guess chose it.
fn legacy(bytes: &[u8]) -> (&'static encoding_rs::Encoding, Option<Doubt>) {
    let mut detector = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Deny);
    detector.feed(bytes, true);
    let guess = |tld: Option<&[u8]>| detector.guess(tld, chardetng::Utf8Detection::Deny);
    let named = named_language(bytes)
        .and_then(|l| family_of(&l))
        .map(|t| guess(Some(t)));
    let general = guess(None);
    let mut candidates: Vec<&'static encoding_rs::Encoding> = Vec::new();
    let families = FAMILIES.iter().map(|t| guess(Some(t)));
    let cjk = cjk().map(|(e, _)| e);
    for encoding in named
        .into_iter()
        .chain([general])
        .chain(families)
        .chain(cjk)
    {
        if !candidates.contains(&encoding) {
            candidates.push(encoding);
        }
    }
    let mut read: Vec<Reading> = candidates
        .into_iter()
        .filter_map(|e| {
            let (text, _) = e.decode_without_bom_handling(bytes);
            let weighed = text
                .char_indices()
                .nth(WEIGHED)
                .map_or(&*text, |(at, _)| &text[..at]);
            let (mut past_ascii, mut damaged) = (0, 0);
            for c in weighed.chars().filter(|c| !c.is_ascii()) {
                if c == char::REPLACEMENT_CHARACTER {
                    damaged += 1;
                } else {
                    past_ascii += 1;
                }
            }
            if damaged > 0 && (common_of(e).is_none() || damaged * DAMAGED >= past_ascii) {
                return None;
            }
            let odd = oddities(weighed, e);
            Some(Reading {
                encoding: e,
                odd,
                damaged,
                text: text.into_owned(),
            })
        })
        .collect();
    let Some(fewest) = read.iter().map(|r| r.odd).min() else {
        return (general, None);
    };
    read.retain(|r| r.odd == fewest);
    read.sort_by_key(|r| {
        let place = common_of(r.encoding).map(|(at, _)| at);
        let e = Some(r.encoding);
        (
            e != named,
            place.is_none(),
            r.damaged,
            e != Some(general),
            place,
        )
    });
    let taken = &read[0];
    let sure = Some(taken.encoding) == named || taken.encoding == general;
    let other = (!sure)
        .then(|| read.iter().find(|r| r.text != taken.text))
        .flatten();
    let doubt = other.map(|other| Doubt {
        taken: taken.encoding,
        other: other.encoding,
    });
    (taken.encoding, doubt)
}

/// The text of `bytes` in one legacy encoding, as [`legacy`] weighs it:
/// its [`oddities`], and how many bytes would not decode.
struct Reading {
    encoding: &'static encoding_rs::Encoding,
    odd: usize,
    damaged: usize,
    text: String,
}

/// The language an LRC's `[la:]` tag names, read from its bytes, which
/// write the tag in ASCII whatever their encoding.
fn named_language(bytes: &[u8]) -> Option<Lang> {
    bytes.split(|b| *b == b'\n').find_map(|line| {
        let line = std::str::from_utf8(line.trim_ascii()).ok()?;
        let inner = line.strip_prefix('[')?.strip_suffix(']')?;
        let (key, value) = inner.split_once(':')?;
        key.trim()
            .eq_ignore_ascii_case("la")
            .then(|| Lang::parse(value))?
    })
}

/// The top-level domain of [`FAMILIES`] whose encodings `lang` is
/// written in; none for a language of a Western one, chardetng's own
/// expectation.
fn family_of(lang: &Lang) -> Option<&'static [u8]> {
    let tag = lang.to_string();
    let language = tag.split('-').next()?;
    let traditional = Lang::parse("zh-Hant").and_then(|t| t.fit(lang)).is_some();
    Some(match language {
        "ja" => b"jp",
        "zh" if traditional => b"tw",
        "zh" => b"cn",
        "yue" => b"tw",
        "ko" => b"kr",
        "ru" | "uk" | "be" | "bg" | "sr" | "mk" | "kk" | "ky" | "tg" | "mn" | "tt" | "ba" => b"ru",
        "el" => b"gr",
        "he" | "yi" => b"il",
        "ar" | "fa" | "ur" | "ps" => b"sa",
        "th" => b"th",
        "tr" | "az" => b"tr",
        "vi" => b"vn",
        "cs" | "sk" | "sl" | "hr" | "bs" | "ro" | "sq" => b"cz",
        "pl" | "hu" => b"pl",
        "lt" | "lv" | "et" => b"lt",
        _ => return None,
    })
}

/// What a character is to a word of plausible text ([`oddities`]).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Sign {
    /// A letter of a script, Han, kana and their marks one script, as
    /// Japanese writes one word in all three; half-width katakana another.
    Letter(Script),
    /// ASCII but a letter, a combining mark, a mark of CJK text, or an
    /// apostrophe or a hyphen: what any word may hold; and a byte that
    /// would not decode, which [`legacy`] weighs apart.
    Plain,
    /// Punctuation past ASCII that opens or closes a word, as a quote, a
    /// bracket, a dash or `¿`: what a word holds at its ends.
    Edge,
    /// Any other punctuation or symbol past ASCII, as `•`, `¶` or `³`.
    Symbol,
    /// A control character, or one no script has: none of a text's.
    Odd,
}

fn sign(c: char) -> Sign {
    if c.is_control() {
        return Sign::Odd;
    }
    if c == char::REPLACEMENT_CHARACTER {
        return Sign::Plain;
    }
    if c.is_ascii() {
        return if c.is_ascii_alphabetic() {
            Sign::Letter(Script::Latin)
        } else {
            Sign::Plain
        };
    }
    if ('\u{FF61}'..='\u{FF9F}').contains(&c) {
        return Sign::Letter(Script::Katakana);
    }
    let plain = matches!(
        c,
        '\u{3000}'..='\u{303F}' | '\u{30FB}' | '\u{30FC}' | '\u{FF00}'..='\u{FFEF}'
            | '’' | 'ʼ' | '·' | '‐' | '‑'
    );
    match CodePointMapData::<Script>::new().get(c) {
        Script::Unknown => Sign::Odd,
        Script::Hiragana | Script::Katakana | Script::Bopomofo | Script::Han => {
            Sign::Letter(Script::Han)
        }
        Script::Common if !(plain || c.is_alphabetic()) => {
            let edge = matches!(
                CodePointMapData::<GeneralCategory>::new().get(c),
                GeneralCategory::InitialPunctuation
                    | GeneralCategory::FinalPunctuation
                    | GeneralCategory::OpenPunctuation
                    | GeneralCategory::ClosePunctuation
                    | GeneralCategory::DashPunctuation
            );
            if edge || matches!(c, '…' | '¡' | '¿') {
                Sign::Edge
            } else {
                Sign::Symbol
            }
        }
        Script::Common | Script::Inherited => Sign::Plain,
        script => Sign::Letter(script),
    }
}

/// How unlike text `text`, read in `encoding`, reads: a count of what
/// text rarely holds and the wrong encoding's reading of it often does,
/// each in a word of letters: a control character or one no script has;
/// letters changing script, as mojibake's `‚Ü‚ЄЌ` does, or from small to
/// capital; a mark past ASCII between two letters, a symbol anywhere, or
/// a second mark in a row, as in `“”‘ä`; and a character outside the
/// part of a CJK encoding its text is nearly all written in ([`is_rare`]),
/// as GBK reads Shift-JIS's kana; and Japanese of Han characters
/// without a kana, which a line of it seldom is.
fn oddities(text: &str, encoding: &'static encoding_rs::Encoding) -> usize {
    let words: usize = (text.split_whitespace())
        .map(|word| word_oddities(word, encoding))
        .sum();
    let japanese = [encoding_rs::SHIFT_JIS, encoding_rs::EUC_JP].contains(&encoding);
    let scripts = CodePointMapData::<Script>::new();
    let has = |wanted: &[Script]| text.chars().any(|c| wanted.contains(&scripts.get(c)));
    let kanji_alone =
        japanese && has(&[Script::Han]) && !has(&[Script::Hiragana, Script::Katakana]);
    words + usize::from(kanji_alone)
}

fn word_oddities(word: &str, encoding: &'static encoding_rs::Encoding) -> usize {
    let signs: Vec<(char, Sign)> = word.chars().map(|c| (c, sign(c))).collect();
    if !signs.iter().any(|(_, s)| matches!(s, Sign::Letter(_))) {
        return signs.iter().filter(|(_, s)| *s == Sign::Odd).count();
    }
    let mut odd = 0;
    let mut last: Option<(char, Script)> = None;
    let (mut marked, mut marks) = (false, 0);
    for (c, sign) in signs {
        match sign {
            Sign::Odd | Sign::Symbol | Sign::Edge => {
                odd += usize::from(sign != Sign::Edge || marks > 0);
                marked = last.is_some();
                marks += 1;
            }
            Sign::Plain => marks = 0,
            Sign::Letter(script) => {
                if let Some((was, its)) = last {
                    odd += usize::from(its != script)
                        + usize::from(marked)
                        + usize::from(was.is_lowercase() && c.is_uppercase());
                }
                odd += usize::from(is_rare(c, encoding));
                (last, marked, marks) = (Some((c, script)), false, 0);
            }
        }
    }
    odd
}

/// Characters by how an encoding writes them: ranges of the first byte,
/// each with the least second byte.
type Common = &'static [(u8, u8, u8)];

/// Each CJK encoding with the characters its text is nearly all written
/// in: its symbols, Latin letters and kana or Hangul, and the Han
/// characters it orders first as the most often written, GB 2312's,
/// Big5's and JIS X 0208's first levels. They come by how few those
/// characters are, the fewest first: of two encodings that read bytes
/// alike, the one of fewer is the likelier, as text in the other seldom
/// keeps to its few, while Korean in EUC-KR always reads as GBK's.
fn cjk() -> [(&'static encoding_rs::Encoding, Common); 5] {
    use encoding_rs::{BIG5, EUC_JP, EUC_KR, GBK, SHIFT_JIS};
    [
        (EUC_KR, &[(0xA1, 0xA3, 0xA1), (0xB0, 0xC8, 0xA1)]),
        (EUC_JP, &[(0xA1, 0xA5, 0xA1), (0xB0, 0xCF, 0xA1)]),
        (GBK, &[(0xA1, 0xA3, 0xA1), (0xB0, 0xD7, 0xA1)]),
        (SHIFT_JIS, &[(0x81, 0x84, 0x40), (0x88, 0x98, 0x40)]),
        (BIG5, &[(0xA1, 0xA3, 0x40), (0xA4, 0xC6, 0x40)]),
    ]
}

/// `encoding`'s place among [`cjk`]'s and the characters its text is
/// nearly all written in; none for an encoding of one byte a character,
/// which writes every one alike.
fn common_of(encoding: &encoding_rs::Encoding) -> Option<(usize, Common)> {
    (cjk().into_iter().enumerate())
        .find(|(_, (e, _))| *e == encoding)
        .map(|(at, (_, common))| (at, common))
}

/// Whether `encoding` writes `c`, a character past ASCII, outside the part
/// its text is nearly all written in ([`common_of`]).
fn is_rare(c: char, encoding: &'static encoding_rs::Encoding) -> bool {
    let Some((_, common)) = common_of(encoding) else {
        return false;
    };
    let (mut buf, mut utf8) = ([0_u8; 8], [0_u8; 4]);
    let (result, _, written) = encoding.new_encoder().encode_from_utf8_without_replacement(
        c.encode_utf8(&mut utf8),
        &mut buf,
        true,
    );
    let in_common =
        |&(first, last, least): &(u8, u8, u8)| (first..=last).contains(&buf[0]) && buf[1] >= least;
    result == encoding_rs::EncoderResult::InputEmpty
        && !c.is_ascii()
        && (written != 2 || !common.iter().any(in_common))
}

/// Lyrics as muman reads them, from a file or a tag alike: CRLF and CR
/// line endings LF, and no control character but a tab, so a DOS
/// end-of-file mark, a bell or a stray NUL costs only itself; a
/// terminal's colour code, as `ESC[31m`, goes whole.
#[must_use]
pub fn as_read(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1B}' && chars.next_if_eq(&'[').is_some() {
            while chars
                .next_if(|c| ('\u{20}'..='\u{3F}').contains(c))
                .is_some()
            {}
            chars.next_if(|c| ('\u{40}'..='\u{7E}').contains(c));
        } else if !c.is_control() || matches!(c, '\n' | '\t') {
            out.push(c);
        }
    }
    out
}

/// WebVTT without its `STYLE` and `REGION` blocks, each a block whose
/// first line opens with the word: ffmpeg 6's demuxer reads no cue of a
/// file holding one, though YouTube and other tools write them.
#[must_use]
pub fn webvtt_cues(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let (mut opening, mut skipping) = (true, false);
    for line in text.split_inclusive('\n') {
        let blank = line.trim().is_empty();
        if opening && !blank {
            let word = line.split_whitespace().next();
            skipping = matches!(word, Some("STYLE" | "REGION"));
        }
        opening = blank;
        if blank || !skipping {
            out.push_str(line);
        }
    }
    out
}

/// UTF-16 with no byte-order mark, told by its zero bytes: an ASCII
/// character has one in its pair, on the side its byte order says.
fn utf16_unmarked(bytes: &[u8]) -> Option<&'static encoding_rs::Encoding> {
    if encoding_rs::Encoding::for_bom(bytes).is_some() || bytes.len() < 4 {
        return None;
    }
    let (pairs, _) = bytes.as_chunks::<2>();
    let total = pairs.len();
    let (high, low) = pairs.iter().fold((0, 0), |(h, l), p| {
        (h + usize::from(p[1] == 0), l + usize::from(p[0] == 0))
    });
    // UTF-8 and the legacy encodings hold no NUL; an LRC's times and
    // brackets put one in every other byte of an eighth of its pairs at
    // the least, whatever script its words are in.
    if high * 8 > total && low * 10 < total {
        Some(encoding_rs::UTF_16LE)
    } else if low * 8 > total && high * 10 < total {
        Some(encoding_rs::UTF_16BE)
    } else {
        None
    }
}

/// Whether `text` reads as text: almost none of it bytes that would not
/// decode or control characters text never holds, as a file of other
/// data holds them throughout. The controls an editor, a terminal or DOS
/// leaves in text, as ESC, a bell or the end-of-file mark, are no sign,
/// and any file may hold one stray byte.
#[must_use]
pub fn is_text(text: &str) -> bool {
    const LEFT_IN_TEXT: [char; 11] = [
        '\t', '\n', '\r', '\u{7}', '\u{8}', '\u{B}', '\u{C}', '\u{1A}', '\u{1B}', '\u{7F}',
        '\u{85}',
    ];
    let odd = text
        .chars()
        .filter(|c| *c == '\u{FFFD}' || c.is_control() && !LEFT_IN_TEXT.contains(c))
        .count();
    odd * 50 <= text.chars().count().max(50)
}

/// Whether `bytes` are UTF-8, perhaps damaged: fewer bytes in error
/// than characters past ASCII read right. Text in another encoding read
/// as UTF-8 is almost all errors, so a damaged UTF-8 file loses only
/// what is damaged rather than reading as another encoding throughout.
fn is_utf8(bytes: &[u8]) -> bool {
    let (mut read, mut bad) = (0, 0);
    for chunk in bytes.utf8_chunks() {
        read += chunk.valid().chars().filter(|c| !c.is_ascii()).count();
        bad += chunk.invalid().len();
    }
    bad < read.max(1)
}

/// LRC cleaned by every rule of [`crate::clean::lyrics`], knowing
/// nothing of its song: what a source's lyrics are measured by, whatever
/// the song list switches.
#[must_use]
pub fn clean_lrc(text: &str) -> String {
    crate::clean::lyrics::all(text)
}

/// The timed lines of LRC that sing a word, as a line of no words only
/// ends the one before: how many, and the first and last time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Timing {
    pub lines: usize,
    pub first_ms: i64,
    pub last_ms: i64,
}

#[must_use]
pub fn timing(text: &str) -> Option<Timing> {
    let mut times = Vec::new();
    for line in text.lines() {
        let opened = opened(line);
        if !opened.damaged && !without_word_times(opened.rest).trim().is_empty() {
            times.extend(opened.times);
        }
    }
    Some(Timing {
        lines: times.len(),
        first_ms: *times.iter().min()?,
        last_ms: *times.iter().max()?,
    })
}

/// One line of LRC: the times it starts at and what follows them, its
/// words with any word times; or a line of no time, as an ID tag.
enum Line<'a> {
    Timed { times: Vec<i64>, rest: &'a str },
    Other(&'a str),
}

/// LRC read line by line, its `[offset:]` lines taken out and the first
/// kept apart, as [`headers`] reads it, so moving it moves every time it
/// holds, a word's as a line's.
struct Lrc<'a> {
    lines: Vec<Line<'a>>,
    /// `[offset:]`: how much earlier every time is meant, in ms.
    offset_ms: i64,
}

impl<'a> Lrc<'a> {
    fn parse(text: &'a str) -> Self {
        let mut offset_ms = None;
        let mut lines = Vec::new();
        for line in text.lines() {
            let Opened {
                times,
                rest,
                damaged,
            } = opened(line);
            if damaged {
                continue;
            }
            if !times.is_empty() {
                lines.push(Line::Timed { times, rest });
            } else if let Some(offset) = id_tag(line, "offset") {
                offset_ms.get_or_insert_with(|| offset.parse().unwrap_or(0));
            } else {
                lines.push(Line::Other(line));
            }
        }
        Self {
            lines,
            offset_ms: offset_ms.unwrap_or(0),
        }
    }
}

/// How far past a song's audio a timed line may start and still be its
/// lyrics: a fade or a rip's tail apart.
pub const END_GRACE_MS: i64 = 2_000;

/// LRC without the times past `end_ms`, where the song ends, and its
/// [`END_GRACE_MS`], and how many lines of words were left out for
/// keeping none: such a line is never heard, and as the last cue it
/// would hold the line before it on screen until it came. A word's time
/// is left as it is, as is a line of no time.
#[must_use]
pub fn until(text: &str, end_ms: i64) -> (String, usize) {
    let last = end_ms.saturating_add(END_GRACE_MS);
    let mut out = String::with_capacity(text.len());
    let mut left_out = 0;
    for line in text.lines() {
        let opened = opened(line);
        if opened.damaged || opened.times.iter().all(|ms| *ms <= last) {
            out.push_str(line);
        } else {
            let kept: Vec<i64> = opened.times.into_iter().filter(|ms| *ms <= last).collect();
            if kept.is_empty() {
                left_out += usize::from(!without_word_times(opened.rest).trim().is_empty());
                continue;
            }
            for ms in kept {
                stamp(&mut out, ms, '[', ']');
            }
            out.push_str(opened.rest);
        }
        out.push('\n');
    }
    (out, left_out)
}

/// The value of the line `line` if it is the ID tag `name`, as `[offset:+500]`.
pub(crate) fn id_tag<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let inner = line.trim().strip_prefix('[')?.strip_suffix(']')?;
    let (k, v) = inner.split_once(':')?;
    k.trim().eq_ignore_ascii_case(name).then(|| v.trim())
}

/// A time as LRC writes it, between `open` and `close`, rounded to the
/// hundredth of a second it holds.
fn stamp(out: &mut String, ms: i64, open: char, close: char) {
    let cs = ms.max(0).saturating_add(5) / 10;
    let _ = write!(
        out,
        "{open}{:02}:{:02}.{:02}{close}",
        cs / 6000,
        cs / 100 % 60,
        cs % 100
    );
}

/// `words` with each word time, as `<00:12.30>`, moved by `moved`.
fn move_words(out: &mut String, words: &str, moved: &dyn Fn(i64) -> i64) {
    let mut rest = words;
    let mut unclosed = false;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let ms = time_closed_by(after, &[']', '>']).map(|(ms, _)| ms);
        let close = ms.filter(|_| !unclosed).and_then(|_| after.find('>'));
        unclosed |= ms.is_some() && close.is_none();
        if let Some((close, ms)) = close.zip(ms) {
            stamp(out, moved(ms), '<', '>');
            rest = &after[close + 1..];
        } else {
            out.push('<');
            rest = after;
        }
    }
    out.push_str(rest);
}

/// LRC timed for another cut of the recording: every time it holds, a
/// line's `[mm:ss.xx]` and a word's `<mm:ss.xx>`, moved by its own
/// `[offset:]`, which it then needs no more, then `offset_ms` earlier,
/// then shortened by `stretch_ppm` parts per million for a cut that plays
/// the recording that much longer. Of the lines that would start before
/// the track does, the one still sung as it begins starts at 0:00 and
/// those over by then are dropped; untimed lines are kept, but for a
/// `[length:]`, which no more says how long the lyrics run once moved.
#[must_use]
pub fn shift_lrc(text: &str, offset_ms: i64, stretch_ppm: i64) -> String {
    let lrc = Lrc::parse(text);
    let moving = offset_ms != 0 || stretch_ppm != 0 || lrc.offset_ms != 0;
    let moved = |ms: i64| {
        unstretch(
            ms.saturating_sub(lrc.offset_ms).saturating_sub(offset_ms),
            stretch_ppm,
        )
    };
    let all: Vec<i64> = lrc
        .lines
        .iter()
        .flat_map(|l| match l {
            Line::Timed { times, .. } => times.clone(),
            Line::Other(_) => Vec::new(),
        })
        .map(moved)
        .collect();
    let begun = all
        .iter()
        .copied()
        .filter(|ms| *ms < 0)
        .max()
        .filter(|_| !all.contains(&0));
    let mut out = String::new();
    for line in &lrc.lines {
        match line {
            Line::Timed { times, rest } => {
                let starts: Vec<i64> = times
                    .iter()
                    .map(|ms| moved(*ms))
                    .filter(|ms| *ms >= 0 || Some(*ms) == begun)
                    .collect();
                if starts.is_empty() {
                    continue;
                }
                for ms in starts {
                    stamp(&mut out, ms, '[', ']');
                }
                move_words(&mut out, rest, &moved);
            }
            Line::Other(text) if moving && id_tag(text, "length").is_some() => continue,
            Line::Other(text) => out.push_str(text),
        }
        out.push('\n');
    }
    out
}

/// `words` with each word time, as `<00:12.30>`, written as `write`
/// writes its milliseconds, or left out where it writes none; any other
/// `<` is sung.
pub(crate) fn rewrite_word_times(
    words: &str,
    write: &mut dyn FnMut(i64) -> Option<String>,
) -> String {
    let mut out = String::with_capacity(words.len());
    let mut rest = words;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        if let Some((ms, close)) = time_closed_by(after, &['>']) {
            out.extend(write(ms));
            rest = &after[close + 1..];
        } else {
            out.push('<');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// A line of LRC as its times open it: each time it opens with, what
/// follows them, and whether a bracket shaped as a time that reads as
/// none follows them, as `[00:-3.00]` or `[01:00:00.00]`. Such a line is
/// damaged: no lyric, no header, and not written on. Every reader of a
/// line's times reads them here, so none takes a damaged time for text.
/// A space before a time, as in an indented line or in `[00:10.00]
/// [00:20.00]`, is read past.
pub(crate) struct Opened<'a> {
    pub times: Vec<i64>,
    pub rest: &'a str,
    pub damaged: bool,
}

pub(crate) fn opened(line: &str) -> Opened<'_> {
    let mut rest = line;
    let mut times = Vec::new();
    while let Some((ms, after)) = rest.trim_start().strip_prefix('[').and_then(lrc_time) {
        times.push(ms);
        rest = after;
    }
    Opened {
        times,
        rest,
        damaged: time_shaped(rest),
    }
}

/// Whether `s` opens with a bracket holding only what a time is written
/// with, digits and `: . , + - e E`, a digit and a colon among them; an
/// ID tag's name, as `length` or `offset`, holds other letters.
pub(crate) fn time_shaped(s: &str) -> bool {
    let inner = s
        .trim_start()
        .strip_prefix('[')
        .and_then(|r| r.split_once(']'))
        .map(|(inner, _)| inner);
    inner.is_some_and(|i| {
        i.contains(':')
            && i.bytes().any(|b| b.is_ascii_digit())
            && i.bytes()
                .all(|b| b.is_ascii_digit() || b":.,+-eE".contains(&b))
    })
}

/// `mm:ss.xx]` or `mm:ss.xxx]` at the start of `s`, in milliseconds,
/// and what follows the bracket.
pub(crate) fn lrc_time(s: &str) -> Option<(i64, &str)> {
    let (ms, close) = time_closed_by(s, &[']'])?;
    Some((ms, &s[close + 1..]))
}

/// A time at the start of `s`, closed by the first of `closers` after it,
/// and where that closer is. A time holds only digits, `:`, `.` and `,`,
/// so it is read without looking past them: a line of a thousand `<`
/// reads each in a step, not to the line's end. Its seconds are under
/// 60, as no tool writes more; minutes run on.
fn time_closed_by(s: &str, closers: &[char]) -> Option<(i64, usize)> {
    let close = s.find(|c: char| !(c.is_ascii_digit() || matches!(c, ':' | '.' | ',')))?;
    if !s[close..].starts_with(closers) {
        return None;
    }
    let tag = &s[..close];
    let (min, sec) = tag.split_once(':')?;
    // `[01:02.50]`, `[01:02:50]` as some tools write it, or `[01:02,50]`
    // with a decimal comma.
    let (whole, frac) = sec.split_once(['.', ':', ',']).unwrap_or((sec, "0"));
    let digits = |d: &str| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit());
    if !(digits(min) && digits(whole) && digits(frac)) || whole.parse::<u32>().ok()? >= 60 {
        return None;
    }
    let frac_ms = match frac.len() {
        1 => frac.parse::<i64>().ok()? * 100,
        2 => frac.parse::<i64>().ok()? * 10,
        _ => frac[..3].parse::<i64>().ok()?,
    };
    let ms = min
        .parse::<i64>()
        .ok()?
        .checked_mul(60_000)?
        .checked_add(whole.parse::<i64>().ok()?.checked_mul(1000)?)?
        .checked_add(frac_ms)?;
    Some((ms, close))
}

/// `ms` played `stretch_ppm` parts per million longer, brought back.
fn unstretch(ms: i64, stretch_ppm: i64) -> i64 {
    if stretch_ppm == 0 {
        return ms;
    }
    (ms as f64 / (1.0 + units::ratio_of_ppm(stretch_ppm as f64))).round() as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_of_unclosed_brackets_is_read_in_one_pass() {
        let n = 200_000;
        for body in [
            "<".repeat(n),
            "<a".repeat(n / 2),
            "<1:2]".repeat(n / 5),
            "{\\".repeat(n / 2),
        ] {
            let text = format!("[00:01.00]Paper comets {body}\n");
            assert!(clean_lrc(&text).len() <= text.len());
            assert_eq!(timing(&text).map(|t| t.lines), Some(1));
            assert!(sung(&text).len() <= text.len());
            assert!(shift_lrc(&text, 500, 0).starts_with("[00:00.50]Paper comets"));
        }
        assert_eq!(
            shift_lrc("[00:02.00]a <00:03.00>b <00:04.00]c <5\n", 1000, 0),
            "[00:01.00]a <00:02.00>b <00:04.00]c <5\n",
            "a word time is closed by `>`"
        );
    }

    #[test]
    fn signs_are_sung_word_times_are_not_and_huge_times_are_no_times() {
        assert_eq!(sung("[00:01.00]we go -> home"), "we go -> home\n");
        assert_eq!(
            sung("plain words > here\nI <3 the tide\n"),
            "plain words > here\nI <3 the tide\n"
        );
        assert_eq!(
            sung("[00:01.00]<00:01.00>rain <00:01.50>falls"),
            "rain falls\n"
        );
        assert_eq!(sung("[9999999999999999:00.00]x"), "");
        assert_eq!(timing("[9999999999999999:00.00]x"), None);
        let _ = shift_lrc("[153722867280912:55.807]x", -1, 0);
        assert_eq!(
            decode(b"[00:01.00]a\r[00:02.00]b\r"),
            "[00:01.00]a\n[00:02.00]b\n"
        );
    }

    #[test]
    fn lyrics_files_decode_from_any_common_encoding() {
        let lrc = "[00:01.00]雨\n";
        let crlf = "[00:01.00]雨\r\n";
        let mut bom = vec![0xEF, 0xBB, 0xBF];
        bom.extend_from_slice(crlf.as_bytes());
        let le: Vec<u8> = [0xFF, 0xFE]
            .into_iter()
            .chain(crlf.encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        let be: Vec<u8> = [0xFE, 0xFF]
            .into_iter()
            .chain(crlf.encode_utf16().flat_map(u16::to_be_bytes))
            .collect();
        for bytes in [lrc.as_bytes(), &bom, &le, &be] {
            assert_eq!(decode(bytes), lrc);
        }
    }

    #[test]
    fn lyrics_files_in_a_legacy_encoding_decode_by_their_bytes() {
        let texts = [
            (
                encoding_rs::GBK,
                "[00:01.00]灯塔下的雨还在下\n[00:05.00]我们沿着河岸走回家\n[00:09.00]风吹过安静的街道\n",
            ),
            (
                encoding_rs::SHIFT_JIS,
                "[00:01.00]灯台の下で雨が降っている\n[00:05.00]川沿いの道を歩いて帰ろう\n[00:09.00]静かな町に風が吹く\n",
            ),
            (
                encoding_rs::WINDOWS_1252,
                "[00:01.00]Déjà la pluie sur le phare\n[00:05.00]On rentre à pied, côté rivière\n",
            ),
        ];
        for (encoding, lrc) in texts {
            let (bytes, _, lossy) = encoding.encode(lrc);
            assert!(!lossy);
            assert_eq!(decode(&bytes), lrc, "{}", encoding.name());
        }
    }

    #[test]
    fn a_damaged_file_in_a_legacy_encoding_loses_only_its_damaged_bytes() {
        let texts = [
            (encoding_rs::GBK, "灯塔下的雨还在下", "我们沿着河岸走回家"),
            (encoding_rs::BIG5, "燈塔下的雨還在下", "我們沿著河岸走回家"),
            (
                encoding_rs::EUC_KR,
                "등대 아래 비가 내려",
                "우리는 강을 따라 걸었다",
            ),
            (encoding_rs::EUC_JP, "青い灯台の上で", "ふたりは歌った"),
            (encoding_rs::SHIFT_JIS, "青い灯台の上で", "ふたりは歌った"),
        ];
        for (encoding, first, second) in texts {
            let lrc = format!("[00:01.00]{first}\n[00:05.00]{second}\n");
            let (bytes, _, lossy) = encoding.encode(&lrc);
            assert!(!lossy);
            let (head, tail) = lrc.split_at(lrc.rfind(']').unwrap() + 1);
            let stray = [
                &encoding.encode(head).0[..],
                &[0xFF],
                &encoding.encode(tail).0,
            ]
            .concat();
            let marked = format!("{head}\u{FFFD}{tail}");
            assert_eq!(
                decode(&stray),
                marked,
                "{} with a stray byte",
                encoding.name()
            );
            let cut = &bytes[..bytes.len() - 2];
            let mut whole: Vec<char> = lrc.trim_end().chars().collect();
            whole.pop();
            let cut_off = format!("{}\u{FFFD}", String::from_iter(whole));
            assert_eq!(decode(cut), cut_off, "{} cut off", encoding.name());
            assert!(read(cut).is_some());
        }
    }

    fn guessed(bytes: &[u8]) -> &'static encoding_rs::Encoding {
        let mut detector = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Deny);
        detector.feed(bytes, true);
        detector.guess(None, chardetng::Utf8Detection::Deny)
    }

    #[test]
    fn short_lyrics_decode_as_text_where_letter_pairs_alone_mislead() {
        let lrc = "[00:01.00]青い灯台の上で\n[00:04.00]ふたりは歌った\n";
        let (bytes, _, _) = encoding_rs::SHIFT_JIS.encode(lrc);
        assert_eq!(guessed(&bytes), encoding_rs::WINDOWS_1251, "the case read");
        assert_eq!(decode_doubting(&bytes), (lrc.to_string(), None));
        assert_eq!(read(&bytes).as_deref(), Some(lrc));
    }

    #[test]
    fn an_la_tag_names_the_family_of_encodings_a_file_is_read_in() {
        let lrc = "[la:tr]\n[00:01.00]Kağıt ay\n";
        let (bytes, _, _) = encoding_rs::WINDOWS_1254.encode(lrc);
        assert_eq!(guessed(&bytes), encoding_rs::WINDOWS_1252, "the case read");
        assert_eq!(decode_doubting(&bytes), (lrc.to_string(), None));
        let unnamed = lrc.replace("[la:tr]\n", "");
        let (bytes, _, _) = encoding_rs::WINDOWS_1254.encode(&unnamed);
        assert_eq!(
            decode(&bytes),
            "[00:01.00]Kaðýt ay\n",
            "as letter pairs say"
        );
        for (tag, family) in [
            ("ja", "jp"),
            ("jpn", "jp"),
            ("zh-TW", "tw"),
            ("zh-Hant", "tw"),
            ("zh", "cn"),
            ("ko", "kr"),
            ("uk", "ru"),
            ("tr", "tr"),
        ] {
            let lang = Lang::parse(tag).unwrap();
            assert_eq!(family_of(&lang), Some(family.as_bytes()), "{tag}");
        }
        assert_eq!(family_of(&Lang::parse("fr").unwrap()), None);
        let named = named_language(b"[ar:X]\r\n[LA: ko ]\r\n");
        assert_eq!(named.map(|l| l.to_string()).as_deref(), Some("ko"));
    }

    #[test]
    fn a_cjk_reading_of_a_few_bytes_is_taken_in_doubt_of_another() {
        let lrc = "[00:01.00]\u{96e8}\n";
        let (bytes, _, _) = encoding_rs::GBK.encode(lrc);
        assert_ne!(guessed(&bytes), encoding_rs::GBK, "the case read");
        let (text, doubt) = decode_doubting(&bytes);
        assert_eq!(text, lrc);
        assert_eq!(doubt.map(|d| d.taken), Some(encoding_rs::GBK));
        let tagged = [b"[la:zh]\n".as_slice(), &bytes].concat();
        assert_eq!(decode_doubting(&tagged).1, None, "the tag settles it");
    }

    #[test]
    fn mojibake_reads_as_odder_than_text() {
        let lrc = "[00:01.00]青い灯台の上で\n[00:04.00]ふたりは歌った\n";
        let (bytes, _, _) = encoding_rs::SHIFT_JIS.encode(lrc);
        for wrong in [encoding_rs::WINDOWS_1251, encoding_rs::GBK] {
            let text = wrong.decode(&bytes).0;
            assert!(oddities(&text, wrong) > 5, "{text}");
        }
        for (text, encoding) in [
            (lrc, encoding_rs::SHIFT_JIS),
            (
                "Déjà la pluie sur l’été, « côté rivière »",
                encoding_rs::WINDOWS_1252,
            ),
            ("Дождь над маяком, мы идём домой", encoding_rs::WINDOWS_1251),
            ("등대 아래 비가 내려", encoding_rs::EUC_KR),
            ("灯塔下的雨还在下", encoding_rs::GBK),
            ("燈塔下的雨還在下", encoding_rs::BIG5),
            ("Βροχή πάνω από τον φάρο", encoding_rs::WINDOWS_1253),
        ] {
            assert_eq!(oddities(text, encoding), 0, "{text}");
        }
    }

    #[test]
    fn a_doubt_names_both_encodings_and_how_to_settle_it() {
        let doubt = Doubt {
            taken: encoding_rs::GBK,
            other: encoding_rs::BIG5,
        };
        let said = doubt.to_string();
        assert!(
            said.contains("read as GBK") && said.contains("Big5"),
            "{said}"
        );
        assert!(said.contains("[la:"), "{said}");
    }

    #[test]
    fn a_time_with_a_colon_before_its_fraction_reads() {
        assert_eq!(lrc_time("01:02:50]x"), Some((62_500, "x")));
        assert_eq!(lrc_time("01:02.50]x"), Some((62_500, "x")));
        assert_eq!(lrc_time("00:03,50]x"), Some((3_500, "x")));
        assert_eq!(lrc_time("01:59.99]x"), Some((119_990, "x")));
        assert_eq!(lrc_time("99:99.99]x"), None);
        assert_eq!(lrc_time("00:60.00]x"), None);
    }

    #[test]
    fn a_line_opened_by_a_time_that_reads_as_none_is_no_lyric() {
        let lrc = "[ar:Lumo Fenn]\n[length:04:00]\n[00:-3.00]Minus\n[01:00:00.00]Hours\n\
                   [00:1e1]Exponent\n[00:01.00][00:99.99]Late\n[00:02.00]Sung\n";
        assert_eq!(sung(lrc).trim(), "Sung");
        let moved = shift_lrc(lrc, 1000, 0);
        assert!(
            !moved.contains("Minus") && !moved.contains("Hours"),
            "{moved}"
        );
        assert!(
            !moved.contains("Exponent") && !moved.contains("Late"),
            "{moved}"
        );
        assert!(
            moved.contains("[00:01.00]Sung") && moved.contains("[ar:Lumo Fenn]"),
            "{moved}"
        );
        let cleaned = crate::clean::lyrics::all(lrc);
        assert!(
            !cleaned.contains("Minus") && !cleaned.contains("Late"),
            "{cleaned}"
        );
        assert_eq!(timing(lrc).map(|t| t.lines), Some(1));
    }

    #[test]
    fn a_time_after_a_space_or_a_tab_reads_as_a_time() {
        let lrc = "[ti:Lantern Weather]\n [00:01.00]first\n\t[00:05.00]second\n\
                   [00:09.00] [00:20.00]twice\n";
        assert_eq!(sung(lrc), "first\nsecond\ntwice\n");
        assert_eq!(
            timing(lrc),
            Some(Timing {
                lines: 4,
                first_ms: 1000,
                last_ms: 20_000
            })
        );
        assert_eq!(
            shift_lrc(lrc, 0, 0),
            "[ti:Lantern Weather]\n[00:01.00]first\n[00:05.00]second\n[00:09.00][00:20.00]twice\n"
        );
        assert_eq!(until(lrc, 10_000), (lrc.replace(" [00:20.00]", ""), 0));
        let ctx = crate::clean::lyrics::Context::default();
        let cleaned = crate::clean::lyrics::clean(lrc, &ctx, &[]);
        assert_eq!(cleaned.damaged, 0);
        assert_eq!(
            cleaned.text,
            "[ti:Lantern Weather]\n[00:01.00]first\n[00:05.00]second\n[00:09.00] [00:20.00]twice\n"
        );
    }

    #[test]
    fn utf16_without_a_mark_is_told_and_other_data_is_no_text() {
        let lrc = "[00:01.00]first line\n[00:05.00]second line\n";
        let le: Vec<u8> = lrc.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let be: Vec<u8> = lrc.encode_utf16().flat_map(u16::to_be_bytes).collect();
        assert_eq!(decode(&le), lrc);
        assert_eq!(decode(&be), lrc);
        assert!(is_text(lrc));
        let cyrillic = "[00:07.43]Пример первой строки песни\n[00:11.00]и второй строки\n";
        let le: Vec<u8> = cyrillic.encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(decode(&le), cyrillic);
        let noise: Vec<u8> = (0..4000_u32)
            .map(|i| i.wrapping_mul(2_654_435_761).to_le_bytes()[2])
            .collect();
        assert!(read(&noise).is_none());
    }

    #[test]
    fn a_line_past_the_song_s_end_and_its_grace_is_left_out() {
        let lrc = "[ar:Marlo Venn]\n[00:05.00]five\n[00:21.00][999999999:00.00]huge\n\
                   [00:23.00]late\n[00:30.00]\n[00:19.00]<00:19.50>last\n";
        let (kept, left_out) = until(lrc, 20_000);
        assert_eq!(
            kept,
            "[ar:Marlo Venn]\n[00:05.00]five\n[00:21.00]huge\n[00:19.00]<00:19.50>last\n"
        );
        assert_eq!(left_out, 1);
    }

    #[test]
    fn webvtt_loses_its_style_and_region_blocks_alone() {
        let vtt = "WEBVTT\n\nSTYLE\n::cue { color: red }\n\nREGION\nid:low\n\n\
                   NOTE a STYLE word\n\n00:00:01.000 --> 00:00:02.000\nSTYLE of the night\n";
        assert_eq!(
            webvtt_cues(vtt),
            "WEBVTT\n\n\n\nNOTE a STYLE word\n\n00:00:01.000 --> 00:00:02.000\nSTYLE of the night\n"
        );
    }

    #[test]
    fn a_control_character_costs_lyrics_only_itself() {
        let sung = "[00:01.00]one\n[00:02.00]two\n";
        for stray in [
            "\u{1A}",
            "\u{1B}[31m",
            "\u{7}",
            "\u{B}",
            "\u{C}",
            "\u{7F}",
            "\0",
            "\u{85}",
        ] {
            let lrc = format!("[00:01.00]one\r\n[00:02.00]two\r\n{stray}");
            assert_eq!(read(lrc.as_bytes()).as_deref(), Some(sung), "{stray:?}");
            let twice = format!("[00:01.00]one{stray}\r\n[00:02.00]two\r\n{stray}");
            assert_eq!(as_read(&twice), sung, "{stray:?}");
        }
        assert_eq!(as_read("a\u{1B}[0;1;31mb\u{1B}c\td\n"), "abc\td\n");
    }

    #[test]
    fn subtitle_markup_is_no_lyric() {
        assert_eq!(
            clean_lrc("[00:40.00]<i>Third</i> line in <font color=\"#fff\">ink</font>\n"),
            "[00:40.00]Third line in ink\n"
        );
        assert_eq!(
            clean_lrc("[00:41.00]{\\an8}<00:41.50>Lantern <00:42.00>weather\n"),
            "[00:41.00]<00:41.50>Lantern <00:42.00>weather\n"
        );
        assert_eq!(clean_lrc("[00:43.00]a < b {c}\n"), "[00:43.00]a < b {c}\n");
    }

    #[test]
    fn a_damaged_utf8_file_loses_only_its_damage() {
        let mut bytes = "[00:01.00]灯塔下的雨\n[00:05.00]Déjà vu\n"
            .as_bytes()
            .to_vec();
        bytes[13] = 0xFF;
        let text = decode(&bytes);
        assert!(text.contains("的雨") && text.contains("Déjà vu"), "{text}");
        assert!(text.contains('\u{FFFD}'));
    }
    use crate::info;

    fn sub(index: u32, language: &str, title: &str) -> Subtitle {
        Subtitle {
            index,
            language: Some(language.into()),
            title: Some(title.into()),
        }
    }

    fn video(json: &str) -> VideoInfo {
        info::parse(json.as_bytes()).unwrap()
    }

    fn prefs(p: &[&str]) -> Vec<Lang> {
        p.iter().map(|s| Lang::parse(s).unwrap()).collect()
    }

    // The streams and names of a real original.
    fn real() -> (Vec<Subtitle>, VideoInfo) {
        let subs = vec![
            sub(2, "zho", "Chinese (Traditional)"),
            sub(3, "eng", "English"),
            sub(4, "fin", "Filipino"),
            sub(5, "fra", "French"),
        ];
        let info = video(
            r#"{"subtitles": {
                "zh-Hant": [{"name": "Chinese (Traditional)"}],
                "en": [{"name": "English"}],
                "fil": [{"name": "Filipino"}],
                "fr": [{"name": "French"}]}}"#,
        );
        (subs, info)
    }

    #[test]
    fn a_missing_first_choice_falls_through_to_the_next() {
        let (subs, info) = real();
        assert_eq!(
            pick(&prefs(&["ja", "en"]), &subs, &info).map(|s| s.index),
            Some(3)
        );
    }

    #[test]
    fn the_title_finds_a_stream_its_tag_gets_wrong() {
        let (subs, info) = real();
        assert_eq!(
            pick(&prefs(&["fil"]), &subs, &info).map(|s| s.index),
            Some(4)
        );
    }

    #[test]
    fn a_base_code_covers_its_regional_variants() {
        let (subs, info) = real();
        assert_eq!(
            pick(&prefs(&["zh"]), &subs, &info).map(|s| s.index),
            Some(2)
        );
    }

    #[test]
    fn a_second_track_in_one_language_reads_as_that_language() {
        let codes = |c: &[&str]| Language::Codes(c.iter().map(|c| (*c).to_string()).collect());
        assert_eq!(codes(&["en-Ab1-Cd2Ef3g"]).langs(), prefs(&["en"]));
        assert_eq!(
            codes(&["zh-Hant", "pt-orig"]).langs(),
            prefs(&["zh-Hant", "pt"])
        );
        assert_eq!(codes(&["und-Ab1-Cd2Ef3g"]).langs(), Vec::<Lang>::new());
    }

    #[test]
    fn the_language_tag_is_used_when_the_info_has_no_names() {
        let subs = vec![sub(5, "jpn", "")];
        assert_eq!(
            pick(&prefs(&["ja"]), &subs, &VideoInfo::default()).map(|s| s.index),
            Some(5)
        );
    }

    #[test]
    fn a_generated_caption_is_never_the_lyrics() {
        // Only YouTube's captions exist in Japanese: the stream carries
        // the right tag but no person wrote it.
        let subs = vec![sub(2, "jpn", ""), sub(3, "eng", "English")];
        let info = video(
            r#"{"subtitles": {"en": [{"name": "English"}]},
                "automatic_captions": {"ja": [{"ext": "vtt"}]}}"#,
        );
        assert_eq!(
            pick(&prefs(&["ja", "en"]), &subs, &info).map(|s| s.index),
            Some(3)
        );
    }

    #[test]
    fn nothing_matches_no_preference() {
        let (subs, info) = real();
        assert!(pick(&prefs(&["ko"]), &subs, &info).is_none());
        assert!(pick(&[], &subs, &info).is_none());
    }

    #[test]
    fn a_stream_named_for_a_preference_beats_a_later_one() {
        let (subs, info) = real();
        assert_eq!(
            preference(&prefs(&["fr", "en"]), &language(&subs[1], &info).unwrap()),
            Some((1, Fit::Exact))
        );
        assert_eq!(
            preference(&prefs(&["ja"]), &Language::Unstated),
            Some((0, Fit::Exact)),
            "a file is taken at its word"
        );
    }

    #[test]
    fn cues_symbols_and_credits_are_no_lyrics() {
        for no in [
            "♪",
            "  ",
            "[Music]",
            "（音楽）",
            "作詞：ほしのきり",
            "Music by X",
            "Lyrics: Y",
            "【MV】",
            "[Chorus]",
            "[Verse 2: Marlo Venn]",
            "(Guitar solo)",
            "(x2)",
            "（間奏）",
            "Lyrics/music: Marlo Venn",
            "Verse 1:",
            "Pre-Chorus:",
            "CHORUS",
            "VERSE 2 x2",
            "[Rap]",
            "[Strophe 1]",
            "{Chorus}",
            "{Verse 2: Ada Quill}",
            "[Chorus x2]",
        ] {
            assert_eq!(sung(no), "", "{no}");
        }
        for credit in [
            "© 2024 Marlo Venn",
            "(c) 2024 Marlo Venn",
            "℗ 2024 Glass Orchard Records",
            "Copyright 2024 Marlo Venn",
            "English translation by Ada Quill",
            "Translated by Ada Quill",
            "Written by Marlo Venn",
        ] {
            assert_eq!(kind(credit), Kind::Credit, "{credit}");
        }
        for yes in [
            "Music fills the harbor",
            "(I) miss the tide (so)",
            "灯台の夢",
            "Lyrics of a song I wrote",
            "(Down by the river, down by the shore)",
            "Music by the water plays all night",
            "Mix: the night and the morning light",
            "Chorus of the gulls",
            "Bridge",
            "HOLD ON",
            "Chorus: sing it louder",
            "(c) is for the cold",
        ] {
            assert_eq!(sung(yes), format!("{yes}\n"), "{yes}");
        }
    }

    #[test]
    fn a_credit_is_one_only_before_the_first_line_sung_or_after_the_last() {
        let lrc = "[00:01.00]Lyrics: Marlo Venn\n[00:02.00]作曲：ほしのきり\n\
                   [00:05.00]The lamps along the quay\n\
                   [00:08.00](Down by the quay, down by the lamps)\n\
                   [00:11.00]Music by Ada Quill burns low\n\
                   [00:14.00][Chorus]\n[00:17.00]Last of the lamps\n\
                   [00:20.00]Mix: Tobin Ash\n";
        assert_eq!(
            clean_lrc(lrc),
            "[00:05.00]The lamps along the quay\n\
             [00:08.00](Down by the quay, down by the lamps)\n\
             [00:11.00]Music by Ada Quill burns low\n\
             [00:17.00]Last of the lamps\n"
        );
        assert_eq!(
            sung("Arranged by Tobin Ash\n\nfirst line\nArranged by Tobin Ash\nlast line\n"),
            "first line\nArranged by Tobin Ash\nlast line\n"
        );
    }

    #[test]
    fn cleaning_drops_timed_cues_and_keeps_headers() {
        assert_eq!(
            clean_lrc("[ar:x]\n[00:01.00]♪\n[00:02.00]sung\n[00:03.00][Music]\n"),
            "[ar:x]\n[00:02.00]sung\n"
        );
    }

    #[test]
    fn timing_spans_the_timed_lines() {
        assert_eq!(
            timing("[ar:x]\n[00:02.00]a\n[01:00.50]b\n"),
            Some(Timing {
                lines: 2,
                first_ms: 2000,
                last_ms: 60_500
            })
        );
        assert_eq!(timing("plain words\n"), None);
    }

    #[test]
    fn lrc_moves_earlier_by_the_offset() {
        let lrc = "[00:01.85](intro)\n[00:05.45]line\n[01:02.300][01:10.00]twice\n[ar:x]\n";
        assert_eq!(
            shift_lrc(lrc, 920, 0),
            "[00:00.93](intro)\n[00:04.53]line\n[01:01.38][01:09.08]twice\n[ar:x]\n"
        );
    }

    #[test]
    fn the_first_offset_moves_the_lines_as_the_headers_read_it() {
        let lrc = "[offset:+500]\n[offset:-900]\n[00:02.00]on Kessler Row\n";
        assert_eq!(headers(lrc).offset_ms, 500);
        assert_eq!(shift_lrc(lrc, 0, 0), "[00:01.50]on Kessler Row\n");
    }

    #[test]
    fn a_line_over_before_the_track_starts_is_dropped_and_one_still_sung_starts_it() {
        assert_eq!(
            shift_lrc("[00:00.20]gone\n[00:00.50]sung\n[00:02.00]kept\n", 1000, 0),
            "[00:00.00]sung\n[00:01.00]kept\n"
        );
        assert_eq!(
            shift_lrc("[00:00.50]gone\n[00:01.00]kept\n", 1000, 0),
            "[00:00.00]kept\n"
        );
    }

    #[test]
    fn a_later_track_moves_lines_later() {
        assert_eq!(shift_lrc("[00:59.99]x\n", -20, 0), "[01:00.01]x\n");
        // A cut 0.1% slow plays the line at 200.2 s where the track does at 200 s.
        assert_eq!(shift_lrc("[03:20.20]x\n", 0, 1000), "[03:20.00]x\n");
    }

    #[test]
    fn a_move_moves_word_times_folds_the_offset_and_rounds() {
        assert_eq!(
            shift_lrc("[00:06.00]<00:05.00>the <00:05.40>lamps go out\n", -1000, 0),
            "[00:07.00]<00:06.00>the <00:06.40>lamps go out\n"
        );
        assert_eq!(
            shift_lrc("[ar:x]\n[offset:+500]\n[00:02.00]on Kessler Row\n", 0, 0),
            "[ar:x]\n[00:01.50]on Kessler Row\n",
            "[offset:+500] sings each line 500 ms sooner"
        );
        assert_eq!(
            shift_lrc("[00:30.005]x\n[00:05.129]y\n", 0, 0),
            "[00:30.01]x\n[00:05.13]y\n"
        );
        assert_eq!(
            shift_lrc("[length:03:00]\n[00:02.00]a\n", 1000, 0),
            "[00:01.00]a\n",
            "a length no more says how long the lines run"
        );
        assert_eq!(
            shift_lrc("[length:03:00]\n[00:02.00]a\n", 0, 0),
            "[length:03:00]\n[00:02.00]a\n"
        );
        assert_eq!(
            shift_lrc("[00:01.00]a <tag> b\n", 0, 0),
            "[00:01.00]a <tag> b\n"
        );
    }

    #[test]
    fn a_timed_line_of_no_words_ends_the_one_before_and_stays() {
        let lrc = "[00:02.00]sung\n[00:08.00]\n[00:09.00]♪\n";
        assert_eq!(clean_lrc(lrc), "[00:02.00]sung\n[00:08.00]\n");
        assert_eq!(
            timing(&clean_lrc(lrc)).map(|t| (t.lines, t.last_ms)),
            Some((1, 2000))
        );
    }

    #[test]
    fn a_stated_length_is_read_in_minutes_and_seconds() {
        assert_eq!(stated_length("[ar:x]\n[length: 03:25.50]\n"), Some(205_500));
        assert_eq!(stated_length("[length:1:02:03]\n"), Some(3_723_000));
        assert_eq!(stated_length("[00:01.00]line\n"), None);
        assert_eq!(stated_length("[length:soon]\n"), None);
        assert_eq!(stated_length("[LENGTH : 2:00]\n"), Some(120_000));
        assert_eq!(stated_length("[length:-3:00]\n"), None);
        assert_eq!(stated_length("[length:0]\n"), None);
        assert_eq!(stated_length("[length:inf]\n"), None);
        assert_eq!(stated_length("[length:1e400]\n"), None);
    }

    #[test]
    fn a_file_of_text_too_long_to_be_lyrics_is_none() {
        let line = "[00:01.00]Paper comets\n";
        let most = line.repeat((8 << 20) / line.len());
        assert!(read(most.as_bytes()).is_some());
        assert_eq!(read((most + line).as_bytes()), None);
    }
}
