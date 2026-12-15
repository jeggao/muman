//! Whether a source's audio is all there: a [`crate::analysis`] kind,
//! measured in the decode every source has, from three lengths no header
//! can fake together, and a fourth from outside the file.
//!
//! - **Said:** the audio stream's own length, [`crate::probe::Audio::duration`];
//!   a FLAC stream's, what its STREAMINFO states where that is more, in
//!   whatever container: a download yt-dlp remuxed into Matroska states
//!   no more than its packets run to anywhere else.
//!   Never the file's, which counts every stream: a `WebVTT` subtitle
//!   running a second or two past the audio would make every such video
//!   look cut off. Never a length ffmpeg guessed from the bitrate either,
//!   for a file not known to state one ([`crate::probe::Probed::guessed`]): a
//!   whole VBR MP3 with no Xing header, its first frames quieter than the
//!   rest, said 62 s for 40 s. Guessed from the bytes there are, such a
//!   length never shows a cut, and only makes one up, so the file is
//!   judged by its span and its decode alone.
//! - **Span:** from where the stream's first packet starts to where its
//!   last ends ([`Timeline`]), as the packets list them without decoding.
//!   Not the sum of the packets' durations: Matroska leaves some packets'
//!   durations out, so healthy files sum about 2 s short, and corrupt
//!   packets can sum to more than the file runs. A duration no packet can
//!   last, wrapped around from a negative one ([`WRAP`]) or past
//!   [`LONGEST_PACKET_S`], ends nothing: one such packet at the end of a
//!   whole Ogg file spanned 27 hours.
//! - **Decoded:** the frames the decoder produced, counted as the
//!   analysis pass reads them.
//! - **Stated:** the length the site gave, for what yt-dlp fetched, kept
//!   with what it served ([`crate::facts::Served`]); not measured, so a
//!   source measured before it was kept is judged by the three alone.
//!
//! Three kinds of [`Damage`] follow. **Cut:** the packets end more than
//! [`SLACK_S`] before the stream says, as a copy or a download stopped
//! short leaves a file; copied, a song would break off mid-frame, so it is
//! encoded. **Missing:** less decodes than the packets span, by more than
//! [`SLACK_S`]: holes in the timeline, as fragments a download lost leave,
//! or packets too corrupt to decode. Encoding repairs neither, so the
//! source ranks below an intact copy by what is missing, and a fetched one
//! is fetched again. **Short:** the file is whole in itself, but its
//! packets end well before the length its site stated, as ffmpeg leaves
//! a remux it is stopped in: every length the file holds was written by
//! the program that stopped, and agrees. It is fetched again as a cut
//! file is, but copies cleanly.
//!
//! Where no packet is listed, the audio ends where its decode does: a
//! FLAC whose header said 12 s and whose frames were zeroed listed no
//! packet and decoded none, and was copied as whole. It is cut off at
//! 0 s. A file that states no length and decodes nothing is short only
//! of a length its site states; else its quality, finding no sound in
//! it, is what tells of it. Either holds no audio a song can be made of
//! ([`Measure::decodes_nothing`]): encoded, the FLAC made a library file
//! of none, so a song of no other source fails, saying why.
//!
//! Measured over a library of 2,213 sources, span and decoded length
//! agree within 26 ms for 99% of them, Opus's pre-skip the most of it;
//! the two rules flagged exactly the three damaged files and nothing else,
//! where the file's length against the packets' end flagged 41, one of them
//! damaged.
//!
//! A format that states its length in samples and lists each packet's
//! duration in them is held to the sample instead ([`exact`]): FLAC,
//! WavPack and TTA, and PCM in WAVE, AIFF, Sun AU and CAF. A whole file of
//! each, as ffmpeg 6.1 writes and reads it, holds the three lengths equal.
//! [`SLACK_S`] let a FLAC of 40 s cut to 99% of its bytes pass as whole,
//! its packets ending 0.19 s short and its broken last frame not decoding,
//! so it was copied, stating audio it did not hold, and won over a whole
//! copy. A FLAC that loses only part of its last frame lists that frame
//! whole and fails to decode it: it reads as missing that frame, not cut.
//! ALAC in CAF is no such format: its packets list no duration, and its
//! length counts its last packet's padding. FLAC whose STREAMINFO states
//! its samples is held to the sample in any container
//! ([`crate::probe::Audio::exact`]): each frame states its own samples,
//! which ffmpeg lists its packet's duration by, and Matroska rounds the
//! times to the millisecond, well within [`EXACT_SLACK_S`]. A FLAC of 2.5
//! to 40 s at 8 to 96 kHz, remuxed into Matroska by ffmpeg 6.1, held its
//! three lengths within 1 ms; its first half, as a server that stopped
//! there sent it, said 6 s in its STREAMINFO and ran to 2.716 s.
//!
//! A hole reads as a cut where nothing times the packets after it. An
//! MP3's frames carry no times, so ffmpeg times each by the frames before
//! it: a megabyte zeroed in the middle of an MP3 of 300 s left no gap, its
//! packets ending at 274 s, and ffmpeg read the zeros into a packet, so
//! the bytes the packets hold do not show the hole either. ffmpeg's Ogg
//! reader stops at a long hole: it read no further past one of 30 KB,
//! where one of 15 KB left a gap, so an Opus file of 300 s with a megabyte
//! zeroed at 150 s read as cut off there, and its song, encoded from what
//! decodes, ends at the hole. Ogg's length, read from its last page, never
//! shows a file cut short, so a cut in Ogg is always such a hole. FLAC and
//! MP4 files with the same hole are found missing.

