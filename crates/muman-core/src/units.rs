//! Quantities written with a unit, in `songs.toml` and on the command
//! line: sizes, bitrates, lengths of time, frequencies, shares and
//! levels in decibels. Each
//! kind is read by one type here, so every setting of a kind takes the
//! same spellings, and is converted by `uom`, which names every unit of
//! its kind by abbreviation, singular and plural: `"2 gibibytes"`,
//! `"14 days"`, `"1.5 kHz"`.
//!
//! | Kind | Written as | A bare number |
//! |---|---|---|
//! | [`Size`] | `"32 GiB"`, `"700 MB"`, `"1.5G"` | Bytes |
//! | [`Bitrate`] | `"160 kb/s"`, `"160 kbps"`, `"160k"` | Refused |
//! | [`Time`] | `"14 days"`, `"2 s"`, `"500 ms"`, `"-120 ms"` | Refused |
//! | [`Frequency`] | `"500 Hz"`, `"1.5 kHz"` | Hertz |
//! | [`Share`] | `"1 %"`, `"0.1 %"` | A fraction: 0.01 is 1 % |
//! | [`Loudness`] | `"-18 LUFS"`, `"-23 LKFS"` | Refused |
//! | [`Level`] | `"-1 dB"`, `"-1 dBTP"`, `"-0.5 dBFS"` | Refused |
//!
//! Decibels are logarithmic, which `uom` does not model, so a loudness
//! and a level are read here alone and kept in hundredths: whole numbers
//! a plan can compare exactly.
//!
//! `uom` reads a number, one space and a unit exactly as it spells it.
//! A unit's name spelled out is read here in any case, `"2 Gibibytes"`
//! as `"2 gibibytes"`; an abbreviation only as `uom` cases it, which
//! tells `Ms`, megaseconds, from `ms`, milliseconds, by case alone.
//! What muman read before it came stays readable on top: no space, any
//! case, `K`, `M`, `G` and `T` alone as binary sizes (`KiB`) where `uom`
//! has no such unit, `kbps`, `k` for kilobits a second, as ffmpeg writes
//! them, and weeks.
//!
//! A size is bytes in every spelling. `uom` reads `b`, `kb`, `Mb` and
//! `Kib` as bits, so a size takes `uom`'s spelling only when it names
//! bytes; any other is read as the byte unit it spells in another case,
//! `240Mb` as 240 MB and `2b` as 2 B, or refused, as `"2 petabits"` is.
//!
//! A bitrate and a time have no bare number: the settings they replaced
//! counted in their own units, days for one and milliseconds for another,
//! so `recheck = 30` or `opus_bitrate = 160` would be read wrongly.
//!
//! One rule holds each kind wherever a setting takes it: a time a setting
//! waits is 0 or more ([`Time::wait`]), as only a song's lyrics offset
//! may be negative; a quantity too large to keep is refused as out of
//! range, not as unreadable.
//!
//! A value muman writes, as when it renames an old setting, is in the
//! largest unit that holds it whole: `"2 GiB"`, `"14 days"`, `"2 s"`.

use std::fmt;
use std::time::Duration;

use serde::Deserialize;
use uom::si::f64::{Frequency as Hertz, Information, InformationRate, Ratio, Time as Seconds};
use uom::si::{frequency, information, information_rate, ratio, time};

/// A number of bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(try_from = "Written")]
pub struct Size(pub u64);

/// A bitrate, in whole kbit/s.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(try_from = "Written")]
pub struct Bitrate(pub u32);

/// A length of time, in whole milliseconds; negative for an offset back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(try_from = "Written")]
pub struct Time(pub i64);

/// A frequency, in whole hertz.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(try_from = "Written")]
pub struct Frequency(pub u32);

/// A share of a whole, as a fraction: 0.01 is 1 %.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Deserialize)]
#[serde(try_from = "Written")]
pub struct Share(pub f64);

