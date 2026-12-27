//! Whether two pictures are one design: perceptual hashes of covers.
//!
//! A cover reaches muman rescaled, recompressed, framed in a 16:9 video
//! thumbnail or cropped to a square, so its bytes say nothing; what
//! survives is its layout of light and dark. Each picture is hashed
//! twice, as image hashing libraries do:
//!
//! - **pHash**: the picture averaged down to 32×32, its two-dimensional
//!   DCT-II, and of the 8×8 lowest frequencies all but the mean, each a
//!   bit for whether it lies above their median. It survives scaling,
//!   recompression, gamma and brightness.
//! - **dHash**: the picture averaged down to 9×8, each bit whether a
//!   pixel is darker than the one to its right.
//!
//! Each bit is set only past a dead zone: a coefficient a millionth of
//! the largest above the median, a pixel a gray level darker. Without
//! it, a plain field, as behind a centred logo, and a design symmetric
//! about its middle, whose coefficients are all but zero, set their bits
//! by rounding: the 9×8 cells of a solid picture differ in their
//! thirteenth decimal, and one such cover set 16 to 32 bits otherwise at
//! another size.
//!
//! Each is taken over the picture's content, inside the bars
//! `quality::image` trims; over the centred square of that content,
//! which is the cover a thumbnail frames on a blurred background; and,
//! for a frame of another shape, over the centred square of the whole
//! frame, which is the cover wherever the bars around it were not found
//! as bars, as in facts measured before `quality/10`, which trimmed a
//! dark cover in black bars into its own art.
//! Two pictures are one design when any pair of those is:
//!
//! | pHash bits apart | dHash bits apart | Verdict |
//! |---|---|---|
//! | 6 or fewer, both dense | Any | One design |
//! | 10 or fewer | 10 or fewer | One design |
//! | 12 or fewer, both dense | Any | Unsure |
//! | 12 or fewer | 20 or fewer | Unsure |
//! | More | Any | Different |
//!
//! A pHash is dense when it sets 24 of its 63 bits or more, as a median
//! split sets 31. One of a design symmetric about its middle, as bands
//! or a checkerboard, has nearly every coefficient on the median, so the
//! dead zone leaves it a few bits or none; two such hashes are near
//! whatever their designs, and only dHash tells them apart.
//!
//! The bands were measured over 50 generated covers, each under 29
//! changes. JPEG down to quality 20, WebP, scaling from 120 to 2,000 px,
//! bars, blurred frames, gamma, brightness and noise kept 960 of 1,000
//! changed covers one design. No pair of distinct covers was judged one
//! design or unsure: none of the 1,225 pairs of originals, nor of the
//! 17,150 changed covers against other originals. Distinct dense
//! hashes were never nearer than 16 bits of pHash, and are 32 apart on
//! average. A crop of a tenth, a badge over a corner, and a dark cover
//! boxed on all four sides, as a 4:3 thumbnail boxes a square one, move
//! the hashes past the bands, as is pHash's nature.
//!
//! A picture with little contrast (a spread under 6 gray levels at
//! 32×32) hashes like every other such picture, so it is never more than
//! Unsure. Hashes are of gray pixels, so two colourings of one design are
//! one design, and a transparent field hashes as the mid-gray
//! [`quality::flatten`] lays it over.
//!
//! The DCT's cosines come from `f64::cos`, whose last bit may differ
//! between platforms; the dead zone keeps such a difference from flipping
//! a bit.

use std::sync::LazyLock;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::quality::{self, Rect};

/// Names how pictures are hashed. A look taken by another is taken again.
pub const METHOD: &str = "picture/3";

const SIDE: usize = 32;
const LOW: usize = 8;
const SAME_P: u32 = 6;
const NEAR_P: u32 = 10;
const NEAR_D: u32 = 10;
const UNSURE_P: u32 = 12;
/// The dHash bits a sparse pair may differ by and still be Unsure.
const UNSURE_D: u32 = 20;
/// The pHash bits set, of 63, that make a hash dense enough to decide by
/// itself; a median split sets 31.
const DENSE: u32 = 24;
const FLAT: f64 = 6.0;
/// How far past the median a coefficient lies to set its bit, of the
/// largest coefficient.
const TIE: f64 = 1e-6;
/// How much darker, in gray levels, a pixel is to set its bit.
const STEP: f64 = 1.0;