use serde::{Deserialize, Serialize};

use crate::source::SourceKey;

/// Names the measure; a measure by another is taken again, but for a
/// value [`crate::analysis::Kind::stands`] keeps.
pub const METHOD: &str = "integrity/10";

/// The first version of [`METHOD`] that measured as it does: version 9
/// measures as 8 did, from a stream written with no tags, and 10 as 9
/// did, but of FLAC held in another container ([`BEFORE_STREAMINFO`]).
pub const FOUND_SINCE: u32 = 8;

/// [`METHOD`] before a FLAC stream was held to its STREAMINFO wherever it
/// is held: of FLAC in another container, which it did not hold to the
/// sample, what it found is measured again ([`crate::facts::AudioFacts`]).
pub const BEFORE_STREAMINFO: &str = "integrity/9";

/// [`METHOD`] before the stream analyzed was written with no tags, which
/// did not hold FLAC to its STREAMINFO either.
pub const BEFORE_UNTAGGED: &str = "integrity/8";

/// Seconds the lengths may differ by before a source counts as damaged:
/// containers round lengths, and Opus skips its first few milliseconds.
/// An exact format's may differ by [`EXACT_SLACK_S`].
pub const SLACK_S: f64 = 1.0;

/// Seconds the lengths of an exact format ([`exact`]) may differ by: a
/// whole file's agree to the sample, and ffprobe gives them to the
/// microsecond.
pub const EXACT_SLACK_S: f64 = 0.01;

/// ffprobe's names of the formats that state their length in samples and
/// list each packet's, whatever codec they hold.
const EXACT: [&str; 3] = ["flac", "wv", "tta"];

/// ffprobe's names of the formats that do so for PCM alone.
const EXACT_PCM: [&str; 4] = ["wav", "aiff", "au", "caf"];

/// Seconds, and the share of the length, a source may fall short of the
/// length its site states, the more of the two: sites round to the
/// second, and a long stream's stated length is its video's.
const STATED_SLACK: (f64, f64) = (2.0, 0.01);

/// A gap between packets longer than this is a hole: five Opus packets.
const HOLE_S: f64 = 0.1;

/// Ticks past which a packet's listed duration wrapped around 32 bits: a
/// negative one, as an Ogg page whose granule ends inside its last packet
/// trims that packet, listed unsigned. A Vorbis file remuxed with
/// `-c copy` listed its last packet as 4,294,966,620 ticks, 2^32 less 676,
/// and read as lacking 97,392 s of its 207 s.
const WRAP: i64 = 1 << 32;

/// Seconds no audio packet lasts: the longest frames of any codec are a
/// FLAC block of 65,535 samples, 1.5 s at 44.1 kHz. A packet listed as
/// longer says nothing of where it ends, and counts as one listing no
/// duration.
const LONGEST_PACKET_S: f64 = 10.0;