/// A loudness against digital full scale, in hundredths of a LUFS.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(try_from = "Written")]
pub struct Loudness(pub i32);

/// A level against digital full scale, or a gain, in hundredths of a dB.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(try_from = "Written")]
pub struct Level(pub i32);

/// A value as TOML gives it: a number, or text with a unit.
#[derive(Deserialize)]
#[serde(untagged)]
enum Written {
    Whole(i64),
    Real(f64),
    Text(String),
}

/// A number and the unit after it, the space between them optional.
fn split(text: &str) -> (&str, &str) {
    let t = text.trim();
    let digits = t
        .char_indices()
        .find(|&(i, c)| !(c.is_ascii_digit() || c == '.' || (i == 0 && matches!(c, '-' | '+'))))
        .map_or(t.len(), |(i, _)| i);
    let (number, unit) = t.split_at(digits);
    (number, unit.trim())
}

/// `text` read as a quantity of `Q`: as `uom` spells its units, if
/// `takes` that spelling; else by one of `names`, each unit's singular
/// and plural, in any case; else by one of `aliases`, matched in any
/// case, which names a unit `uom` knows and how many of it one of the
/// alias makes. Only a name is matched in any case, as `uom` tells `Ms`
/// from `ms` and `Mb` from `MB` by their case alone.
fn quantity<Q: std::str::FromStr + std::ops::Mul<f64, Output = Q>>(
    text: &str,
    takes: impl Fn(&str) -> bool,
    names: impl IntoIterator<Item = [&'static str; 2]>,
    aliases: &[(&str, &str, f64)],
) -> Option<Q> {
    let (number, unit) = split(text);
    if number.is_empty() {
        return None;
    }
    let lower = unit.to_lowercase();
    let by_name = (names.into_iter().flatten()).find(|n| n.to_lowercase() == lower);
    for spelled in [Some(unit), by_name].into_iter().flatten() {
        if takes(spelled)
            && let Ok(q) = format!("{number} {spelled}").parse::<Q>()
        {
            return Some(q);
        }
    }
    let &(_, to, times) = aliases.iter().find(|(from, _, _)| *from == lower)?;
    format!("{number} {to}")
        .parse::<Q>()
        .ok()
        .map(|q| q * times)
}

/// Whether `uom` spells a unit of bytes so, as `MB` or `kibibytes`, and
/// not one of bits, as `Mb`, or of anything else it measures data in.
fn names_bytes(unit: &str) -> bool {
    information::units().any(|u| {
        [u.abbreviation(), u.singular(), u.plural()].contains(&unit)
            && (u.singular().ends_with("byte") || u.singular() == "octet")
    })
}

/// The singular and plural of each unit of the `uom` kind `$kind`.
macro_rules! names {
    ($kind:ident) => {
        $kind::units().map(|u| [u.singular(), u.plural()])
    };
}

/// Every spelling `uom` gives a unit of another kind.
fn any(_: &str) -> bool {
    true
}

const SIZES: &[(&str, &str, f64)] = &[
    ("", "B", 1.0),
    ("b", "B", 1.0),
    ("k", "KiB", 1.0),
    ("kib", "KiB", 1.0),
    ("kb", "kB", 1.0),
    ("m", "MiB", 1.0),
    ("mib", "MiB", 1.0),
    ("mb", "MB", 1.0),
    ("g", "GiB", 1.0),
    ("gib", "GiB", 1.0),
    ("gb", "GB", 1.0),
    ("t", "TiB", 1.0),
    ("tib", "TiB", 1.0),
    ("tb", "TB", 1.0),
];

const BITRATES: &[(&str, &str, f64)] = &[
    ("k", "kb/s", 1.0),
    ("kbps", "kb/s", 1.0),
    ("kbit/s", "kb/s", 1.0),
    ("kb/s", "kb/s", 1.0),
    ("m", "Mb/s", 1.0),
    ("mbps", "Mb/s", 1.0),
    ("mbit/s", "Mb/s", 1.0),
    ("bps", "b/s", 1.0),
];

const TIMES: &[(&str, &str, f64)] = &[
    ("sec", "s", 1.0),
    ("secs", "s", 1.0),
    ("msec", "ms", 1.0),
    ("mins", "min", 1.0),
    ("hr", "h", 1.0),
    ("hrs", "h", 1.0),
    ("w", "d", 7.0),
    ("week", "d", 7.0),
    ("weeks", "d", 7.0),
];

const FREQUENCIES: &[(&str, &str, f64)] =
    &[("", "Hz", 1.0), ("hz", "Hz", 1.0), ("khz", "kHz", 1.0)];

const SHARES: &[(&str, &str, f64)] = &[("", "", 1.0)];

/// `value` rounded into `T`'s range, if it is a finite number there.
fn whole<T: TryFrom<i128>>(value: f64) -> Option<T> {
    let rounded = value.round();
    (rounded.is_finite() && rounded.abs() < 1e30)
        .then(|| T::try_from(rounded as i128).ok())
        .flatten()
}

/// `text` read by `read`, then kept whole by `keep`: an error naming
/// `what` when it does not read, and saying it is out of range when it
/// does not keep.
fn kept<Q, T>(
    text: &str,
    read: impl FnOnce(&str) -> Option<Q>,
    keep: impl FnOnce(Q) -> Option<T>,
    what: &str,
) -> Result<T, String> {
    let q = read(text).ok_or_else(|| format!("`{text}` is not {what}"))?;
    keep(q).ok_or_else(|| format!("`{text}` is out of range for {what}"))
}

/// A size as `songs.toml` and `--max-size` take it, in bytes.
pub fn parse_size(text: &str) -> Result<u64, String> {
    kept(
        text,
        |t| quantity::<Information>(t, names_bytes, names!(information), SIZES),
        |q| whole(q.get::<information::byte>()),
        "a size, such as \"4 GiB\" or \"700 MB\"",
    )
}

impl std::str::FromStr for Size {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        parse_size(text).map(Self)
    }
}

