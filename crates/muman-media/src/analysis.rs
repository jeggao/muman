//! A source's audio analyzed whole, in one pass of every analyzer that
//! wants it.
//!
//! ffmpeg decodes the audio stream to 32-bit float WAV on its stdout, at
//! the source's own rate and in its own channels, and [`Pass`] hands the
//! frames to each [`Analyzer`] as they arrive: no file is written, so an
//! hour-long video costs no scratch space. The WAV header, unlike raw
//! PCM, carries the rate and channels the decoder produced, which can
//! differ from what a container declares, and the speakers' mask an
//! analyzer weighs channels by. The pass shares the decode that the
//! fingerprint already takes in [`crate::facts`]' one ffmpeg run.
//!
//! The stream is written with no tags. ffmpeg writes a pipe 32 KiB at a
//! time, and a header longer than that reaches the pipe before ffmpeg can
//! go back to state its chunks' sizes: a LIST chunk of a source's tags
//! past it, as a FLAC whose comment held a rip log of 42 KB, said it held
//! 0xFFFFFFFF bytes, and the pass, waiting for its end, kept the whole
//! decode as header and measured nothing. A header is read no further
//! than [`HEADER_MOST`] all the same: a chunk reaching past it, a header
//! that is no WAV, and a stream ending before its samples begin are each
//! a stream not read, and [`Pass::unread`] says why. Its kinds record no
//! value, and `check --decode` says the source does not decode.
//!
//! Each kind of analysis is versioned by its own method, so a kind added
//! or changed is caught up alone, by one decode, without measuring prints
//! or quality again: [`Analysis::stale`] names the kinds a source lacks,
//! and a pass runs only those. A kind that measured nothing, as loudness
//! on silence, records its method all the same, so it is not tried again
//! until the file or the method changes. A method raised for what it is
//! given to read, not for how it measures, keeps what its earlier
//! versions found from [`Kind::found_since`] on, so the library is not
//! decoded again for it, and takes again, once, each measure an earlier
//! version found nothing of, of the whole audio or a mix, whichever
//! release of muman recorded it ([`Kind::stands`]). Each kind's was raised
//! so when the stream came to hold no tags, to integrity/9, loudness/2
//! and dynamics/2: a stream its tags hid read as one with nothing in it,
//! and a measure that found something was not hidden. loudness/2 also
//! takes a sample past [`LOUDEST`] as that loud, so what loudness/1 found
//! stands only where its sample peak shows no sample passed it
//! ([`loudness::holds`]); and integrity/10 holds FLAC to its STREAMINFO,
//! so of FLAC outside a FLAC file [`crate::facts::AudioFacts`] measures
//! integrity again. A decode stopped by chance, as by a signal, says
//! nothing of the file and records nothing: [`crate::facts`] fails the
//! measure, and the next run takes it again.
//!
//! Every decoded sample is taken as [`clean`] makes it, here, in the
//! excerpts [`crate::quality`] measures and in the copies [`crate::gate`]
//! compares, so each reader of decoded audio measures the same samples:
//! one that is no number, NaN or infinite, as silence, and one past
//! [`LOUDEST`] as that loud. ffmpeg passes a float file's samples through
//! as it holds them, and a damaged one holds any number: a NaN read as a
//! level hung the gate, an infinite sample sized a histogram past what
//! memory holds, and samples of 3e38 summed past what an `f32` holds in
//! the true-peak filter, a peak no store keeps.
//!
//! What a source gets, and what each step of a song's writing does with
//! it, sits in four layers, each one place for what joins it later:
//!
//! 1. **Analysis**, here: one decode, many analyzers. Loudness
//!    ([`crate::loudness`]) is the first, and the peaks dynamics are
//!    ranked by ([`crate::dynamics`]) the second; silence at the ends, DC
//!    offset or tempo would each be one more [`Kind`], one field of
//!    [`Analysis`] and a module of their own. Integrity
//!    ([`crate::integrity`]) is measured by the pass itself, which counts
//!    the frames decoded and the samples that were no number before any
//!    analyzer sees them, beside what the packets and the stream say
//!    ([`integrity::Found`]); every source takes it, whatever the
//!    settings, and a mix, which holds no other packets, none.
//! 1. **Album pooling**, in `reconcile`'s planning: songs are
//!    grouped by album once, and loudness pools its songs' blocks over
//!    each group, as an album's loudness range or dynamic range would.
//! 1. **Derivation**, in `resolve::Plan`: what a song should get
//!    is held as whole numbers, and its tags, lossless edits and filters
//!    are derived from them and the format it is written in.
//! 1. **Output**, in `render` and [`crate::codec`]: tags a retag
//!    rewrites; lossless edits after muxing, such as the Opus header's
//!    gain, which a retag makes too; and filters on the samples, which
//!    only an encode can apply.