/// What a source's audio was found to hold, in seconds.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Measure {
    /// The audio stream's own length, where it states one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<f64>,
    /// Whether the file states no length, so that the one ffprobe gave
    /// was a guess, left out of `said`, and the audio plays to where its
    /// packets end.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub guessed: bool,
    /// Whether the file states its length in samples and lists each
    /// packet's ([`crate::probe::Audio::exact`]), so that its lengths are
    /// held to the sample.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub exact: bool,
    pub decoded: f64,
    /// Where the first packet starts and the last ends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span: Option<(f64, f64)>,
    /// The gaps between packets, summed.
    #[serde(default)]
    pub holes: f64,
    /// Samples that decoded as no number, NaN or infinite, which the
    /// analyzers took for silence.
    #[serde(default)]
    pub unfinite: u64,
}

/// What a damaged source lacks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Damage {
    /// Its packets end at `ends` where its stream says `said`.
    Cut { said: f64, ends: f64 },
    /// `seconds` within its packets' span did not decode, `holes` of them
    /// gaps between packets.
    Missing { seconds: f64, holes: f64 },
    /// Whole in itself, its packets end at `ends` where its site states
    /// `stated`: a download stopped while it was written out, as ffmpeg
    /// ends a remux it is told to stop.
    Short { stated: f64, ends: f64 },
}

impl Measure {
    /// The damage the lengths show, if any: a cut first, as a file cut
    /// short may hold holes too. No more of what is missing is put down to
    /// holes than is missing: corrupt frame headers can list packets apart
    /// that decode all the same, and a FLAC of 300 s with 200 bits flipped
    /// lacked 41 s, its packets 52 s apart.
    #[must_use]
    pub fn damage(&self) -> Option<Damage> {
        let slack = if self.exact { EXACT_SLACK_S } else { SLACK_S };
        let ends = self.ends();
        if let Some(said) = self.said.filter(|said| said - ends > slack) {
            return Some(Damage::Cut { said, ends });
        }
        let (start, end) = self.span?;
        let seconds = end - start - self.decoded;
        (seconds > slack).then_some(Damage::Missing {
            seconds,
            holes: self.holes.min(seconds),
        })
    }

    /// [`Self::damage`], and a source whose site `stated` a length it
    /// falls well short of.
    #[must_use]
    pub fn damage_against(&self, stated: Option<f64>) -> Option<Damage> {
        self.damage().or_else(|| {
            let ends = self.ends();
            let stated = stated.filter(|s| s.is_finite())?;
            let slack = STATED_SLACK.0.max(stated * STATED_SLACK.1);
            (stated - ends > slack).then_some(Damage::Short { stated, ends })
        })
    }

    /// Where its audio ends: where its packets do, or, where none is
    /// listed, where its decode does.
    fn ends(&self) -> f64 {
        self.span.map_or(self.decoded, |(_, end)| end)
    }

    /// Whether no frame of its audio decodes, whatever its stream says
    /// it holds: no song is made of it.
    #[must_use]
    pub fn decodes_nothing(&self) -> bool {
        self.decoded <= 0.0
    }
}

impl Damage {
    /// What it is, said of `key`.
    #[must_use]
    pub fn describe(&self, key: &SourceKey) -> String {
        match *self {
            Self::Cut { said, ends } => {
                let (ends, said) = apart(ends, said);
                format!(
                    "{key} holds {ends} s of audio where its stream says {said} s: \
                     cut off, as a copy or a download stopped"
                )
            }
            Self::Missing { seconds, holes } if holes > SLACK_S => format!(
                "{key} lacks {} s of its audio, {holes:.0} s of it in holes between \
                 its packets, as a download that lost pieces leaves",
                apart(seconds, 0.0).0
            ),
            Self::Missing { seconds, .. } => format!(
                "{key} lacks {} s of its audio, which does not decode: \
                 its packets are damaged",
                apart(seconds, 0.0).0
            ),
            Self::Short { stated, ends } => {
                let (ends, stated) = apart(ends, stated);
                format!(
                    "{key} holds {ends} s of audio where its site says {stated} s: \
                     cut short, as a download stopped while it was written out"
                )
            }
        }
    }

    /// Milliseconds of the recording it lacks: none for a cut, whose
    /// missing end comparing it with another source shows already.
    #[must_use]
    pub fn missing_ms(&self) -> i64 {
        match *self {
            Self::Cut { .. } | Self::Short { .. } => 0,
            Self::Missing { seconds, .. } => (seconds * 1000.0).round() as i64,
        }
    }