/// A picture's two hashes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hashes {
    pub p: u64,
    pub d: u64,
}

impl Serialize for Hashes {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        format!("{:016x}{:016x}", self.p, self.d).serialize(s)
    }
}

impl<'de> Deserialize<'de> for Hashes {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        if text.len() != 32 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(serde::de::Error::custom("not 32 hex digits"));
        }
        let half = |r: std::ops::Range<usize>| {
            u64::from_str_radix(&text[r], 16).map_err(serde::de::Error::custom)
        };
        Ok(Hashes {
            p: half(0..16)?,
            d: half(16..32)?,
        })
    }
}

/// How a picture looks, to tell it from others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Look {
    pub content: Hashes,
    /// The centred square, when the content is no square.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub square: Option<Hashes>,
    /// The centred square of the whole frame, when the frame is no square.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<Hashes>,
    /// Too little contrast to be told apart.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flat: bool,
}

/// Whether two pictures are one design.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Alike {
    Different,
    Unsure,
    Same,
}

fn centred_square(r: Rect) -> Option<Rect> {
    let side = r.width.min(r.height);
    (r.width != r.height).then(|| Rect {
        x: r.x + (r.width - side) / 2,
        y: r.y + (r.height - side) / 2,
        width: side,
        height: side,
    })
}

/// How the gray picture `pixels`, `width` × `height`, looks, its
/// content inside `content`; `None` for a picture too small to hash, or
/// a content that is not inside it.
#[must_use]
pub fn look(pixels: &[u8], width: u32, height: u32, content: Rect) -> Option<Look> {
    let inside = u64::from(content.x) + u64::from(content.width) <= u64::from(width)
        && u64::from(content.y) + u64::from(content.height) <= u64::from(height);
    let size = usize::try_from(u64::from(width) * u64::from(height)).ok()?;
    if content.width < 9 || content.height < 8 || !inside || pixels.len() < size {
        return None;
    }
    let whole = Rect {
        x: 0,
        y: 0,
        width,
        height,
    };
    let frame = centred_square(whole)
        .filter(|r| r.width >= 9 && Some(*r) != centred_square(content) && *r != content);
    let (hashed, small) = hashes(pixels, width, content);
    Some(Look {
        content: hashed,
        square: centred_square(content).map(|r| hashes(pixels, width, r).0),
        frame: frame.map(|r| hashes(pixels, width, r).0),
        flat: spread(&small) < FLAT,
    })
}

/// The hashes of `area`, and the 32×32 it was averaged to.
fn hashes(pixels: &[u8], width: u32, area: Rect) -> (Hashes, Vec<f64>) {
    let small = quality::downscale(pixels, width, area, SIDE, SIDE);
    let hashed = Hashes {
        p: phash(&small),
        d: dhash(&quality::downscale(pixels, width, area, 9, 8)),
    };
    (hashed, small)
}

/// `COSINES[u][x]`: the DCT-II basis at frequency `u` and sample `x`.
static COSINES: LazyLock<Vec<[f64; SIDE]>> = LazyLock::new(|| {
    (0..LOW)
        .map(|u| {
            let mut row = [0.0; SIDE];
            for (x, c) in row.iter_mut().enumerate() {
                let (u, x) = (real(u), real(x));
                *c = (std::f64::consts::PI * u * (2.0 * x + 1.0) / (2.0 * real(SIDE))).cos();
            }
            row
        })
        .collect()
});

fn phash(img: &[f64]) -> u64 {
    let mut coefficients = Vec::with_capacity(LOW * LOW);
    for u in 0..LOW {
        for v in 0..LOW {
            let mut sum = 0.0;
            for y in 0..SIDE {
                let row = &img[y * SIDE..(y + 1) * SIDE];
                let across: f64 = row.iter().zip(&COSINES[v]).map(|(p, c)| p * c).sum();
                sum += across * COSINES[u][y];
            }
            coefficients.push(sum);
        }
    }
    let ac = &coefficients[1..];
    let mut sorted = ac.to_vec();
    sorted.sort_by(f64::total_cmp);
    let median = sorted[sorted.len() / 2];
    let largest = ac.iter().map(|c| c.abs()).fold(0.0, f64::max);
    let tie = largest * TIE;
    ac.iter()
        .enumerate()
        .filter(|(_, c)| **c > median + tie)
        .fold(0, |bits, (i, _)| bits | 1 << i)
}