use serde::{Deserialize, Serialize};

use crate::dynamics;
use crate::integrity;
use crate::loudness;

/// The loudest a decoded sample is taken to stand: 120 dB past full
/// scale. Float audio holds samples past full scale, a master a few
/// decibels and a lossy decode's overshoot less, and no recording stands
/// within 60 dB of this. A sample past it is taken as this loud, where no
/// reader tells a louder one apart: [`crate::dynamics`] counts every
/// frame past its ceiling alike, and `loudness::Level` takes a peak past
/// 4,295 times full scale, more millionths than 32 bits hold, for none.
pub const LOUDEST: f32 = 1e6;

/// A decoded sample as every measure takes it: one that is no number,
/// NaN or infinite, as silence, and one past [`LOUDEST`] as that loud.
#[must_use]
pub fn clean(sample: f32) -> f32 {
    if sample.is_finite() {
        sample.clamp(-LOUDEST, LOUDEST)
    } else {
        0.0
    }
}

/// What is analyzed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Loudness,
    Integrity,
    Dynamics,
}

impl Kind {
    /// The method this kind is measured by; a measure by another is
    /// measured again, but for one [`Kind::stands`] keeps.
    #[must_use]
    pub fn method(self) -> &'static str {
        match self {
            Self::Loudness => loudness::METHOD,
            Self::Integrity => integrity::METHOD,
            Self::Dynamics => dynamics::METHOD,
        }
    }

    /// The first version of its method that measured as today's does, a
    /// stream that reads: what it, or one after it, found stands.
    #[must_use]
    pub fn found_since(self) -> u32 {
        match self {
            Self::Loudness => loudness::FOUND_SINCE,
            Self::Integrity => integrity::FOUND_SINCE,
            Self::Dynamics => dynamics::FOUND_SINCE,
        }
    }

    /// Whether `measured`, a measure of this kind, stands: taken by its
    /// method, or a value found by an earlier version from
    /// [`Kind::found_since`] on. One by an earlier version that found
    /// nothing is taken again, as is one by another method or a later
    /// version.
    #[must_use]
    pub fn stands<T>(self, measured: &Measured<T>) -> bool {
        let today = self.method();
        measured.method == today
            || (measured.value.is_some()
                && named(&measured.method).zip(named(today)).is_some_and(
                    |((name, version), (kind, now))| {
                        name == kind && (self.found_since()..now).contains(&version)
                    },
                ))
    }

    /// Whether a source's audio mixed into another layout is measured for
    /// it too, as mixed.
    #[must_use]
    pub fn mixed(self) -> bool {
        match self {
            Self::Loudness => true,
            Self::Integrity | Self::Dynamics => false,
        }
    }
}

/// A measure and the method it was taken by; `value` is `None` where the
/// method found nothing to measure.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(bound(deserialize = "T: Deserialize<'de>"))]
pub struct Measured<T> {
    pub method: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<T>,
}

/// What the whole of a source's audio was found to hold.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Analysis {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loudness: Option<Measured<loudness::Measure>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub integrity: Option<Measured<integrity::Measure>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dynamics: Option<Measured<dynamics::Measure>>,
}