impl std::str::FromStr for Bitrate {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        kept(
            text,
            |t| quantity::<InformationRate>(t, any, names!(information_rate), BITRATES),
            |q| whole(q.get::<information_rate::kilobit_per_second>()),
            "a bitrate, such as \"160 kb/s\"",
        )
        .map(Self)
    }
}

impl std::str::FromStr for Time {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        kept(
            text,
            |t| quantity::<Seconds>(t, any, names!(time), TIMES),
            |q| whole(q.get::<time::millisecond>()),
            "a length of time, such as \"14 days\" or \"2 s\"",
        )
        .map(Self)
    }
}

impl std::str::FromStr for Frequency {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        kept(
            text,
            |t| quantity::<Hertz>(t, any, names!(frequency), FREQUENCIES),
            |q| whole(q.get::<frequency::hertz>()),
            "a frequency, such as \"500 Hz\"",
        )
        .map(Self)
    }
}

impl std::str::FromStr for Share {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        quantity::<Ratio>(text, any, names!(ratio), SHARES)
            .map(|q| (q.get::<ratio::ratio>() * 1e12).round() / 1e12)
            .filter(|f| f.is_finite())
            .map(Self)
            .ok_or_else(|| format!("`{text}` is not a share, such as \"1 %\" or 0.01"))
    }
}

/// `text` in hundredths of decibels, if its unit is one of `units`.
fn hundredths(text: &str, units: &[&str]) -> Option<i32> {
    let (number, unit) = split(text);
    let lower = unit.to_lowercase();
    if !units.contains(&lower.as_str()) {
        return None;
    }
    whole(number.parse::<f64>().ok()? * 100.0)
}

impl std::str::FromStr for Loudness {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        hundredths(text, &["lufs", "lkfs"])
            .map(Self)
            .ok_or_else(|| format!("`{text}` is not a loudness, such as \"-18 LUFS\""))
    }
}