fn dhash(img: &[f64]) -> u64 {
    let mut bits = 0;
    for y in 0..8 {
        for x in 0..8 {
            if img[y * 9 + x] + STEP < img[y * 9 + x + 1] {
                bits |= 1 << (y * 8 + x);
            }
        }
    }
    bits
}

fn spread(img: &[f64]) -> f64 {
    let n = real(img.len());
    let mean = img.iter().sum::<f64>() / n;
    (img.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n).sqrt()
}

fn real(n: usize) -> f64 {
    n as f64
}

fn sides(l: &Look) -> Vec<Hashes> {
    std::iter::once(l.content)
        .chain(l.square)
        .chain(l.frame)
        .collect()
}

/// The verdict on two sides `p` and `d` bits apart, `dense` when both
/// pHashes set enough bits to decide alone.
fn verdict(p: u32, d: u32, dense: bool) -> Alike {
    if (dense && p <= SAME_P) || (p <= NEAR_P && d <= NEAR_D) {
        Alike::Same
    } else if p <= UNSURE_P && (dense || d <= UNSURE_D) {
        Alike::Unsure
    } else {
        Alike::Different
    }
}

fn judged(x: &Hashes, y: &Hashes) -> (Alike, u32, u32) {
    let (p, d) = ((x.p ^ y.p).count_ones(), (x.d ^ y.d).count_ones());
    let dense = x.p.count_ones() >= DENSE && y.p.count_ones() >= DENSE;
    (verdict(p, d, dense), p, d)
}

/// How many bits apart the nearest of two looks' hashes are, pHash
/// then dHash: the pair of their sides that is most alike.
#[must_use]
pub fn distance(a: &Look, b: &Look) -> (u32, u32) {
    most_alike(a, b).map_or((64, 64), |(_, p, d)| (p, d))
}

fn most_alike(a: &Look, b: &Look) -> Option<(Alike, u32, u32)> {
    let (ours, theirs) = (sides(a), sides(b));
    ours.iter()
        .flat_map(|x| theirs.iter().map(move |y| judged(x, y)))
        .min_by_key(|&(v, p, d)| (std::cmp::Reverse(v), p, d))
}

/// Whether `a` and `b` are one design, by the bands above, judged on
/// the pair of their sides most alike.
#[must_use]
pub fn alike(a: &Look, b: &Look) -> Alike {
    let verdict = most_alike(a, b).map_or(Alike::Different, |(v, _, _)| v);
    if a.flat || b.flat {
        verdict.min(Alike::Unsure)
    } else {
        verdict
    }
}

/// A picture format a cover is kept or written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImageFormat {
    Jpeg,
    Png,
    Webp,
}

/// Each format, in its order, with the extension of a file of it, its
/// media type and the codec ffprobe names a stream of it by.
const FORMATS: [(ImageFormat, &str, &str, &str); 3] = [
    (ImageFormat::Jpeg, "jpg", "image/jpeg", "mjpeg"),
    (ImageFormat::Png, "png", "image/png", "png"),
    (ImageFormat::Webp, "webp", "image/webp", "webp"),
];

impl ImageFormat {
    /// The extension of a file of it.
    #[must_use]
    pub fn extension(self) -> &'static str {
        FORMATS[self as usize].1
    }

    /// Its media type.
    #[must_use]
    pub fn mimetype(self) -> &'static str {
        FORMATS[self as usize].2
    }

    /// The format of the media type `mimetype`.
    #[must_use]
    pub fn of_mimetype(mimetype: &str) -> Option<Self> {
        FORMATS.iter().find(|f| f.2 == mimetype).map(|f| f.0)
    }

    /// The format a file named with `extension` is in, by any case, `jpeg`
    /// as well as `jpg`.
    #[must_use]
    pub fn of_extension(extension: &str) -> Option<Self> {
        let extension = extension.to_ascii_lowercase();
        if extension == "jpeg" {
            return Some(Self::Jpeg);
        }
        FORMATS.iter().find(|f| f.1 == extension).map(|f| f.0)
    }

    /// The format of a stream ffprobe reads with `codec`.
    #[must_use]
    pub fn of_codec(codec: &str) -> Option<Self> {
        FORMATS.iter().find(|f| f.3 == codec).map(|f| f.0)
    }
}