    /// Milliseconds of its audio that may be lost anywhere in it, which
    /// comparing it lets it lack ([`crate::align::align_lacking`]): what is
    /// missing, or what a cut stream says past its packets' end, since
    /// packets a demuxer skips as unreadable end the stream that much
    /// early; and [`SLACK_S`] more, as far as the lengths may be off. An
    /// MP3 file with a run of its bytes zeroed said 2.51 s past its end and
    /// had lost 2.61 s.
    #[must_use]
    pub fn lost_ms(&self) -> i64 {
        let lost = match *self {
            Self::Cut { said, ends } => said - ends,
            Self::Short { .. } => return 0,
            Self::Missing { seconds, .. } => seconds,
        };
        ((lost + SLACK_S) * 1000.0).round() as i64
    }
}

/// `a` and `b` seconds, to the fewest decimals, up to three, that tell
/// them apart.
fn apart(a: f64, b: f64) -> (String, String) {
    let shown = |digits: usize| (format!("{a:.digits$}"), format!("{b:.digits$}"));
    (0..3)
        .map(shown)
        .find(|(a, b)| a != b)
        .unwrap_or_else(|| shown(3))
}

/// Where a stream's packets lie, from a `framecrc` list of them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Timeline {
    pub start: f64,
    pub end: f64,
    pub holes: f64,
}

impl Timeline {
    /// The packets of a `framecrc` list: its time base from `#tb 0:`, then
    /// each line's presentation time and duration, the third and fourth
    /// fields. `None` for a list of no packet.
    #[must_use]
    pub fn parse(framecrc: &str) -> Option<Self> {
        let (num, den) = framecrc
            .lines()
            .find_map(|l| l.strip_prefix("#tb 0:"))?
            .trim()
            .split_once('/')?;
        let (num, den): (f64, f64) = (num.trim().parse().ok()?, den.trim().parse().ok()?);
        if den <= 0.0 {
            return None;
        }
        let seconds = |ticks: i64| ticks as f64 * num / den;
        let length = |ticks: i64| {
            let ticks = if (WRAP / 2..WRAP).contains(&ticks) {
                ticks - WRAP
            } else {
                ticks
            };
            if seconds(ticks) > LONGEST_PACKET_S {
                0
            } else {
                ticks.max(0)
            }
        };
        let mut packets: Vec<(i64, i64)> = framecrc
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .filter_map(|l| {
                let mut fields = l.split(',').skip(2).map(|f| f.trim().parse::<i64>().ok());
                Some((fields.next()??, length(fields.next()??)))
            })
            .collect();
        packets.sort_unstable();
        let start = packets.first()?.0;
        let mut end = start;
        let mut holes = 0.0;
        for (pts, duration) in packets {
            let gap = seconds(pts - end);
            if gap > HOLE_S {
                holes += gap;
            }
            end = end.max(pts + duration);
        }
        Some(Self {
            start: seconds(start),
            end: seconds(end),
            holes,
        })
    }
}

/// What the pass is told of a stream beside its samples.
#[derive(Debug, Clone, Copy, Default)]
pub struct Found {
    /// The audio stream's own length, where the file states one.
    pub said: Option<f64>,
    /// Whether ffprobe only guessed it ([`crate::probe::Probed::guessed`]).
    pub guessed: bool,
    /// Whether the stream is held to the sample
    /// ([`crate::probe::Audio::exact`]).
    pub exact: bool,
    pub timeline: Option<Timeline>,
}

/// Whether audio of `codec` in a file of `format`, as ffprobe names them,
/// is held to the sample by its format ([`Measure::exact`]); FLAC in
/// another is where its STREAMINFO states its samples
/// ([`crate::probe::read`]).
#[must_use]
pub fn exact(format: &str, codec: &str) -> bool {
    EXACT.contains(&format) || (EXACT_PCM.contains(&format) && codec.starts_with("pcm_"))
}