impl std::str::FromStr for Level {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        hundredths(text, &["db", "dbfs", "dbtp", "decibel", "decibels"])
            .map(Self)
            .ok_or_else(|| format!("`{text}` is not a level, such as \"-1 dB\""))
    }
}

/// A bare number is refused for `what`, which needs a unit like `example`.
fn needs_unit(n: impl fmt::Display, example: &str) -> String {
    format!("{n} needs a unit, as in \"{n} {example}\"")
}

impl TryFrom<Written> for Size {
    type Error = String;

    fn try_from(w: Written) -> Result<Self, String> {
        match w {
            Written::Whole(n) => u64::try_from(n)
                .map(Self)
                .map_err(|_| format!("{n} is not a size")),
            Written::Real(n) => Err(format!("{n} bytes is not a whole number")),
            Written::Text(t) => t.parse(),
        }
    }
}

impl TryFrom<Written> for Bitrate {
    type Error = String;

    fn try_from(w: Written) -> Result<Self, String> {
        match w {
            Written::Whole(n) => Err(needs_unit(n, "kb/s")),
            Written::Real(n) => Err(needs_unit(n, "kb/s")),
            Written::Text(t) => t.parse(),
        }
    }
}

impl TryFrom<Written> for Time {
    type Error = String;

    fn try_from(w: Written) -> Result<Self, String> {
        match w {
            Written::Whole(n) => Err(needs_unit(n, &format!("days\" or \"{n} s"))),
            Written::Real(n) => Err(needs_unit(n, &format!("s\" or \"{n} min"))),
            Written::Text(t) => t.parse(),
        }
    }
}

impl TryFrom<Written> for Frequency {
    type Error = String;

    fn try_from(w: Written) -> Result<Self, String> {
        match w {
            Written::Whole(n) => u32::try_from(n)
                .map(Self)
                .map_err(|_| format!("{n} Hz is not a frequency")),
            Written::Real(n) => whole(n)
                .map(Self)
                .ok_or_else(|| format!("{n} Hz is not a frequency")),
            Written::Text(t) => t.parse(),
        }
    }
}

impl TryFrom<Written> for Share {
    type Error = String;

    fn try_from(w: Written) -> Result<Self, String> {
        match w {
            Written::Whole(n) => Ok(Self(n as f64)),
            Written::Real(n) => Ok(Self(n)),
            Written::Text(t) => t.parse(),
        }
    }
}

impl TryFrom<Written> for Loudness {
    type Error = String;

    fn try_from(w: Written) -> Result<Self, String> {
        match w {
            Written::Whole(n) => Err(needs_unit(n, "LUFS")),
            Written::Real(n) => Err(needs_unit(n, "LUFS")),
            Written::Text(t) => t.parse(),
        }
    }
}

impl TryFrom<Written> for Level {
    type Error = String;

    fn try_from(w: Written) -> Result<Self, String> {
        match w {
            Written::Whole(n) => Err(needs_unit(n, "dB")),
            Written::Real(n) => Err(needs_unit(n, "dB")),
            Written::Text(t) => t.parse(),
        }
    }
}

/// Seconds in milliseconds.
#[must_use]
pub fn ms_of_seconds(seconds: f64) -> f64 {
    Seconds::new::<time::second>(seconds).get::<time::millisecond>()
}

/// Milliseconds in seconds.
#[must_use]
pub fn seconds_of_ms(ms: f64) -> f64 {
    Seconds::new::<time::millisecond>(ms).get::<time::second>()
}

/// Seconds in minutes.
#[must_use]
pub fn minutes_of_seconds(seconds: f64) -> f64 {
    Seconds::new::<time::second>(seconds).get::<time::minute>()
}

/// Hertz in kilohertz.
#[must_use]
pub fn khz_of_hz(hz: f64) -> f64 {
    Hertz::new::<frequency::hertz>(hz).get::<frequency::kilohertz>()
}