impl Analysis {
    /// The kinds of `wanted` this analysis holds no measure of that
    /// [`Kind::stands`], and of loudness that [`loudness::holds`].
    #[must_use]
    pub fn stale(&self, wanted: &[Kind]) -> Vec<Kind> {
        wanted
            .iter()
            .copied()
            .filter(|&kind| !match kind {
                Kind::Loudness => self
                    .loudness
                    .as_ref()
                    .is_some_and(|m| kind.stands(m) && loudness::holds(m)),
                Kind::Integrity => self.integrity.as_ref().is_some_and(|m| kind.stands(m)),
                Kind::Dynamics => self.dynamics.as_ref().is_some_and(|m| kind.stands(m)),
            })
            .collect()
    }

    /// The loudness measured, if it stands and holds ([`loudness::holds`]).
    #[must_use]
    pub fn loudness(&self) -> Option<&loudness::Measure> {
        let holding = self.loudness.as_ref().filter(|m| loudness::holds(m));
        found(Kind::Loudness, holding)
    }

    /// What the integrity measure found, if it stands.
    #[must_use]
    pub fn integrity(&self) -> Option<&integrity::Measure> {
        found(Kind::Integrity, self.integrity.as_ref())
    }

    /// The peak measured, if it stands.
    #[must_use]
    pub fn dynamics(&self) -> Option<&dynamics::Measure> {
        found(Kind::Dynamics, self.dynamics.as_ref())
    }

    /// `newer` over this analysis: each kind it took replaces this one's.
    pub fn merge(&mut self, newer: Self) {
        if newer.loudness.is_some() {
            self.loudness = newer.loudness;
        }
        if newer.integrity.is_some() {
            self.integrity = newer.integrity;
        }
        if newer.dynamics.is_some() {
            self.dynamics = newer.dynamics;
        }
    }
}

/// What `measured`, a measure of `kind`, found, if it stands.
fn found<T>(kind: Kind, measured: Option<&Measured<T>>) -> Option<&T> {
    measured
        .filter(|m| kind.stands(m))
        .and_then(|m| m.value.as_ref())
}

/// The name and version of a method, `loudness/2` as `("loudness", 2)`.
fn named(method: &str) -> Option<(&str, u32)> {
    let (name, version) = method.split_once('/')?;
    Some((name, version.parse().ok()?))
}

/// The kinds the settings want measured: integrity always, loudness as
/// `loudness` measures it, and peaks where `dynamics` ranks sources by
/// them, which needs their loudness too.
#[must_use]
pub fn wanted(loudness: &crate::loudness::Loudness, dynamics: bool) -> Vec<Kind> {
    let mut kinds = vec![Kind::Integrity];
    if loudness.measured() {
        kinds.push(Kind::Loudness);
        if dynamics {
            kinds.push(Kind::Dynamics);
        }
    }
    kinds
}

/// The decoded stream, as its WAV header gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stream {
    pub rate: u32,
    pub channels: u16,
    /// Which speaker each channel is, in `WAVE_FORMAT_EXTENSIBLE`'s bits,
    /// one per channel in order; `None` when the header names none.
    pub mask: Option<u32>,
}

/// One kind of analysis under way.
pub trait Analyzer {
    /// Whole frames, interleaved, every sample [`clean`].
    fn take(&mut self, frames: &[f32]);
    /// The measure, into its field of `into`.
    fn finish(self: Box<Self>, into: &mut Analysis);
}

fn start(kind: Kind, stream: &Stream) -> Option<Box<dyn Analyzer>> {
    match kind {
        Kind::Loudness => loudness::Meter::new(stream).map(|m| Box::new(m) as Box<dyn Analyzer>),
        Kind::Dynamics => Some(Box::new(dynamics::Meter::new(stream))),
        Kind::Integrity => None,
    }
}

/// The WAV container's chunks before its samples.
#[derive(Default)]
struct Header {
    bytes: Vec<u8>,
    stream: Option<Stream>,
}

/// Bytes the chunks of a WAV header before its samples may reach: twice
/// what ffmpeg writes a pipe at a time, past which it can state no
/// chunk's size, and many times the header of a stream holding no tags.
const HEADER_MOST: usize = 64 * 1024;