/// The measure of `frames` decoded at `rate`, `unfinite` samples of them
/// no number, beside what `found` says; `None` where nothing decoded to
/// read a rate from.
#[must_use]
pub fn measure(rate: Option<u32>, frames: u64, unfinite: u64, found: &Found) -> Option<Measure> {
    let rate = rate.filter(|r| *r > 0)?;
    let decoded = frames as f64 / f64::from(rate);
    Some(Measure {
        said: found.said,
        guessed: found.guessed,
        exact: found.exact,
        decoded,
        span: found.timeline.map(|t| (t.start, t.end)),
        holes: found.timeline.map_or(0.0, |t| t.holes),
        unfinite,
    })
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use super::*;

    fn list(packets: &[(i64, i64)]) -> String {
        let mut text = "#tb 0: 1/1000\n#media_type 0: audio\n".to_string();
        for (pts, duration) in packets {
            let _ = writeln!(text, "0, {pts}, {pts}, {duration}, 300, 0x00000000");
        }
        text
    }

    fn whole(seconds: i64) -> Vec<(i64, i64)> {
        (0..seconds * 50).map(|n| (n * 20 - 7, 20)).collect()
    }

    #[test]
    fn a_file_whole_in_itself_but_short_of_its_sites_length_is_cut_short() {
        let measure = Measure {
            said: Some(143.78),
            guessed: false,
            exact: false,
            decoded: 143.78,
            span: Some((0.0, 143.78)),
            holes: 0.0,
            unfinite: 0,
        };
        assert_eq!(measure.damage(), None, "every length the file holds agrees");
        assert_eq!(
            measure.damage_against(Some(198.0)),
            Some(Damage::Short {
                stated: 198.0,
                ends: 143.78
            })
        );
        assert_eq!(measure.damage_against(Some(145.0)), None, "a site rounds");
        assert_eq!(measure.damage_against(None), None);
        let stream = Measure {
            said: Some(10_750.0),
            decoded: 10_750.0,
            span: Some((0.0, 10_750.0)),
            ..measure
        };
        assert_eq!(
            stream.damage_against(Some(10_800.0)),
            None,
            "a share of a long one"
        );
    }

    #[test]
    fn a_timeline_spans_its_packets_and_sums_the_holes_between_them() {
        let t = Timeline::parse(&list(&whole(10))).unwrap();
        assert!(
            (t.start + 0.007).abs() < 1e-9 && (t.end - 9.993).abs() < 1e-9,
            "{t:?}"
        );
        assert!(t.holes.abs() < 1e-9);
        let gapped: Vec<(i64, i64)> = whole(10)
            .into_iter()
            .filter(|(pts, _)| !(3000..6500).contains(pts))
            .collect();
        let t = Timeline::parse(&list(&gapped)).unwrap();
        assert!((t.holes - 3.5).abs() < 0.03, "{t:?}");
        assert!((t.end - 9.993).abs() < 1e-9);
        // Packets listed out of order, and some with no duration.
        let t = Timeline::parse(&list(&[(40, 0), (0, 20), (20, 20)])).unwrap();
        assert_eq!((t.start, t.end, t.holes), (0.0, 0.04, 0.0));
        assert_eq!(
            Timeline::parse("0, 0, 0, 20, 1, 0x0\n"),
            None,
            "no time base"
        );
        assert_eq!(Timeline::parse("#tb 0: 1/1000\n"), None, "no packet");
    }

    #[test]
    fn a_duration_no_packet_lasts_ends_nothing() {
        // The last packet of a remuxed Ogg file, trimmed by its page's
        // granule, listed 7 ms short of 2^32 ticks.
        let mut trimmed = whole(10);
        trimmed.push((9993, WRAP - 7));
        let t = Timeline::parse(&list(&trimmed)).unwrap();
        assert!((t.end - 9.993).abs() < 1e-9, "{t:?}");
        assert_eq!(measured(Some(10.0), &trimmed, 10.0).damage(), None);
        let mut long = whole(10);
        long.push((9993, 86_400_000));
        assert!((Timeline::parse(&list(&long)).unwrap().end - 9.993).abs() < 1e-9);
        let blocks: Vec<(i64, i64)> = (0..10).map(|n| (n * 1486, 1486)).collect();
        assert!(
            (Timeline::parse(&list(&blocks)).unwrap().end - 14.86).abs() < 1e-9,
            "FLAC's longest blocks"
        );
    }

    fn measured(said: Option<f64>, packets: &[(i64, i64)], decoded: f64) -> Measure {
        let found = Found {
            said,
            guessed: false,
            exact: false,
            timeline: Timeline::parse(&list(packets)),
        };
        let frames = (decoded * 48_000.0).round() as u64;
        measure(Some(48_000), frames, 0, &found).unwrap()
    }

    #[test]
    fn damage_is_judged_by_the_stream_its_packets_and_what_decodes() {
        // A subtitle runs past the audio: the file says longer, the audio
        // stream does not, and nothing is damaged.
        assert_eq!(measured(Some(10.0), &whole(10), 9.98).damage(), None);
        assert_eq!(measured(None, &whole(10), 9.98).damage(), None);
        // Packets ending well before the stream says: cut off.
        assert!(matches!(
            measured(Some(358.5), &whole(90), 89.97).damage(),
            Some(Damage::Cut { ends, .. }) if (ends - 89.993).abs() < 1e-9
        ));
        // Holes in the timeline.
        let gapped: Vec<(i64, i64)> = whole(10)
            .into_iter()
            .filter(|(pts, _)| !(3000..6500).contains(pts))
            .collect();
        let Some(Damage::Missing { seconds, holes }) = measured(Some(10.0), &gapped, 6.5).damage()
        else {
            panic!("holes are missing audio");
        };
        assert!((seconds - 3.49).abs() < 0.03 && (holes - 3.5).abs() < 0.03);
        // Every packet there, but less decodes: corrupt packets.
        assert!(matches!(
            measured(Some(10.0), &whole(10), 7.0).damage(),
            Some(Damage::Missing { holes, .. }) if holes == 0.0
        ));
        assert_eq!(measured(Some(10.0), &whole(10), 10.4).damage(), None);
    }

    #[test]
    fn audio_that_lists_no_packet_ends_where_its_decode_does() {
        // A FLAC whose header says 12 s and whose frames were zeroed:
        // ffmpeg lists no packet of it and decodes nothing.
        let zeroed = Measure {
            said: Some(12.0),
            guessed: false,
            exact: true,
            decoded: 0.0,
            span: None,
            holes: 0.0,
            unfinite: 0,
        };
        assert_eq!(
            zeroed.damage(),
            Some(Damage::Cut {
                said: 12.0,
                ends: 0.0
            })
        );
        let lossy = Measure {
            exact: false,
            decoded: 11.5,
            ..zeroed
        };
        assert_eq!(lossy.damage(), None, "within a second of its stream");
        let unsaid = Measure {
            said: None,
            guessed: true,
            ..zeroed
        };
        assert_eq!(unsaid.damage(), None, "no length to be cut short of");
        assert_eq!(
            unsaid.damage_against(Some(12.0)),
            Some(Damage::Short {
                stated: 12.0,
                ends: 0.0
            })
        );
    }

    #[test]
    fn a_format_exact_to_the_sample_is_held_to_the_sample() {
        let key = SourceKey::youtube("vid00000001");
        let cut = Measure {
            said: Some(40.0),
            guessed: false,
            exact: true,
            decoded: 39.706,
            span: Some((0.0, 39.807)),
            holes: 0.0,
            unfinite: 0,
        };
        let damage = cut.damage().unwrap();
        assert!(
            damage
                .describe(&key)
                .contains("holds 39.8 s of audio where its stream says 40.0 s: cut off"),
            "{damage:?}"
        );
        assert_eq!(
            Measure {
                exact: false,
                ..cut
            }
            .damage(),
            None,
            "a container that rounds"
        );
        let last_frame_broken = Measure {
            span: Some((0.0, 40.0)),
            decoded: 39.912,
            ..cut
        };
        let damage = last_frame_broken.damage().unwrap();
        assert!(
            damage.describe(&key).contains("lacks 0.1 s of its audio"),
            "{damage:?}"
        );
        let whole = Measure {
            span: Some((0.0, 40.0)),
            decoded: 40.0,
            ..cut
        };
        assert_eq!(whole.damage(), None);

        for (format, codec) in [("flac", "flac"), ("wav", "pcm_s24le"), ("wv", "wavpack")] {
            assert!(exact(format, codec), "{format}");
        }
        for (format, codec) in [
            ("caf", "alac"),
            ("wav", "mp3"),
            ("matroska,webm", "flac"),
            ("ogg", "flac"),
        ] {
            assert!(!exact(format, codec), "{codec} in {format}");
        }
    }

    #[test]
    fn no_more_of_what_is_missing_lies_in_holes_than_is_missing() {
        let measure = Measure {
            said: Some(300.0),
            guessed: false,
            exact: false,
            decoded: 259.0,
            span: Some((0.0, 300.0)),
            holes: 52.0,
            unfinite: 0,
        };
        let damage = measure.damage().unwrap();
        assert_eq!(
            damage,
            Damage::Missing {
                seconds: 41.0,
                holes: 41.0
            }
        );
        let key = SourceKey::youtube("vid00000001");
        assert!(
            damage
                .describe(&key)
                .contains("lacks 41 s of its audio, 41 s of it in holes")
        );
    }

    #[test]
    fn damage_is_said_by_its_kind_and_counted_only_when_missing() {
        let key = SourceKey::youtube("vid00000001");
        let cut = Damage::Cut {
            said: 359.0,
            ends: 90.0,
        };
        assert!(cut.describe(&key).contains("cut off"));
        assert_eq!(cut.missing_ms(), 0);
        let holes = Damage::Missing {
            seconds: 10.6,
            holes: 10.7,
        };
        assert!(
            holes.describe(&key).contains("holes"),
            "{}",
            holes.describe(&key)
        );
        assert_eq!(holes.missing_ms(), 10_600);
        assert_eq!((cut.lost_ms(), holes.lost_ms()), (270_000, 11_600));
        let short = Damage::Short {
            stated: 200.0,
            ends: 150.0,
        };
        assert_eq!(
            short.lost_ms(),
            0,
            "it lacks its end, which comparing finds"
        );
        let corrupt = Damage::Missing {
            seconds: 56.0,
            holes: 0.0,
        };
        assert!(corrupt.describe(&key).contains("does not decode"));
        assert_eq!(measure(None, 100, 0, &Found::default()), None);
    }

    /// What the pass measures of audio holding samples that are no number,
    /// beside packets whole, gapped, out of order, listed with durations
    /// no packet lasts, or none, and a length stated or guessed, of a
    /// format held to the sample or not, with [`METHOD`]. Version 5
    /// measures as 4 did, the method it names aside, from probes that take
    /// the length of every format not known to state one for guessed,
    /// which 4 took for stated unless it was known not to. Version 6
    /// measures as 5 did, from probes that take the length a WAVE, CAF or
    /// ASF header states where ffmpeg estimated one. Version 7 measures as
    /// 6 did, from probes that take the length of an MP3 running more than
    /// a 16th past the bytes its Xing or Info tag states for guessed, as
    /// ffmpeg's is. Version 8 records whether a format is held to the
    /// sample. Version 9 measures as 8 did, from a stream written with no
    /// tags, and from probes that read a WAVE or CAF header by its first
    /// `fmt` or `desc` chunk alone, as ffmpeg does, and a CAF stating more
    /// frames than 64 bits hold as stating none. Version 10 measures as 9
    /// did, from probes that hold a FLAC stream to its STREAMINFO in any
    /// container.
    const WRITTEN: (&str, &str) = (
        "integrity/10",
        "da715b5f7bcc731067cce6256bb9d7b58da70062e4bdc6e0ebed6ac0be4c5790",
    );

    #[test]
    fn the_method_rises_with_what_it_makes() {
        use crate::analysis::{Kind, Pass};

        let mut samples = crate::testing::sine(8000, 2, 440.0, 0.5, 3.0);
        samples[100] = f32::NAN;
        samples[2001] = f32::INFINITY;
        let wav = crate::testing::wav(8000, 2, None, &samples);
        let gapped: Vec<(i64, i64)> = whole(3)
            .into_iter()
            .filter(|(pts, _)| !(1000..1150).contains(pts) && !(2000..2080).contains(pts))
            .collect();
        let mut trimmed = whole(3);
        trimmed.push((2993, WRAP - 7));
        trimmed.push((3013, 86_400_000));
        let packets = [
            Some(whole(3)),
            Some(gapped),
            Some(vec![(60, 0), (0, 20), (20, 20), (500, 20)]),
            None,
            Some(trimmed),
            Some(whole(3)),
        ];
        let mut digest = crate::testing::Digest::default();
        let saids = [Some(3.5), None, Some(2.0), Some(3.0), Some(3.0), Some(3.5)];
        for (n, (said, packets)) in saids.into_iter().zip(packets).enumerate() {
            let found = Found {
                said,
                guessed: said.is_none(),
                exact: n == 5,
                timeline: packets.and_then(|p| Timeline::parse(&list(&p))),
            };
            let mut pass = Pass::new(vec![Kind::Integrity]);
            pass.take(&wav);
            digest.debug(&pass.finish(&found).integrity);
        }
        crate::testing::check(WRITTEN, METHOD, &digest.hex());
    }
}