/// The bytes `seconds` of a stream at `kbps` kbit/s take.
#[must_use]
pub fn stream_bytes(kbps: f64, seconds: f64) -> f64 {
    let rate = InformationRate::new::<information_rate::kilobit_per_second>(kbps);
    let data: Information = (rate * Seconds::new::<time::second>(seconds)).into();
    data.get::<information::byte>()
}

/// Parts per million as a fraction.
#[must_use]
pub fn ratio_of_ppm(ppm: f64) -> f64 {
    Ratio::new::<ratio::part_per_million>(ppm).get::<ratio::ratio>()
}

/// A fraction in parts per million.
#[must_use]
pub fn ppm_of_ratio(fraction: f64) -> f64 {
    Ratio::new::<ratio::ratio>(fraction).get::<ratio::part_per_million>()
}

/// Readers for `#[serde(deserialize_with)]`: a setting whose value takes
/// a unit, kept as a number in the unit its field names, and a table of
/// text.
pub mod serde_as {
    use std::collections::BTreeMap;

    use serde::{Deserialize, Deserializer};

    use super::{Bitrate, Frequency, Level, Loudness, Share, Time};

    /// The one key of the table the `toml` crate hands serde for a date.
    const TOML_DATE: &str = "$__toml_private_datetime";

    /// A table of text by name. A date is refused: TOML hands it to serde
    /// as a table of one key, which a map alone would take as its entry.
    pub fn table<'de, D: Deserializer<'de>>(d: D) -> Result<BTreeMap<String, String>, D::Error> {
        let table = BTreeMap::<String, String>::deserialize(d)?;
        match table.get(TOML_DATE) {
            Some(date) => Err(serde::de::Error::custom(format!(
                "date `{date}`, expected a map"
            ))),
            None => Ok(table),
        }
    }

    pub fn kbps<'de, D: Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
        Bitrate::deserialize(d).map(|b| b.0)
    }

    pub fn kbps_opt<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u32>, D::Error> {
        Option::<Bitrate>::deserialize(d).map(|b| b.map(|b| b.0))
    }

    /// A length of time that cannot be negative, in milliseconds.
    pub fn ms<'de, D: Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
        let t = Time::deserialize(d)?;
        u32::try_from(t.0).map_err(|_| {
            serde::de::Error::custom(format!(
                "`{}` must be 0 or more, and under 49 days",
                t.exact()
            ))
        })
    }

    /// A length of time that cannot be negative.
    pub fn duration<'de, D: Deserializer<'de>>(d: D) -> Result<std::time::Duration, D::Error> {
        Time::deserialize(d)?
            .wait()
            .map_err(serde::de::Error::custom)
    }

    pub fn hz<'de, D: Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
        Frequency::deserialize(d).map(|f| f.0)
    }

    pub fn share<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
        Share::deserialize(d).map(|s| s.0)
    }

    /// A loudness, in hundredths of a LUFS.
    pub fn lufs<'de, D: Deserializer<'de>>(d: D) -> Result<i32, D::Error> {
        Loudness::deserialize(d).map(|l| l.0)
    }

    /// A level or gain, in hundredths of a dB.
    pub fn db<'de, D: Deserializer<'de>>(d: D) -> Result<i32, D::Error> {
        Level::deserialize(d).map(|l| l.0)
    }

    pub fn shares<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<f64>, D::Error> {
        Vec::<Share>::deserialize(d).map(|v| v.into_iter().map(|s| s.0).collect())
    }
}

/// `n` in the largest of `units` that holds it whole, each with how many
/// of the smallest it makes.
fn exact(n: i128, units: &[(i128, &str)]) -> String {
    let (size, name) = units
        .iter()
        .copied()
        .find(|(size, _)| n != 0 && n % size == 0)
        .unwrap_or(units[units.len() - 1]);
    format!("{} {name}", n / size)
}