/// The media type of a picture by its first bytes, whatever its name or
/// its container says: JPEG, PNG, WebP, GIF or BMP; `None` for any other.
#[must_use]
pub fn sniff(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\xFF\xD8\xFF") {
        Some("image/jpeg")
    } else if bytes.starts_with(b"\x89PNG") {
        Some("image/png")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP".as_slice()) {
        Some("image/webp")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.starts_with(b"BM") && bytes.len() > 26 {
        Some("image/bmp")
    } else if bytes.starts_with(b"II*\0") || bytes.starts_with(b"MM\0*") {
        Some("image/tiff")
    } else {
        None
    }
}

/// The media type of the picture file at `path` by its first bytes.
#[must_use]
pub fn sniff_file(path: &std::path::Path) -> Option<&'static str> {
    use std::io::Read;

    let mut head = Vec::with_capacity(32);
    std::fs::File::open(path)
        .ok()?
        .take(32)
        .read_to_end(&mut head)
        .ok()?;
    sniff(&head)
}

/// The pictures a file's own tags hold, each with whether its picture
/// type says it shows no front cover, as [`typed_other`] reads one, as
/// `lofty` reads them: by their bytes, whatever media type they are
/// labelled with. ffmpeg takes a picture's codec from its label, so it
/// shows a JPEG labelled `image/png` as a PNG it cannot decode, and none
/// at all labelled `image/x-png`, `application/octet-stream`, or WebP in
/// a FLAC; `lofty` keeps each as it is. They are a FLAC's picture blocks,
/// an Ogg stream's `METADATA_BLOCK_PICTURE`s, an MP3's `APIC` frames and
/// an MP4's `covr` atom ([`mp4_covers`]); `None` for a file of another
/// format, as WavPack, whose APEv2 cover `lofty`'s tag does not read. The
/// first [`crate::probe::MOST_PICTURES`] of them.
#[must_use]
pub fn tag_pictures(path: &std::path::Path) -> Option<Vec<(Vec<u8>, bool)>> {
    use crate::probe::MOST_PICTURES;
    use lofty::file::{FileType, TaggedFileExt};
    use lofty::picture::PictureType;

    let file = crate::tags::read_tagged(path).ok()?;
    match file.file_type() {
        FileType::Mp4 => {
            let covers = mp4_covers(path).into_iter().take(MOST_PICTURES);
            return Some(covers.map(|b| (b, false)).collect());
        }
        FileType::Flac | FileType::Vorbis | FileType::Opus | FileType::Speex | FileType::Mpeg => {}
        _ => return None,
    }
    let pictures = file
        .primary_tag()
        .map_or(&[][..], lofty::tag::Tag::pictures);
    let front = pictures
        .iter()
        .any(|p| p.pic_type() == PictureType::CoverFront);
    Some(
        pictures
            .iter()
            .take(MOST_PICTURES)
            .map(|p| {
                let other = match p.pic_type() {
                    PictureType::CoverFront => false,
                    PictureType::Other => front,
                    _ => true,
                };
                (p.data().to_vec(), other)
            })
            .collect(),
    )
}