/// What a WAV header up to its `data` chunk says, `Ok(None)` while more
/// bytes are needed: the stream and where the samples begin. A chunk
/// reaching past [`HEADER_MOST`] fails it, so no more than that is ever
/// needed.
pub(crate) fn parse_header(bytes: &[u8]) -> Result<Option<(Stream, usize)>, String> {
    if bytes.len() < 12 {
        return Ok(None);
    }
    if !matches!(&bytes[..4], b"RIFF" | b"RF64") || &bytes[8..12] != b"WAVE" {
        return Err("not a WAV stream".into());
    }
    let mut at = 12;
    let mut stream = None;
    loop {
        let Some(chunk) = bytes.get(at..at + 8) else {
            return Ok(None);
        };
        let size = u64::from(u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]));
        let body = at + 8;
        if &chunk[..4] == b"data" {
            let stream = stream.ok_or("WAV samples before their format")?;
            return Ok(Some((stream, body)));
        }
        let end = body as u64 + size + size % 2;
        if end > HEADER_MOST as u64 {
            return Err(format!(
                "a WAV chunk before the samples stating {size} bytes, more than \
                 the {HEADER_MOST} its header may hold"
            ));
        }
        let end = end as usize;
        let Some(content) = bytes.get(body..end) else {
            return Ok(None);
        };
        if &chunk[..4] == b"fmt " {
            stream = Some(parse_format(content)?);
        }
        at = end;
    }
}

const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;