impl Size {
    /// As a setting is written: `2 GiB`, `4 KiB`, `1000 B`.
    #[must_use]
    pub fn exact(self) -> String {
        let units = [
            (1 << 40, "TiB"),
            (1 << 30, "GiB"),
            (1 << 20, "MiB"),
            (1 << 10, "KiB"),
            (1, "B"),
        ];
        exact(i128::from(self.0), &units)
    }
}

impl fmt::Display for Size {
    /// In the largest binary unit that keeps it at least one, to a tenth.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let units = ["B", "KiB", "MiB", "GiB", "TiB"];
        let mut value = self.0 as f64;
        let mut unit = 0;
        while value >= 1024.0 && unit < units.len() - 1 {
            value /= 1024.0;
            unit += 1;
        }
        if unit == 0 {
            write!(f, "{} B", self.0)
        } else {
            write!(f, "{value:.1} {}", units[unit])
        }
    }
}

impl Bitrate {
    #[must_use]
    pub fn exact(self) -> String {
        format!("{} kb/s", self.0)
    }
}

impl Time {
    #[must_use]
    pub fn days(n: i64) -> Self {
        Self(n.saturating_mul(86_400_000))
    }

    /// The time as a wait, none when it is negative.
    #[must_use]
    pub fn duration(self) -> Duration {
        Duration::from_millis(u64::try_from(self.0).unwrap_or(0))
    }

    /// The time as a setting's wait, which is never negative.
    pub fn wait(self) -> Result<Duration, String> {
        if self.0 < 0 {
            return Err(format!("`{}` must be 0 or more", self.exact()));
        }
        Ok(self.duration())
    }

    /// As a setting is written: `14 days`, `2 s`, `-120 ms`.
    #[must_use]
    pub fn exact(self) -> String {
        let units = [
            (86_400_000, "days"),
            (3_600_000, "h"),
            (60_000, "min"),
            (1000, "s"),
            (1, "ms"),
        ];
        exact(i128::from(self.0), &units)
    }
}

impl Frequency {
    #[must_use]
    pub fn exact(self) -> String {
        format!("{} Hz", self.0)
    }
}

/// Hundredths as a setting writes them: `-18`, `-0.5`, `-1.25`.
fn decimal(n: i32) -> String {
    let sign = if n < 0 { "-" } else { "" };
    let (whole, part) = (n.unsigned_abs() / 100, n.unsigned_abs() % 100);
    match part {
        0 => format!("{sign}{whole}"),
        p if p % 10 == 0 => format!("{sign}{whole}.{}", p / 10),
        p => format!("{sign}{whole}.{p:02}"),
    }
}

impl Loudness {
    #[must_use]
    pub fn exact(self) -> String {
        format!("{} LUFS", decimal(self.0))
    }
}

impl Level {
    #[must_use]
    pub fn exact(self) -> String {
        format!("{} dB", decimal(self.0))
    }