/// The pictures of an MP4's `covr` atom, as `lofty` reads them: ffprobe
/// shows none whose data type is implicit, 0, as some audiobook tools
/// write it. None for a file that is no MP4.
#[must_use]
pub fn mp4_covers(path: &std::path::Path) -> Vec<Vec<u8>> {
    use lofty::file::AudioFile;
    use lofty::mp4::{AtomData, AtomIdent};

    let options = lofty::config::ParseOptions::new().read_properties(false);
    let Ok(mut file) = std::fs::File::open(path) else {
        return Vec::new();
    };
    let Ok(mp4) = lofty::mp4::Mp4File::read_from(&mut file, options) else {
        return Vec::new();
    };
    mp4.ilst()
        .and_then(|ilst| ilst.get(&AtomIdent::Fourcc(*b"covr")))
        .map(|atom| {
            atom.data()
                .filter_map(|d| match d {
                    AtomData::Picture(p) => Some(p.data().to_vec()),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Whether a picture's `ID3v2` or FLAC picture type, as ffprobe names it
/// (`Cover (back)`, `Media (e.g. label side of CD)`), says it shows no
/// front cover; one of type `Other`, or of none, may be the cover, unless
/// the file holds one typed the front cover ([`crate::probe`]).
#[must_use]
pub fn typed_other(kind: Option<&str>) -> bool {
    kind.map(str::trim)
        .is_some_and(|k| !k.is_empty() && k != "Cover (front)" && k != "Other")
}

/// Whether a picture file's name says it shows no front cover:
/// `back.jpg`, `cd.png`, `Booklet 2.jpg`; a name saying `front` never.
#[must_use]
pub fn named_other(stem: &str) -> bool {
    const WORDS: [&str; 9] = [
        "back", "disc", "cd", "booklet", "inlay", "inside", "tray", "media", "leaflet",
    ];
    let lower = stem.to_lowercase();
    let words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).collect();
    !words.contains(&"front") && words.iter().any(|w| WORDS.contains(w))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_format_is_one_row_read_any_way() {
        for (i, (format, extension, mimetype, codec)) in FORMATS.into_iter().enumerate() {
            assert_eq!(format as usize, i);
            assert_eq!(ImageFormat::of_extension(extension), Some(format));
            assert_eq!(ImageFormat::of_mimetype(mimetype), Some(format));
            assert_eq!(ImageFormat::of_codec(codec), Some(format));
        }
        assert_eq!(ImageFormat::of_extension("JPEG"), Some(ImageFormat::Jpeg));
        assert_eq!(ImageFormat::of_mimetype("image/gif"), None);
    }

    #[test]
    fn a_tag_s_pictures_are_read_whatever_they_are_labelled() {
        use lofty::config::WriteOptions;
        use lofty::picture::{MimeType, Picture, PictureType};
        use lofty::tag::{Tag, TagExt, TagType};

        let dir = tempfile::tempdir().unwrap();
        for (name, bytes, kind) in [
            (
                "a.flac",
                crate::testing::SILENCE_FLAC,
                TagType::VorbisComments,
            ),
            (
                "a.ogg",
                crate::testing::SILENCE_VORBIS,
                TagType::VorbisComments,
            ),
            ("a.mp3", crate::testing::SILENCE_MP3, TagType::Id3v2),
        ] {
            let path = dir.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            let mut tag = Tag::new(kind);
            for (data, label, side) in [
                (
                    crate::testing::PIXEL_WEBP,
                    MimeType::Png,
                    PictureType::Other,
                ),
                (
                    crate::testing::PIXEL_JPEG,
                    MimeType::Unknown("application/octet-stream".into()),
                    PictureType::CoverFront,
                ),
            ] {
                tag.push_picture(
                    Picture::unchecked(data.to_vec())
                        .pic_type(side)
                        .mime_type(label)
                        .build(),
                );
            }
            tag.save_to_path(&path, WriteOptions::default()).unwrap();
            let read = tag_pictures(&path).unwrap();
            let sniffed: Vec<(Option<&str>, bool)> =
                read.iter().map(|(b, other)| (sniff(b), *other)).collect();
            assert_eq!(
                sniffed,
                [(Some("image/webp"), true), (Some("image/jpeg"), false)],
                "{name}: an Other beside a front cover is no cover"
            );
        }
        let wv = dir.path().join("a.wv");
        std::fs::write(&wv, crate::testing::SILENCE_WV).unwrap();
        assert_eq!(tag_pictures(&wv), None, "lofty's tag reads no APEv2 cover");
        assert_eq!(tag_pictures(dir.path()), None);
    }

    #[test]
    fn an_mp4_cover_of_implicit_type_is_read() {
        use lofty::config::WriteOptions;
        use lofty::mp4::{Atom, AtomData, AtomIdent, Ilst};
        use lofty::picture::{MimeType, Picture, PictureType};
        use lofty::tag::TagExt;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("book.m4a");
        std::fs::write(&path, crate::testing::SILENCE_M4A).unwrap();
        let mut ilst = Ilst::default();
        let pixel = Picture::unchecked(crate::testing::PIXEL.to_vec())
            .pic_type(PictureType::Other)
            .mime_type(MimeType::Png)
            .build();
        ilst.insert(Atom::new(
            AtomIdent::Fourcc(*b"covr"),
            AtomData::Picture(pixel),
        ));
        ilst.save_to_path(&path, WriteOptions::default()).unwrap();
        // The data atom's type, 14 for PNG, made 0, implicit.
        let mut bytes = std::fs::read(&path).unwrap();
        let covr = bytes.windows(4).position(|w| w == b"covr").unwrap();
        let data = covr + bytes[covr..].windows(4).position(|w| w == b"data").unwrap();
        bytes[data + 4..data + 8].copy_from_slice(&[0, 0, 0, 0]);
        std::fs::write(&path, &bytes).unwrap();
        assert_eq!(mp4_covers(&path), [crate::testing::PIXEL.to_vec()]);
        assert_eq!(mp4_covers(dir.path()), Vec::<Vec<u8>>::new(), "no MP4");
    }

    #[test]
    fn a_picture_is_told_by_its_bytes_and_its_side_by_its_label() {
        assert_eq!(sniff(crate::testing::PIXEL), Some("image/png"));
        assert_eq!(sniff(b"\xFF\xD8\xFF\xE0\0\x10JFIF"), Some("image/jpeg"));
        assert_eq!(sniff(b"RIFF\0\0\0\0WEBPVP8X"), Some("image/webp"));
        assert_eq!(sniff(b"GIF89a"), Some("image/gif"));
        assert_eq!(sniff(b"II*\0\x08\0\0\0"), Some("image/tiff"));
        assert_eq!(sniff(b"MM\0*\0\0\0\x08"), Some("image/tiff"));
        assert_eq!(sniff(b"\x89PN"), None, "cut short");
        assert!(!typed_other(Some("Cover (front)")) && !typed_other(Some("Other")));
        assert!(!typed_other(None));
        assert!(typed_other(Some("Cover (back)")));
        assert!(typed_other(Some("Media (e.g. label side of CD)")));
        assert!(named_other("back") && named_other("CD 1") && named_other("Booklet-2"));
        assert!(!named_other("Front Cover") && !named_other("folder") && !named_other("abcd"));
    }

    /// An invented cover: rings and a bar, on `[0, 1)²`.
    fn art(x: f64, y: f64, seed: f64) -> f64 {
        let ring = ((x - 0.4).hypot(y - 0.55) * (14.0 + seed)).sin();
        let bar = if (0.2..0.35).contains(&y) && x > 0.1 * seed {
            0.8
        } else {
            0.0
        };
        let wave = (x * 9.0 * seed + y * 4.0).cos() * 0.5;
        (128.0 + 60.0 * ring + 50.0 * bar * 2.0 - 1.0 + 30.0 * wave).clamp(0.0, 255.0)
    }

    fn render(w: u32, h: u32, f: impl Fn(u32, u32) -> f64) -> Vec<u8> {
        let mut out = Vec::new();
        for y in 0..h {
            for x in 0..w {
                out.push(f(x, y).round().clamp(0.0, 255.0) as u8);
            }
        }
        out
    }

    fn cover(side: u32, seed: f64) -> Vec<u8> {
        render(side, side, |x, y| {
            art(
                f64::from(x) / f64::from(side),
                f64::from(y) / f64::from(side),
                seed,
            )
        })
    }

    fn look_of(pixels: &[u8], w: u32, h: u32) -> Look {
        let q = quality::image(pixels, w, h).unwrap();
        look(pixels, w, h, q.content).unwrap()
    }

    #[test]
    fn a_cover_rescaled_framed_brightened_or_noised_is_one_design() {
        let original = look_of(&cover(600, 1.0), 600, 600);
        let small = look_of(&cover(240, 1.0), 240, 240);
        assert_eq!(
            alike(&original, &small),
            Alike::Same,
            "{:?}",
            distance(&original, &small)
        );
        let boxed = render(640, 360, |x, y| {
            if (140..500).contains(&x) {
                art(f64::from(x - 140) / 360.0, f64::from(y) / 360.0, 1.0)
            } else {
                0.0
            }
        });
        let boxed = look_of(&boxed, 640, 360);
        assert_eq!(
            alike(&original, &boxed),
            Alike::Same,
            "{:?}",
            distance(&original, &boxed)
        );
        let blurred_sides = render(640, 360, |x, y| {
            if (140..500).contains(&x) {
                art(f64::from(x - 140) / 360.0, f64::from(y) / 360.0, 1.0)
            } else {
                90.0 + 20.0 * (f64::from(y) / 40.0).sin()
            }
        });
        let framed = look_of(&blurred_sides, 640, 360);
        assert!(framed.square.is_some());
        assert_eq!(
            alike(&original, &framed),
            Alike::Same,
            "{:?}",
            distance(&original, &framed)
        );
        let noisy = render(600, 600, |x, y| {
            let n = (x.wrapping_mul(73_856_093) ^ y.wrapping_mul(19_349_663)) % 8;
            art(f64::from(x) / 600.0, f64::from(y) / 600.0, 1.0) + 20.0 + f64::from(n) - 3.5
        });
        let noisy = look_of(&noisy, 600, 600);
        assert_eq!(
            alike(&original, &noisy),
            Alike::Same,
            "{:?}",
            distance(&original, &noisy)
        );
    }

    #[test]
    fn other_designs_are_apart_and_flat_ones_never_sure() {
        let a = look_of(&cover(300, 1.0), 300, 300);
        let b = look_of(&cover(300, 2.7), 300, 300);
        assert_eq!(alike(&a, &b), Alike::Different, "{:?}", distance(&a, &b));
        assert!(distance(&a, &b).0 > UNSURE_P);
        let flat = look_of(&render(64, 64, |x, _| 100.0 + f64::from(x % 2)), 64, 64);
        assert!(flat.flat);
        assert!(alike(&flat, &flat) <= Alike::Unsure);
        assert_eq!(
            look(
                &[0; 16],
                4,
                4,
                Rect {
                    x: 0,
                    y: 0,
                    width: 4,
                    height: 4
                }
            ),
            None
        );
    }

    #[test]
    fn hashes_read_back_as_they_were_written() {
        let a = look_of(&cover(300, 1.0), 300, 300);
        let json = serde_json::to_string(&a).unwrap();
        assert!(json.contains(&format!("{:016x}", a.content.p)));
        assert_eq!(serde_json::from_str::<Look>(&json).unwrap(), a);
        assert!(serde_json::from_str::<Look>(r#"{"content":"zz"}"#).is_err());
    }

    /// A gray field with a centred white block, rendered at `side`.
    fn plain_logo(side: u32) -> Vec<u8> {
        render(side, side, |x, y| {
            let (u, v) = (
                f64::from(x) / f64::from(side),
                f64::from(y) / f64::from(side),
            );
            if (0.2..0.8).contains(&u) && (0.4..0.6).contains(&v) {
                255.0
            } else {
                64.0
            }
        })
    }

    #[test]
    fn a_plain_field_sets_no_bit_by_rounding_at_any_size() {
        let at = |side| look_of(&plain_logo(side), side, side);
        let original = at(600);
        for side in [300, 500, 900, 1000, 1200] {
            assert_eq!(
                alike(&original, &at(side)),
                Alike::Same,
                "{side}: {:?}",
                distance(&original, &at(side))
            );
        }
        let solid = look_of(&render(64, 64, |_, _| 128.0), 64, 64);
        assert_eq!(solid.content.d, 0);
    }

    #[test]
    fn a_dark_cover_in_black_bars_is_still_its_cover() {
        let disk = |u: f64, v: f64| {
            if (u - 0.5).hypot(v - 0.5) < 0.25 {
                235.0
            } else {
                0.0
            }
        };
        let cover = render(600, 600, |x, y| {
            disk(f64::from(x) / 600.0, f64::from(y) / 600.0)
        });
        let original = look_of(&cover, 600, 600);
        let framed = render(640, 360, |x, y| {
            if (140..500).contains(&x) {
                disk(f64::from(x - 140) / 360.0, f64::from(y) / 360.0)
            } else {
                0.0
            }
        });
        let framed = look_of(&framed, 640, 360);
        assert!(framed.frame.is_some());
        assert_eq!(
            alike(&original, &framed),
            Alike::Same,
            "{:?}",
            distance(&original, &framed)
        );
    }

    #[test]
    fn the_most_alike_pair_of_sides_decides() {
        let h = |p, d| Hashes { p, d };
        let a = Look {
            content: h(0, 0),
            square: Some(h(u64::MAX, u64::MAX)),
            frame: None,
            flat: false,
        };
        let b = Look {
            content: h(0xFF, (1 << 14) - 1),
            square: Some(h(u64::MAX >> 10, u64::MAX >> 3)),
            frame: None,
            flat: false,
        };
        assert_eq!(alike(&a, &b), Alike::Same, "{:?}", distance(&a, &b));
    }

    #[test]
    fn hashes_read_only_as_32_hex_digits_and_a_look_only_inside_its_picture() {
        let bad = [
            r#"{"content":"0123456789abcdef0123456789abcdefzz"}"#,
            r#"{"content":"+123456789abcdef0123456789abcdef"}"#,
        ];
        for json in bad {
            assert!(serde_json::from_str::<Look>(json).is_err(), "{json}");
        }
        let outside = Rect {
            x: 1,
            y: 0,
            width: 64,
            height: 64,
        };
        assert_eq!(look(&[0; 64 * 64], 64, 64, outside), None);
        assert_eq!(
            look(
                &[0; 16],
                65536,
                65536,
                Rect {
                    x: 0,
                    y: 0,
                    width: 16,
                    height: 16
                }
            ),
            None
        );
    }

    #[test]
    fn designs_symmetric_about_their_middle_are_told_apart_by_dhash() {
        let ramp = render(300, 300, |x, _| 100.0 + f64::from(x) / 12.0);
        let ramp = look_of(&ramp, 300, 300);
        let rotated = look_of(
            &render(300, 300, |_, y| 100.0 + f64::from(y) / 12.0),
            300,
            300,
        );
        let mirrored = look_of(
            &render(300, 300, |x, _| 125.0 - f64::from(x) / 12.0),
            300,
            300,
        );
        assert_ne!(
            alike(&ramp, &rotated),
            Alike::Same,
            "{:?}",
            distance(&ramp, &rotated)
        );
        assert_ne!(
            alike(&ramp, &mirrored),
            Alike::Same,
            "{:?}",
            distance(&ramp, &mirrored)
        );
        let checks = render(300, 300, |x, y| {
            if (x / 50 + y / 50) % 2 == 0 {
                30.0
            } else {
                220.0
            }
        });
        let bands = render(
            300,
            300,
            |_, y| if (y / 50) % 2 == 0 { 30.0 } else { 220.0 },
        );
        let (checks, bands) = (look_of(&checks, 300, 300), look_of(&bands, 300, 300));
        assert_eq!(
            alike(&checks, &bands),
            Alike::Different,
            "{:?}",
            distance(&checks, &bands)
        );
    }

    /// How a square cover, one in black bars, a wide one, a flat one, one
    /// drawn in its alpha, and pictures too small or a content outside
    /// look, with [`METHOD`].
    const WRITTEN: (&str, &str) = (
        "picture/3",
        "86f5c53fd2164cedd8caec4c0dda463d1aeb0d5e17472130bd475a3b5c90bd0e",
    );

    #[test]
    fn the_method_rises_with_what_it_makes() {
        let rect = |x, y, width, height| Rect {
            x,
            y,
            width,
            height,
        };
        let barred = render(160, 90, |x, y| {
            let inside = (35..125).contains(&x);
            let at = |v: u32| f64::from(v) / 90.0;
            if inside {
                art(at(x - 35), at(y), 2.0)
            } else {
                0.0
            }
        });
        let wide = render(120, 80, |x, y| {
            art(f64::from(x) / 120.0, f64::from(y) / 80.0, 3.0)
        });
        let flat = render(64, 64, |x, y| f64::from(100 + (x + y) % 3));
        let drawn: Vec<u8> = cover(64, 4.0).into_iter().flat_map(|a| [0, a]).collect();
        let samples = [
            (cover(96, 1.0), 96, 96, rect(0, 0, 96, 96)),
            (barred, 160, 90, rect(35, 0, 90, 90)),
            (wide, 120, 80, rect(0, 0, 120, 80)),
            (flat, 64, 64, rect(0, 0, 64, 64)),
            (quality::flatten(&drawn), 64, 64, rect(0, 0, 64, 64)),
            (cover(8, 1.0), 8, 8, rect(0, 0, 8, 8)),
            (cover(32, 1.0), 32, 32, rect(16, 0, 32, 32)),
        ];
        let mut digest = crate::testing::Digest::default();
        for (pixels, w, h, content) in samples {
            digest.debug(&look(&pixels, w, h, content));
        }
        crate::testing::check(WRITTEN, METHOD, &digest.hex());
    }
}