fn parse_format(fmt: &[u8]) -> Result<Stream, String> {
    let u16_at = |i: usize| fmt.get(i..i + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    let u32_at = |i: usize| {
        fmt.get(i..i + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let short = || "a WAV format chunk cut short".to_string();
    let tag = u16_at(0).ok_or_else(short)?;
    let channels = u16_at(2).ok_or_else(short)?;
    let rate = u32_at(4).ok_or_else(short)?;
    let bits = u16_at(14).ok_or_else(short)?;
    let (float, mask) = if tag == WAVE_FORMAT_EXTENSIBLE {
        (
            u16_at(24) == Some(WAVE_FORMAT_IEEE_FLOAT),
            u32_at(20).filter(|&m| m != 0),
        )
    } else {
        (tag == WAVE_FORMAT_IEEE_FLOAT, None)
    };
    if !float || bits != 32 {
        return Err("WAV samples that are not 32-bit float".into());
    }
    if channels == 0 || rate == 0 {
        return Err("a WAV stream of no channels or no rate".into());
    }
    Ok(Stream {
        rate,
        channels,
        mask,
    })
}

/// One decode handed to every analyzer of the kinds asked for.
pub struct Pass {
    kinds: Vec<Kind>,
    header: Header,
    analyzers: Vec<Box<dyn Analyzer>>,
    /// Bytes of a frame not yet whole.
    carry: Vec<u8>,
    frames: Vec<f32>,
    /// Why the header did not read, once it did not.
    broken: Option<String>,
    /// Frames read, and samples among them that were no number.
    counted: u64,
    unfinite: u64,
    /// Whether each whole second read holds sound, and the power and
    /// frames of the second being read.
    sound: Vec<bool>,
    second: (f64, u32),
}

impl std::fmt::Debug for Pass {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pass")
            .field("kinds", &self.kinds)
            .finish_non_exhaustive()
    }
}

impl Pass {
    #[must_use]
    pub fn new(kinds: Vec<Kind>) -> Self {
        Self {
            kinds,
            header: Header::default(),
            analyzers: Vec::new(),
            carry: Vec::new(),
            frames: Vec::new(),
            broken: None,
            counted: 0,
            unfinite: 0,
            sound: Vec::new(),
            second: (0.0, 0),
        }
    }

    /// Whether there is anything to analyze.
    #[must_use]
    pub fn wants(&self) -> bool {
        !self.kinds.is_empty()
    }

    /// Bytes of the stream, in pieces of any size.
    pub fn take(&mut self, bytes: &[u8]) {
        if self.broken.is_some() {
            return;
        }
        let Some(stream) = self.header.stream else {
            self.header.bytes.extend_from_slice(bytes);
            match parse_header(&self.header.bytes) {
                Ok(None) => {}
                Ok(Some((stream, body))) => {
                    self.header.stream = Some(stream);
                    self.analyzers = self
                        .kinds
                        .iter()
                        .filter_map(|&k| start(k, &stream))
                        .collect();
                    let rest = self.header.bytes.split_off(body);
                    self.take(&rest);
                }
                Err(why) => {
                    self.header.bytes = Vec::new();
                    self.broken = Some(why);
                }
            }
            return;
        };
        let frame = usize::from(stream.channels) * 4;
        self.carry.extend_from_slice(bytes);
        let whole = self.carry.len() / frame * frame;
        self.counted += (whole / frame) as u64;
        self.frames.clear();
        let mut unfinite = 0;
        self.frames
            .extend(self.carry[..whole].as_chunks::<4>().0.iter().map(|b| {
                let s = f32::from_le_bytes(*b);
                unfinite += u64::from(!s.is_finite());
                clean(s)
            }));
        self.unfinite += unfinite;
        self.carry.drain(..whole);
        for frame in self.frames.chunks_exact(usize::from(stream.channels)) {
            let power: f64 = frame.iter().map(|s| f64::from(*s).powi(2)).sum();
            self.second.0 += power / f64::from(stream.channels);
            self.second.1 += 1;
            if self.second.1 == stream.rate {
                self.sound.push(sounds(self.second));
                self.second = (0.0, 0);
            }
        }
        for a in &mut self.analyzers {
            a.take(&self.frames);
        }
    }

    /// Whether each second of the stream read holds sound: louder than
    /// [`crate::quality::SILENT_RMS`], the last second as far as it ran.
    #[must_use]
    pub fn sounding(&self) -> Vec<bool> {
        let mut sound = self.sound.clone();
        if self.second.1 > 0 {
            sound.push(sounds(self.second));
        }
        sound
    }

    /// Why no sample of the stream was read, where none was: its header
    /// was broken, or the stream ended before it did.
    #[must_use]
    pub fn unread(&self) -> Option<String> {
        if self.header.stream.is_some() {
            return None;
        }
        Some(
            (self.broken.clone())
                .unwrap_or_else(|| "the stream ended before its WAV header did".into()),
        )
    }

    /// The stream begins again, as when its run is retried alone.
    pub fn again(&mut self) {
        *self = Self::new(std::mem::take(&mut self.kinds));
    }

    /// What was found, with what `found` says of the stream beside its
    /// samples. Every kind asked for records its method, with no value
    /// where the stream did not read or held nothing to measure.
    #[must_use]
    pub fn finish(self, found: &integrity::Found) -> Analysis {
        let mut analysis = Analysis::default();
        for a in self.analyzers {
            a.finish(&mut analysis);
        }
        for kind in self.kinds {
            let method = kind.method().to_string();
            match kind {
                Kind::Loudness => {
                    analysis.loudness.get_or_insert(Measured {
                        method,
                        value: None,
                    });
                }
                Kind::Dynamics => {
                    analysis.dynamics.get_or_insert(Measured {
                        method,
                        value: None,
                    });
                }
                Kind::Integrity => {
                    let rate = self.header.stream.map(|s| s.rate);
                    let value = integrity::measure(rate, self.counted, self.unfinite, found);
                    analysis.integrity = Some(Measured { method, value });
                }
            }
        }
        analysis
    }
}

/// Whether a second's summed power over its frames is sound.
fn sounds((power, frames): (f64, u32)) -> bool {
    (power / f64::from(frames.max(1))).sqrt() >= crate::quality::SILENT_RMS
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{sine, wav};

    fn none() -> integrity::Found {
        integrity::Found::default()
    }

    #[test]
    fn a_header_is_read_whatever_chunks_come_before_the_samples() {
        let samples = sine(48_000, 1, 1000.0, 0.5, 0.5);
        let mut bytes = wav(48_000, 1, None, &samples);
        let list = b"LIST\x05\x00\x00\x00abcde\x00";
        bytes.splice(36..36, list.iter().copied());
        let (stream, body) = parse_header(&bytes).unwrap().unwrap();
        assert_eq!(
            stream,
            Stream {
                rate: 48_000,
                channels: 1,
                mask: None
            }
        );
        assert_eq!(bytes.len() - body, samples.len() * 4);
        assert_eq!(parse_header(&bytes[..30]), Ok(None));
        assert!(parse_header(b"RIFF\0\0\0\0AVI LIST").is_err());
    }

    /// `samples` at 8 kHz after a LIST chunk of `tags` bytes stating
    /// `size`, as ffmpeg writes a header of tags to a pipe.
    fn tagged(size: u32, tags: usize, samples: &[f32]) -> Vec<u8> {
        let mut bytes = wav(8000, 1, None, samples);
        let mut list = b"LIST".to_vec();
        list.extend(size.to_le_bytes());
        list.extend(std::iter::repeat_n(b'x', tags));
        bytes.splice(36..36, list);
        bytes
    }

    #[test]
    fn a_header_is_read_no_further_than_its_bound() {
        let samples = sine(8000, 1, 1000.0, 0.5, 10.0);
        let sized = tagged(40_000, 40_000, &samples);
        let unstated = tagged(u32::MAX, 40_000, &samples);
        assert!(parse_header(&sized).unwrap().is_some());
        assert!(parse_header(&unstated).is_err(), "tags of no stated size");
        let mut past = tagged(200_000, 200_000, &samples);
        past.truncate(100_000);
        assert!(parse_header(&past).is_err(), "a chunk past the bound");
        let read = |bytes: &[u8]| {
            let mut p = Pass::new(vec![Kind::Integrity, Kind::Loudness]);
            for piece in bytes.chunks(65_536) {
                p.take(piece);
            }
            let held = p.header.bytes.len();
            (held, p.unread(), p.finish(&none()))
        };
        let (_, why, whole) = read(&sized);
        assert_eq!(why, None);
        assert!((whole.integrity().unwrap().decoded - 10.0).abs() < 1e-9);
        assert!(whole.loudness().is_some());
        let (held, why, unread) = read(&unstated);
        assert!(held < 2 * 65_536, "{held} bytes held as header");
        assert!(why.unwrap().contains("4294967295 bytes"));
        assert!(unread.integrity().is_none() && unread.loudness().is_none());
        let (_, why, _) = read(&sized[..30]);
        assert!(why.unwrap().contains("ended before its WAV header"));
    }

    #[test]
    fn what_an_earlier_version_found_stands_from_the_first_that_measured_alike() {
        let all = [Kind::Integrity, Kind::Loudness, Kind::Dynamics];
        let read = {
            let mut p = Pass::new(all.to_vec());
            p.take(&wav(8000, 1, None, &sine(8000, 1, 1000.0, 0.5, 3.0)));
            p.finish(&none())
        };
        assert!(read.integrity().is_some() && read.loudness().is_some());
        assert!(read.dynamics().is_some());
        let by = |integrity: &str, loudness: &str, dynamics: &str| {
            let mut a = read.clone();
            a.integrity.as_mut().unwrap().method = integrity.into();
            a.loudness.as_mut().unwrap().method = loudness.into();
            a.dynamics.as_mut().unwrap().method = dynamics.into();
            a
        };
        let earlier = by("integrity/8", "loudness/1", "dynamics/1");
        assert_eq!(earlier.stale(&all), [] as [Kind; 0]);
        assert_eq!(earlier.integrity(), read.integrity());
        assert_eq!(earlier.loudness(), read.loudness());
        assert_eq!(earlier.dynamics(), read.dynamics());
        let streaminfo = by(integrity::BEFORE_STREAMINFO, "loudness/1", "dynamics/1");
        assert_eq!(streaminfo.stale(&all), [] as [Kind; 0]);
        assert_eq!(streaminfo.integrity(), read.integrity());
        // integrity/7 measured otherwise; a later version, or another
        // method's, says nothing of today's.
        let other = by("integrity/7", "loudness/3", "peaks/1");
        assert_eq!(other.stale(&all), all);
        assert!(other.integrity().is_none() && other.loudness().is_none());
        assert!(other.dynamics().is_none());
    }

    /// A measure by `method` that found nothing.
    fn nothing<T>(method: &str) -> Measured<T> {
        Measured {
            method: method.into(),
            value: None,
        }
    }

    #[test]
    fn nothing_found_before_the_stream_held_no_tags_is_measured_again_once() {
        let all = [Kind::Integrity, Kind::Loudness, Kind::Dynamics];
        // As release 0.11.2 and the versions after it recorded a stream
        // its tags hid, and as one before integrity was measured did.
        for integrity in ["integrity/6", "integrity/7", "integrity/8"] {
            let unread = Analysis {
                loudness: Some(nothing("loudness/1")),
                integrity: Some(nothing(integrity)),
                dynamics: Some(nothing("dynamics/1")),
            };
            assert_eq!(unread.stale(&all), all, "{integrity}");
        }
        let unmeasured = Analysis {
            loudness: Some(nothing("loudness/1")),
            ..Analysis::default()
        };
        assert_eq!(unmeasured.stale(&all), all);
        assert_eq!(
            unmeasured.stale(&[Kind::Loudness]),
            [Kind::Loudness],
            "a mix, which holds its loudness alone"
        );
        let today = Analysis {
            loudness: Some(nothing(loudness::METHOD)),
            integrity: Some(nothing(integrity::METHOD)),
            dynamics: Some(nothing(dynamics::METHOD)),
        };
        assert_eq!(today.stale(&all), [] as [Kind; 0], "measured again once");
    }

    #[test]
    fn each_second_is_told_sounding_or_silent() {
        let mut samples = vec![0.0; 2 * 8000];
        samples.extend(sine(8000, 1, 440.0, 0.25, 1.5));
        let bytes = wav(8000, 1, None, &samples);
        let mut p = Pass::new(vec![Kind::Integrity]);
        for piece in bytes.chunks(777) {
            p.take(piece);
        }
        assert_eq!(p.sounding(), [false, false, true, true]);
    }

    #[test]
    fn the_same_stream_analyzes_alike_however_it_is_cut() {
        let samples = sine(44_100, 2, 997.0, 0.25, 3.0);
        let bytes = wav(44_100, 2, Some(0x3), &samples);
        let whole = {
            let mut p = Pass::new(vec![Kind::Loudness]);
            p.take(&bytes);
            p.finish(&none())
        };
        for piece in [1, 7, 4093] {
            let mut p = Pass::new(vec![Kind::Loudness]);
            for chunk in bytes.chunks(piece) {
                p.take(chunk);
            }
            assert_eq!(p.finish(&none()), whole, "pieces of {piece}");
        }
        assert!(whole.loudness().is_some());
    }

    #[test]
    fn a_stream_begun_again_forgets_what_came_before() {
        let samples = sine(48_000, 1, 1000.0, 0.5, 1.0);
        let bytes = wav(48_000, 1, None, &samples);
        let mut p = Pass::new(vec![Kind::Loudness]);
        p.take(&bytes[..bytes.len() / 2]);
        p.again();
        p.take(&bytes);
        let mut q = Pass::new(vec![Kind::Loudness]);
        q.take(&bytes);
        assert_eq!(p.finish(&none()), q.finish(&none()));
    }

    #[test]
    fn a_kind_asked_for_records_its_method_though_nothing_read() {
        let mut p = Pass::new(vec![Kind::Loudness]);
        p.take(b"not audio at all");
        let a = p.finish(&none());
        assert_eq!(
            a.loudness.as_ref().map(|m| m.method.as_str()),
            Some(loudness::METHOD)
        );
        assert!(a.loudness().is_none());
        assert_eq!(a.stale(&[Kind::Loudness]), [] as [Kind; 0]);
        assert_eq!(
            Analysis::default().stale(&[Kind::Loudness]),
            [Kind::Loudness]
        );
        assert!(Pass::new(Vec::new()).finish(&none()).loudness.is_none());
    }

    #[test]
    fn the_pass_counts_the_frames_decoded_and_the_samples_no_number() {
        let mut samples = sine(8000, 2, 440.0, 0.5, 3.0);
        samples[10] = f32::NAN;
        samples[11] = f32::INFINITY;
        let bytes = wav(8000, 2, None, &samples);
        let measure = |cut: usize| {
            let mut p = Pass::new(vec![Kind::Integrity]);
            p.take(&bytes[..bytes.len() / 3]);
            p.again();
            for chunk in bytes.chunks(cut) {
                p.take(chunk);
            }
            *p.finish(&none()).integrity().unwrap()
        };
        let whole = measure(bytes.len());
        assert!((whole.decoded - 3.0).abs() < 1e-9, "{whole:?}");
        assert_eq!(whole.unfinite, 2);
        assert_eq!(whole.span, None, "no packets listed");
        assert_eq!(measure(7), whole, "however it is cut");
        let found = integrity::Found {
            said: Some(3.0),
            guessed: false,
            exact: false,
            timeline: Some(integrity::Timeline {
                start: 0.0,
                end: 3.0,
                holes: 0.0,
            }),
        };
        let mut p = Pass::new(vec![Kind::Integrity, Kind::Loudness]);
        p.take(&bytes);
        let a = p.finish(&found);
        assert_eq!(a.integrity().unwrap().span, Some((0.0, 3.0)));
        assert_eq!(a.integrity().unwrap().damage(), None);
        assert!(a.loudness().is_some(), "every analyzer saw finite samples");
    }

    #[test]
    fn a_sample_past_the_loudest_is_that_loud_and_counts_as_a_number() {
        let mut samples = sine(8000, 1, 440.0, 0.5, 2.0);
        samples[100] = 1e10;
        samples[200] = -3e38;
        let mut p = Pass::new(vec![Kind::Integrity, Kind::Loudness]);
        p.take(&wav(8000, 1, None, &samples));
        let a = p.finish(&none());
        assert_eq!(a.integrity().unwrap().unfinite, 0);
        let peak = a.loudness().unwrap().sample_peak;
        assert_eq!(peak.to_bits(), f64::from(LOUDEST).to_bits(), "{peak}");
    }

    #[test]
    fn a_loudness_of_the_method_before_holds_unless_a_sample_passed_the_loudest() {
        let measured = |peak: f64| {
            Some(Measured {
                method: loudness::BEFORE_LOUDEST.into(),
                value: Some(loudness::Measure {
                    momentary: loudness::Histogram::default(),
                    short_term: loudness::Histogram::default(),
                    true_peak: peak,
                    sample_peak: peak,
                    opus_gain: 0,
                }),
            })
        };
        let held = Analysis {
            loudness: measured(0.9),
            ..Analysis::default()
        };
        assert!(held.loudness().is_some());
        assert_eq!(held.stale(&[Kind::Loudness]), [] as [Kind; 0]);
        let past = Analysis {
            loudness: measured(1e10),
            ..Analysis::default()
        };
        assert!(past.loudness().is_none());
        assert_eq!(past.stale(&[Kind::Loudness]), [Kind::Loudness]);
    }

    #[test]
    fn integrity_is_always_wanted_caught_up_once_and_never_of_a_mix() {
        let off = crate::loudness::Loudness {
            mode: crate::loudness::LoudnessMode::Off,
            ..crate::loudness::Loudness::default()
        };
        assert_eq!(wanted(&off, true), [Kind::Integrity]);
        let on = crate::loudness::Loudness::default();
        assert_eq!(wanted(&on, false), [Kind::Integrity, Kind::Loudness]);
        assert!(wanted(&on, true).contains(&Kind::Dynamics));
        let old = Analysis {
            loudness: Some(Measured {
                method: loudness::METHOD.into(),
                value: None,
            }),
            integrity: None,
            dynamics: None,
        };
        assert_eq!(
            old.stale(&[Kind::Integrity, Kind::Loudness, Kind::Dynamics]),
            [Kind::Integrity, Kind::Dynamics]
        );
        let mut p = Pass::new(vec![Kind::Integrity]);
        p.take(b"not audio at all");
        let unread = p.finish(&none());
        assert_eq!(unread.stale(&[Kind::Integrity]), [] as [Kind; 0]);
        assert!(unread.integrity().is_none());
        assert!(!Kind::Integrity.mixed() && Kind::Loudness.mixed() && !Kind::Dynamics.mixed());
    }
}