    /// The number alone, as ffmpeg's filters take it: `-6.12`, `0.5`.
    #[must_use]
    pub fn decimal(self) -> String {
        decimal(self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_takes_every_unit_uom_names_and_the_old_spellings() {
        assert_eq!(parse_size("4 GiB"), Ok(4 << 30));
        assert_eq!(parse_size("4GiB"), Ok(4 << 30));
        assert_eq!(parse_size("2 gibibytes"), Ok(2 << 30));
        assert_eq!(parse_size("700 MB"), Ok(700_000_000));
        assert_eq!(parse_size("700mb"), Ok(700_000_000));
        assert_eq!(parse_size("1.5G"), Ok(3 << 29));
        assert_eq!(parse_size("4k"), Ok(4096));
        assert_eq!(parse_size("32768"), Ok(32768));
        assert_eq!(parse_size("4 G"), Ok(4 << 30));
        assert_eq!(parse_size("1.5k"), Ok(1536));
        assert!(parse_size("4 XB").is_err());
        assert!(parse_size("GB").is_err());
        assert!(parse_size("lots").is_err());
        assert!(parse_size("-1 MB").is_err());
    }

    #[test]
    fn a_size_is_bytes_however_its_unit_is_cased() {
        assert_eq!(parse_size("240Mb"), Ok(240_000_000));
        assert_eq!(parse_size("2 Gb"), Ok(2_000_000_000));
        assert_eq!(parse_size("1kb"), Ok(1000));
        assert_eq!(parse_size("1 Kib"), Ok(1024));
        assert_eq!(parse_size("3 Mib"), Ok(3 << 20));
        assert_eq!(parse_size("2b"), Ok(2));
        assert_eq!(parse_size("2 Tb"), Ok(2_000_000_000_000));
        assert_eq!(parse_size("4 octets"), Ok(4));
        for bits in ["2 Pb", "8 bits", "2 megabits", "1 nibble", "1 Sh"] {
            assert!(parse_size(bits).is_err(), "{bits}");
        }
        assert_eq!("240Mb".parse::<Size>(), Ok(Size(240_000_000)));
    }

    #[test]
    fn a_unit_spelled_out_is_read_in_any_case() {
        assert_eq!(parse_size("2 Bytes"), Ok(2));
        assert_eq!(parse_size("1 Kilobyte"), Ok(1000));
        assert_eq!(parse_size("3 MEGABYTES"), Ok(3_000_000));
        assert_eq!(parse_size("2 Gibibytes"), Ok(2 << 30));
        assert!(parse_size("2 Megabits").is_err());
        assert_eq!("14 Days".parse(), Ok(Time::days(14)));
        assert_eq!("2 Seconds".parse(), Ok(Time(2000)));
        assert_eq!("160 Kilobits per Second".parse(), Ok(Bitrate(160)));
        assert_eq!("1.5 Kilohertz".parse(), Ok(Frequency(1500)));
        assert_eq!(
            "2 Ms".parse(),
            Ok(Time(2_000_000_000)),
            "an abbreviation keeps its case"
        );
    }

    #[test]
    fn a_size_is_shown_to_a_tenth_and_written_whole() {
        assert_eq!(Size(512).to_string(), "512 B");
        assert_eq!(Size(85_181_845).to_string(), "81.2 MiB");
        assert_eq!(Size(2 << 30).exact(), "2 GiB");
        assert_eq!(Size(1000).exact(), "1000 B");
        assert_eq!(Size(0).exact(), "0 B");
    }

    #[test]
    fn a_bitrate_is_in_kilobits_a_second_however_spelled() {
        for text in [
            "160 kb/s",
            "160kbps",
            "160 kilobits per second",
            "160k",
            "0.16 Mb/s",
        ] {
            assert_eq!(text.parse(), Ok(Bitrate(160)), "{text}");
        }
        assert!(
            Bitrate::try_from(Written::Whole(160))
                .unwrap_err()
                .contains("160 kb/s")
        );
    }

    #[test]
    fn a_time_needs_its_unit_and_may_be_negative() {
        assert_eq!("14 days".parse(), Ok(Time::days(14)));
        assert_eq!("2 weeks".parse(), Ok(Time::days(14)));
        assert_eq!("2 s".parse(), Ok(Time(2000)));
        assert_eq!("2000ms".parse(), Ok(Time(2000)));
        assert_eq!("1.5 min".parse(), Ok(Time(90_000)));
        assert_eq!("-120 ms".parse(), Ok(Time(-120)));
        assert!("7".parse::<Time>().is_err());
        assert!(
            Time::try_from(Written::Whole(7))
                .unwrap_err()
                .contains("7 days")
        );
        assert_eq!(Time::days(14).exact(), "14 days");
        assert_eq!(Time(2000).exact(), "2 s");
        assert_eq!(Time(-120).exact(), "-120 ms");
        assert_eq!(Time(-5).duration(), Duration::ZERO);
        assert_eq!(Time(5).wait(), Ok(Duration::from_millis(5)));
        assert!(Time(-5).wait().unwrap_err().contains("must be 0 or more"));
    }

    #[test]
    fn a_quantity_too_large_to_keep_is_said_to_be() {
        for e in [
            "9999999999999 days".parse::<Time>().unwrap_err(),
            parse_size("99999999999 TiB").unwrap_err(),
            "9999999999999 kHz".parse::<Frequency>().unwrap_err(),
        ] {
            assert!(e.contains("out of range"), "{e}");
        }
        for e in [
            Written::Whole(1 << 40),
            Written::Real(1e12),
            Written::Real(-3.0),
        ] {
            let e = Frequency::try_from(e).unwrap_err();
            assert!(e.ends_with("Hz is not a frequency"), "{e}");
        }
        assert!(
            "soon"
                .parse::<Time>()
                .unwrap_err()
                .contains("is not a length")
        );
    }

    #[test]
    fn conversions_are_uoms() {
        assert!((ms_of_seconds(2.5) - 2500.0).abs() < 1e-9);
        assert!((seconds_of_ms(2500.0) - 2.5).abs() < 1e-12);
        assert!((minutes_of_seconds(90.0) - 1.5).abs() < 1e-12);
        assert!((khz_of_hz(19_810.0) - 19.81).abs() < 1e-12);
        assert!((stream_bytes(160.0, 60.0) - 1_200_000.0).abs() < 1e-6);
        assert!((ratio_of_ppm(1500.0) - 0.0015).abs() < 1e-15);
        assert!((ppm_of_ratio(0.0015) - 1500.0).abs() < 1e-9);
    }

    #[test]
    fn a_frequency_is_in_hertz_and_a_share_a_fraction_or_percent() {
        assert_eq!("500 Hz".parse(), Ok(Frequency(500)));
        assert_eq!("1.5 kHz".parse(), Ok(Frequency(1500)));
        assert_eq!(Frequency::try_from(Written::Whole(250)), Ok(Frequency(250)));
        assert_eq!("1 %".parse(), Ok(Share(0.01)));
        assert_eq!("0.1 %".parse(), Ok(Share(0.001)));
        assert_eq!("10%".parse(), Ok(Share(0.1)));
        assert_eq!(Share::try_from(Written::Real(0.03)), Ok(Share(0.03)));
        assert!("loud".parse::<Frequency>().is_err());
    }

    #[test]
    fn a_loudness_and_a_level_need_their_unit_and_keep_hundredths() {
        assert_eq!("-18 LUFS".parse(), Ok(Loudness(-1800)));
        assert_eq!("-23lkfs".parse(), Ok(Loudness(-2300)));
        assert_eq!("-14.5 LUFS".parse(), Ok(Loudness(-1450)));
        assert_eq!("-1 dB".parse(), Ok(Level(-100)));
        assert_eq!("-1 dBTP".parse(), Ok(Level(-100)));
        assert_eq!("-0.25dBFS".parse(), Ok(Level(-25)));
        assert_eq!("+2 dB".parse(), Ok(Level(200)));
        assert_eq!("-1 decibel".parse(), Ok(Level(-100)));
        assert_eq!("-1.5 Decibels".parse(), Ok(Level(-150)));
        assert!("-18 dB".parse::<Loudness>().is_err());
        assert!("-1 LUFS".parse::<Level>().is_err());
        assert!(
            Loudness::try_from(Written::Whole(-18))
                .unwrap_err()
                .contains("-18 LUFS")
        );
        assert!(Level::try_from(Written::Real(-1.0)).is_err());
        assert_eq!(Loudness(-1800).exact(), "-18 LUFS");
        assert_eq!(Level(-125).exact(), "-1.25 dB");
        assert_eq!(Level(-50).exact(), "-0.5 dB");
    }
}
