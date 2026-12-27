//! muman end to end, against the real ffmpeg on this machine: songs made
//! from generated audio added, matched by fingerprint, written, checked,
//! removed and put back. Ignored by default, since it needs ffmpeg; CI
//! runs it on every platform with `cargo test --test smoke -- --ignored`.

// Tests make and change the files they check, and say what they skip.
#![expect(clippy::disallowed_methods, clippy::print_stderr)]

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use lofty::file::TaggedFileExt;
use lofty::tag::Accessor;

struct Home {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

impl Home {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        // No lookups: the test must not reach LRCLIB, MusicBrainz, AcoustID,
        // the Cover Art Archive or YouTube.
        std::fs::create_dir_all(root.join("home")).unwrap();
        std::fs::write(
            root.join("home").join("songs.toml"),
            "version = 1\n\n[providers.lrclib]\nenabled = false\n\n\
             [providers.musicbrainz]\nenabled = false\n\n\
             [providers.acoustid]\nenabled = false\n\n\
             [providers.coverart]\nenabled = false\n",
        )
        .unwrap();
        Self { _dir: dir, root }
    }

    fn muman(&self, args: &[&str]) -> Output {
        let out = Command::new(env!("CARGO_BIN_EXE_muman"))
            .arg("--home")
            .arg(self.root.join("home"))
            .arg("--library")
            .arg(self.root.join("library"))
            .args(args)
            .env("NO_COLOR", "1")
            .output()
            .unwrap();
        eprintln!(
            "muman {}: {}\n{}{}",
            args.join(" "),
            out.status,
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        out
    }

    /// Thirty seconds of seeded noise shaped into a changing tone, tagged:
    /// the same seed is the same recording, another seed another song.
    fn song(&self, name: &str, seed: u32, title: &str) -> PathBuf {
        let path = self.root.join("in").join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let ok = Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg(format!(
                "anoisesrc=d=30:c=pink:r=44100:a=0.4:seed={seed},\
                 tremolo=f={}:d=0.8,highpass=f=200",
                2 + seed % 5
            ))
            .args(["-ac", "2", "-metadata"])
            .arg(format!("title={title}"))
            .args([
                "-metadata",
                "artist=Paper Comets",
                "-metadata",
                "album=Harbor Lights",
            ])
            .arg(&path)
            .status()
            .expect("ffmpeg runs")
            .success();
        assert!(ok, "ffmpeg made {name}");
        path
    }

    fn library_files(&self, ext: &str) -> Vec<PathBuf> {
        let mut found = Vec::new();
        walk(&self.root.join("library"), &mut found);
        found.retain(|p| p.extension().is_some_and(|e| e == ext));
        found
    }
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk(&path, out);
        } else {
            out.push(path);
        }
    }
}

fn title(path: &Path) -> String {
    let file = lofty::read_from_path(path).unwrap();
    file.primary_tag()
        .and_then(|t| t.title().map(|s| s.to_string()))
        .unwrap_or_default()
}

fn text(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr)
}

#[test]
#[ignore = "needs ffmpeg and ffprobe"]
fn songs_are_added_matched_written_removed_and_put_back() {
    let h = Home::new();
    let first = h.song("first.flac", 1, "Lantern Weather");
    let copy = h.song("copy.wav", 1, "Lantern Weather");
    let other = h.song("other.flac", 2, "Low Orchard");

    assert_eq!(
        h.muman(&["add", "-y"]).status.code(),
        Some(2),
        "add needs inputs"
    );
    let added = h.muman(&[
        "add",
        "-y",
        first.to_str().unwrap(),
        other.to_str().unwrap(),
    ]);
    assert!(added.status.success(), "{}", text(&added));
    let written = h.library_files("flac");
    assert_eq!(written.len(), 2, "{written:?}");
    let mut titles: Vec<String> = written.iter().map(|p| title(p)).collect();
    titles.sort();
    assert_eq!(titles, ["Lantern Weather", "Low Orchard"]);

    // The same audio again joins its song rather than making a third.
    let joined = h.muman(&["add", "-y", copy.to_str().unwrap()]);
    assert!(joined.status.success(), "{}", text(&joined));
    let listed = h.muman(&["list"]);
    assert_eq!(
        String::from_utf8_lossy(&listed.stdout).lines().count(),
        2,
        "{}",
        text(&listed)
    );
    assert_eq!(h.library_files("flac").len(), 2);

    let checked = h.muman(&["check"]);
    assert!(checked.status.success(), "{}", text(&checked));

    let removed = h.muman(&["remove", "-y", "title:Orchard"]);
    assert!(removed.status.success(), "{}", text(&removed));
    assert_eq!(h.library_files("flac").len(), 1);

    let undone = h.muman(&["undo", "-y"]);
    assert!(undone.status.success(), "{}", text(&undone));
    assert_eq!(h.library_files("flac").len(), 2);

    // A new layout moves the files without writing them again.
    let songs = h.root.join("home").join("songs.toml");
    let list = std::fs::read_to_string(&songs).unwrap();
    std::fs::write(
        &songs,
        list.replacen(
            "\ntemplate = \"{{ album_artist }}/{{ album }}/{{ disc_track }}{{ title }}\"\n",
            "\ntemplate = \"{{ artist }} - {{ title }}\"\n",
            1,
        ),
    )
    .unwrap();
    let moved = h.muman(&["sync"]);
    assert!(moved.status.success(), "{}", text(&moved));
    assert!(text(&moved).contains("Moved"), "{}", text(&moved));
    assert!(
        h.root
            .join("library")
            .join("Paper Comets - Lantern Weather.flac")
            .is_file()
    );
}

/// The integrated loudness ffmpeg's own meter gives `path`, in LUFS.
fn ffmpeg_lufs(path: &Path) -> f64 {
    let out = Command::new("ffmpeg")
        .args(["-hide_banner", "-nostats", "-i"])
        .arg(path)
        .args(["-af", "ebur128", "-f", "null", "-"])
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&out.stderr);
    let summary = &log[log.rfind("Integrated loudness").expect("a summary")..];
    summary
        .split_whitespace()
        .skip_while(|w| *w != "I:")
        .nth(1)
        .and_then(|n| n.parse().ok())
        .expect("a loudness")
}

fn tag(path: &Path, key: &str) -> Option<String> {
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-show_entries"])
        .arg(format!("format_tags={key}:stream_tags={key}"))
        .args(["-of", "default=nw=1:nk=1"])
        .arg(path)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines()
        .find(|l| !l.trim().is_empty())
        .map(str::to_string)
}

#[test]
#[ignore = "needs ffmpeg and ffprobe"]
fn songs_are_levelled_as_ffmpeg_measures_them_and_opus_by_its_header() {
    let h = Home::new();
    let song = h.song("song.flac", 3, "Lantern Weather");
    let added = h.muman(&["add", "-y", song.to_str().unwrap()]);
    assert!(added.status.success(), "{}", text(&added));
    let written = &h.library_files("flac")[0];
    let gain: f64 = tag(written, "REPLAYGAIN_TRACK_GAIN")
        .expect("a gain")
        .trim_end_matches(" dB")
        .parse()
        .unwrap();
    let measured = ffmpeg_lufs(written);
    assert!(
        (gain - (-18.0 - measured)).abs() <= 0.1,
        "{gain} dB against {measured} LUFS"
    );

    // Opus copied with its own gain in its header plays at the target.
    let opus = h.song("lone.opus", 4, "Low Orchard");
    let songs = h.root.join("home").join("songs.toml");
    let list = std::fs::read_to_string(&songs).unwrap();
    std::fs::write(
        &songs,
        list.replacen("\nmode = \"tags\"\n", "\nmode = \"header\"\n", 1)
            .replacen("\nscope = \"album\"\n", "\nscope = \"track\"\n", 1),
    )
    .unwrap();
    let added = h.muman(&["add", "-y", opus.to_str().unwrap()]);
    assert!(added.status.success(), "{}", text(&added));
    let written = &h.library_files("opus")[0];
    let lufs = ffmpeg_lufs(written);
    assert!((lufs + 18.0).abs() <= 0.2, "{lufs} LUFS");
    assert_eq!(tag(written, "R128_TRACK_GAIN").as_deref(), Some("-1280"));
}

#[test]
#[ignore = "needs ffmpeg and ffprobe"]
fn every_container_holds_the_tags_ffprobe_reads() {
    let h = Home::new();
    let songs = h.root.join("home").join("songs.toml");
    let list = std::fs::read_to_string(&songs).unwrap();
    std::fs::write(
        &songs,
        format!("{list}\n[audio]\ncodecs = [\"mp3\", \"aac\"]\nlossless = \"wavpack\"\n"),
    )
    .unwrap();
    for (name, seed, title) in [
        ("one.mp3", 5, "Lantern Weather"),
        ("two.m4a", 6, "Low Orchard"),
        ("three.flac", 7, "Copper Moth"),
    ] {
        let song = h.song(name, seed, title);
        let added = h.muman(&["add", "-y", song.to_str().unwrap()]);
        assert!(added.status.success(), "{}", text(&added));
    }
    let set = h.muman(&[
        "set",
        "-y",
        "--all",
        "artist:comets",
        "track=5/9",
        "date=2019/07/04",
        "work=Harbor Suite",
    ]);
    assert!(set.status.success(), "{}", text(&set));
    let synced = h.muman(&["sync"]);
    assert!(synced.status.success(), "{}", text(&synced));
    for (ext, track, date) in [
        ("mp3", "track", "date"),
        ("m4a", "track", "date"),
        ("wv", "Track", "Year"),
    ] {
        let written = &h.library_files(ext)[0];
        assert_eq!(tag(written, track).as_deref(), Some("5/9"), "{ext}");
        assert_eq!(tag(written, date).as_deref(), Some("2019-07-04"), "{ext}");
    }
}

/// Whether the ffmpeg here writes WebP: one built without libwebp, as
/// Homebrew's, does not.
fn encodes_webp() -> bool {
    Command::new("ffmpeg")
        .args(["-hide_banner", "-encoders"])
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("libwebp"))
}

/// The width and height of the picture at `path`, as ffprobe reads them.
fn dimensions(path: &Path) -> (u32, u32) {
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries"])
        .args(["stream=width,height", "-of", "csv=p=0"])
        .arg(path)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    let (w, h) = text.trim().split_once(',').expect("a picture");
    (w.parse().unwrap(), h.parse().unwrap())
}

#[test]
#[ignore = "needs ffmpeg and ffprobe"]
fn a_cover_goes_to_each_place_the_song_list_names_scaled_and_encoded_so() {
    let h = Home::new();
    let songs = h.root.join("home").join("songs.toml");
    let list = std::fs::read_to_string(&songs).unwrap();
    let out = "[[cover.out]]\nto = \"tag\"\nformat = \"jpeg\"\nmax_side = 300\n\
               [[cover.out]]\nto = \"file\"\n\
               [[cover.out]]\nto = \"file\"\nsuffix = \".small\"\nformat = \"webp\"\n\
               max_side = 99\nquality = 60\n\
               [[cover.out]]\nto = \"file\"\nscope = \"folder\"\nname = \"cover\"\n\
               format = \"jpeg\"\n";
    std::fs::write(&songs, format!("{list}\n{out}")).unwrap();
    let song = h.song("song.flac", 4, "Lantern Weather");
    let art = h.root.join("in").join("art.png");
    embed_cover(&art, &[&song]);
    let added = h.muman(&["add", "-y", song.to_str().unwrap()]);
    assert!(added.status.success(), "{}", text(&added));

    let written = &h.library_files("flac")[0];
    let file = lofty::read_from_path(written).unwrap();
    let picture = &file.primary_tag().unwrap().pictures()[0];
    assert_eq!(picture.mime_type(), Some(&lofty::picture::MimeType::Jpeg));
    let inside = h.root.join("inside.jpg");
    std::fs::write(&inside, picture.data()).unwrap();
    assert_eq!(dimensions(&inside), (300, 300));
    let kept = &h.library_files("png")[0];
    assert_eq!(std::fs::read(kept).unwrap(), std::fs::read(&art).unwrap());
    if encodes_webp() {
        let small = &h.library_files("webp")[0];
        assert!(
            small
                .to_string_lossy()
                .ends_with("Lantern Weather.small.webp")
        );
        let (w, _) = dimensions(small);
        assert!((98..=99).contains(&w), "{w}");
    } else {
        assert_eq!(h.library_files("webp"), Vec::<PathBuf>::new());
        assert!(
            text(&added).contains("no cover file Lantern Weather.small.webp"),
            "{}",
            text(&added)
        );
    }
    let folder = &h.library_files("jpg")[0];
    assert_eq!(folder.file_name().unwrap(), "cover.jpg");
    assert_eq!(folder.parent(), written.parent());
    assert_eq!(dimensions(folder), (600, 600));
    let synced = h.muman(&["sync"]);
    assert!(text(&synced).contains("Up to date"), "{}", text(&synced));
}

#[test]
#[ignore = "needs ffmpeg and ffprobe"]
fn a_source_s_chapters_are_kept_in_every_container_that_holds_them() {
    let h = Home::new();
    let plain = h.song("plain.m4a", 8, "Night Ferry");
    let meta = h.root.join("in").join("chapters.ffmeta");
    std::fs::write(
        &meta,
        ";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=12000\n\
         title=Harbor\\\r[CHAPTER]\\\rTIMEBASE\\=1/1000\\\rSTART\\=1500\\\rEND\\=1900\n\
         [CHAPTER]\nTIMEBASE=1/1000\nSTART=12000\nEND=30000\ntitle=Open Water\n",
    )
    .unwrap();
    let book = h.root.join("in").join("book.m4b");
    ffmpeg(
        &[
            "-i",
            plain.to_str().unwrap(),
            "-i",
            meta.to_str().unwrap(),
            "-map",
            "0",
            "-map_chapters",
            "1",
            "-c",
            "copy",
        ],
        &book,
    );
    let added = h.muman(&["add", "-y", book.to_str().unwrap()]);
    assert!(added.status.success(), "{}", text(&added));
    let songs = h.root.join("home").join("songs.toml");
    let list = std::fs::read_to_string(&songs).unwrap();
    for (codec, ext) in [("aac", "m4a"), ("opus", "opus"), ("mp3", "mp3")] {
        let set: Vec<String> = list
            .lines()
            .map(|l| match l.split_once(" = ") {
                Some(("codecs", _)) => "codecs = []".to_string(),
                Some(("lossy", _)) => format!("lossy = \"{codec}\""),
                _ => l.to_string(),
            })
            .collect();
        std::fs::write(&songs, set.join("\n")).unwrap();
        let synced = h.muman(&["sync"]);
        assert!(synced.status.success(), "{}", text(&synced));
        let written = &h.library_files(ext)[0];
        let out = Command::new("ffprobe")
            .args(["-v", "error", "-show_chapters", "-of", "csv=p=0"])
            .arg(written)
            .output()
            .unwrap();
        let chapters = String::from_utf8_lossy(&out.stdout).into_owned();
        assert_eq!(
            chapters.lines().count(),
            2,
            "{ext}: none forged by the carriage returns of a title: {chapters}"
        );
        assert!(chapters.contains("Open Water"), "{ext}: {chapters}");
        assert!(chapters.contains("Harbor [CHAPTER]"), "{ext}: {chapters}");
    }
}

/// `out` made by ffmpeg from `args`, or the test fails.
fn ffmpeg(args: &[&str], out: &Path) {
    let ok = Command::new("ffmpeg")
        .args(["-v", "error", "-y"])
        .args(args)
        .arg(out)
        .status()
        .expect("ffmpeg runs")
        .success();
    assert!(ok, "ffmpeg made {}", out.display());
}

fn listed_by(h: &Home, query: &str) -> String {
    let out = h.muman(&["list", "--keys", query]);
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// A generated cover at `art`, embedded in each of `songs`.
fn embed_cover(art: &Path, songs: &[&PathBuf]) {
    ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            "mandelbrot=s=600x600",
            "-frames:v",
            "1",
        ],
        art,
    );
    for song in songs {
        let covered = song.with_extension("covered.flac");
        let (song, art) = (song.to_str().unwrap(), art.to_str().unwrap());
        let args = [
            "-i", song, "-i", art, "-map", "0", "-map", "1", "-c", "copy",
        ];
        ffmpeg(
            &[&args[..], &["-disposition:v", "attached_pic"]].concat(),
            &covered,
        );
        std::fs::rename(&covered, song).unwrap();
    }
}

#[test]
#[ignore = "needs ffmpeg and ffprobe"]
fn lyrics_pictures_and_cue_sheets_are_given_to_their_songs() {
    let h = Home::new();
    let dir = h.root.join("in");
    let first = h.song("First Light.flac", 1, "First Light");
    let second = h.song("Second Light.flac", 2, "Second Light");
    let third = h.song("Third Light.flac", 3, "Third Light");
    let art = dir.join("art.png");
    embed_cover(&art, &[&first, &second]);
    let added = h.muman(&[
        "add",
        "--new",
        first.to_str().unwrap(),
        second.to_str().unwrap(),
        third.to_str().unwrap(),
    ]);
    assert!(added.status.success(), "{}", text(&added));

    // A smaller copy of the cover, framed in a 16:9 thumbnail's bars.
    let boxed = h.root.join("elsewhere").join("thumbnail.jpg");
    std::fs::create_dir_all(boxed.parent().unwrap()).unwrap();
    ffmpeg(
        &[
            "-i",
            art.to_str().unwrap(),
            "-vf",
            "scale=360:360,pad=640:360:140:0:black",
            "-q:v",
            "4",
        ],
        &boxed,
    );
    let given = h.muman(&["add", boxed.to_str().unwrap()]);
    assert!(given.status.success(), "{}", text(&given));
    let with_it = listed_by(&h, "key:added/thumbnail.jpg");
    assert!(
        with_it.contains("First Light.flac") && with_it.contains("Second Light.flac"),
        "{with_it}"
    );
    assert!(!with_it.contains("Third Light.flac"), "{with_it}");

    let lrc = h.root.join("elsewhere").join("words.lrc");
    std::fs::write(
        &lrc,
        "[ti:Second Light]\n[ar:Paper Comets]\n[length:00:30.00]\n[00:02.00]a lantern on the water\n",
    )
    .unwrap();
    let given = h.muman(&["add", lrc.to_str().unwrap()]);
    assert!(given.status.success(), "{}", text(&given));
    assert!(listed_by(&h, "key:added/words.lrc").contains("Second Light.flac"));
    assert_eq!(
        h.library_files("lrc").len(),
        1,
        "{:?}",
        h.library_files("lrc")
    );

    let cue = h.root.join("elsewhere").join("album.cue");
    std::fs::write(
        &cue,
        "REM GENRE \"Chamber Pop\"\nPERFORMER \"Paper Comets\"\nTITLE \"Harbor Lights\"\n\
         FILE \"First Light.flac\" WAVE\n  TRACK 01 AUDIO\n    TITLE \"First Light\"\n    INDEX 01 00:00:00\n\
         FILE \"Third Light.flac\" WAVE\n  TRACK 02 AUDIO\n    TITLE \"Third Light\"\n    INDEX 01 00:00:00\n",
    )
    .unwrap();
    let given = h.muman(&["add", cue.to_str().unwrap()]);
    assert!(given.status.success(), "{}", text(&given));
    let genres: Vec<Option<String>> = h
        .library_files("flac")
        .iter()
        .map(|p| tag(p, "genre"))
        .collect();
    assert_eq!(
        genres
            .iter()
            .filter(|g| g.as_deref() == Some("Chamber Pop"))
            .count(),
        2,
        "{genres:?}"
    );
}

#[test]
#[ignore = "needs ffmpeg and ffprobe"]
fn a_subtitle_past_the_audio_is_no_cut_and_damaged_audio_is_found() {
    let h = Home::new();
    let dir = h.root.join("in");
    std::fs::create_dir_all(&dir).unwrap();
    let noise = |seed: u32, seconds: u32| {
        format!("anoisesrc=d={seconds}:c=pink:r=48000:a=0.4:seed={seed},tremolo=f=3:d=0.8")
    };
    let opus = |name: &str, seed: u32| {
        let path = dir.join(name);
        let source = noise(seed, 10);
        let args = ["-f", "lavfi", "-i", &source, "-ac", "2", "-c:a", "libopus"];
        ffmpeg(&args, &path);
        path
    };

    // A subtitle cue running two seconds past ten seconds of audio.
    let audio = opus("sung.mka", 11);
    let vtt = dir.join("cues.vtt");
    std::fs::write(&vtt, "WEBVTT\n\n00:00:01.000 --> 00:00:12.000\nla la\n").unwrap();
    let subtitled = dir.join("Subtitled.mkv");
    let (sung, cues) = (audio.to_str().unwrap(), vtt.to_str().unwrap());
    ffmpeg(
        &[
            "-i", sung, "-i", cues, "-map", "0", "-map", "1", "-c", "copy",
        ],
        &subtitled,
    );
    let added = h.muman(&["add", "--new", subtitled.to_str().unwrap()]);
    assert!(added.status.success(), "{}", text(&added));
    assert!(!text(&added).contains("cut off"), "{}", text(&added));
    assert_eq!(h.library_files("opus").len(), 1, "copied, not encoded");
    let checked = h.muman(&["check"]);
    assert!(checked.status.success(), "{}", text(&checked));

    // Three seconds lost from the middle, as a download that lost pieces.
    let whole = opus("whole.mka", 12);
    let (first, rest) = (dir.join("first.mka"), dir.join("rest.mka"));
    let whole = whole.to_str().unwrap();
    ffmpeg(&["-i", whole, "-t", "3", "-c", "copy"], &first);
    ffmpeg(&["-ss", "6", "-i", whole, "-c", "copy"], &rest);
    let list = dir.join("pieces.txt");
    std::fs::write(&list, "file 'first.mka'\nduration 6\nfile 'rest.mka'\n").unwrap();
    let holed = dir.join("Holed.mka");
    let pieces = list.to_str().unwrap();
    ffmpeg(
        &["-f", "concat", "-safe", "0", "-i", pieces, "-c", "copy"],
        &holed,
    );
    // A FLAC whose last bytes were never copied.
    let cut = h.song("Cut.flac", 13, "Low Orchard");
    let bytes = std::fs::read(&cut).unwrap();
    std::fs::write(&cut, &bytes[..bytes.len() * 2 / 5]).unwrap();

    let added = h.muman(&[
        "add",
        "--new",
        holed.to_str().unwrap(),
        cut.to_str().unwrap(),
    ]);
    let said = text(&added);
    assert!(said.contains("lacks") && said.contains("holes"), "{said}");
    assert!(said.contains("cut off"), "{said}");
    let checked = h.muman(&["check"]);
    assert_eq!(checked.status.code(), Some(4), "{}", text(&checked));
    assert_eq!(
        text(&checked).matches("Damaged audio").count(),
        2,
        "{}",
        text(&checked)
    );
}

#[test]
#[ignore = "needs ffmpeg and ffprobe"]
fn a_length_is_held_against_the_audio_only_where_the_file_states_it() {
    let h = Home::new();
    // A FLAC encoded into a pipe, its STREAMINFO counting no samples:
    // ffmpeg gives it no length, and guesses none.
    let made = h.song("Made.flac", 21, "Kite Season");
    let piped = h.root.join("in").join("Piped.flac");
    let ok = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-i"])
        .arg(&made)
        .args(["-c:a", "flac", "-f", "flac", "pipe:1"])
        .stdout(std::fs::File::create(&piped).unwrap())
        .status()
        .expect("ffmpeg runs")
        .success();
    assert!(ok, "ffmpeg piped a FLAC");
    std::fs::remove_file(&made).unwrap();
    let probed = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "csv=p=0",
        ])
        .arg(&piped)
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&probed.stdout).trim(), "N/A");
    // A WavPack cut short, whose header states the whole length.
    let cut = h.song("Cut.wv", 22, "Glass Weather");
    let bytes = std::fs::read(&cut).unwrap();
    std::fs::write(&cut, &bytes[..bytes.len() / 2]).unwrap();

    let added = h.muman(&[
        "add",
        "--new",
        piped.to_str().unwrap(),
        cut.to_str().unwrap(),
    ]);
    let said = text(&added);
    assert_eq!(said.matches("cut off").count(), 1, "{said}");
    assert!(said.contains("Cut.wv"), "{said}");
    let checked = text(&h.muman(&["check"]));
    assert_eq!(checked.matches("Damaged audio").count(), 1, "{checked}");
    assert!(!checked.contains("Piped.flac"), "{checked}");
}

/// A listener on 127.0.0.1, its port and how many connections it has
/// been offered; each is closed unanswered.
fn listener() -> (u16, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let offered = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&offered);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            count.fetch_add(1, Ordering::SeqCst);
            drop(stream);
        }
    });
    (port, offered)
}

/// How many connections `offered` counts once a second has passed
/// without one more.
fn settled(offered: &AtomicUsize) -> usize {
    loop {
        let seen = offered.load(Ordering::SeqCst);
        std::thread::sleep(Duration::from_secs(1));
        if offered.load(Ordering::SeqCst) == seen {
            return seen;
        }
    }
}

/// A DASH manifest whose media is at `port` on 127.0.0.1.
fn manifest(port: u16) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
         <MPD xmlns=\"urn:mpeg:dash:schema:mpd:2011\" type=\"static\" \
         mediaPresentationDuration=\"PT10S\" minBufferTime=\"PT1S\" \
         profiles=\"urn:mpeg:dash:profile:isoff-on-demand:2011\">\n\
         <BaseURL>http://127.0.0.1:{port}/leak/</BaseURL>\n\
         <Period><AdaptationSet mimeType=\"audio/mp4\">\
         <Representation id=\"a\" bandwidth=\"1000\" codecs=\"mp4a.40.2\">\
         <BaseURL>a.mp4</BaseURL></Representation></AdaptationSet></Period>\n</MPD>\n"
    )
}

#[test]
#[ignore = "needs ffmpeg and ffprobe"]
fn a_manifest_or_an_address_given_as_a_song_is_never_fetched() {
    let h = Home::new();
    let (port, offered) = listener();
    let dir = h.root.join("in");
    std::fs::create_dir_all(&dir).unwrap();
    let posing = dir.join("Lantern Weather.flac");
    std::fs::write(&posing, manifest(port)).unwrap();
    h.muman(&["--offline", "add", "--new", posing.to_str().unwrap()]);
    assert_eq!(h.library_files("flac"), Vec::<PathBuf>::new());

    // As a song's cover, read by ffmpeg rather than ffprobe.
    let song = h.song("Low Orchard.flac", 2, "Low Orchard");
    std::fs::write(dir.join("Low Orchard.jpg"), manifest(port)).unwrap();
    let added = h.muman(&["--offline", "add", "--new", song.to_str().unwrap()]);
    assert!(added.status.success(), "{}", text(&added));
    assert_eq!(h.library_files("flac").len(), 1);

    // An address given as a path in the current folder, a file of that
    // name where one can be.
    let address = format!("http:127.0.0.1:{port}?x.flac");
    #[cfg(unix)]
    std::fs::copy(&song, dir.join(&address)).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_muman"))
        .current_dir(&dir)
        .arg("--home")
        .arg(h.root.join("home"))
        .arg("--library")
        .arg(h.root.join("library"))
        .args(["--offline", "add", "--new", &address])
        .output()
        .unwrap();
    eprintln!("{}", text(&out));
    assert_eq!(settled(&offered), 0, "muman reached the listener");

    // The manifest is live: ffprobe given it bare fetches from it.
    Command::new("ffprobe")
        .args(["-v", "quiet"])
        .arg(&posing)
        .status()
        .unwrap();
    if settled(&offered) == 0 {
        eprintln!("this ffprobe reads no DASH manifest, so nothing was shown");
    }
}

#[test]
#[ignore = "needs ffmpeg and ffprobe"]
fn every_fixture_is_read_as_muman_reads_a_source() {
    // Probed, then decoded, each by the command line muman reads it with.
    let read = |path: &Path| {
        let probe = muman::probe::ffprobe_command(path);
        let probed = Command::new(&probe[0]).args(&probe[1..]).output().unwrap();
        let null = muman::ffmpeg::Output::of(&["-f", "null"], Path::new("-"));
        let decode = muman::ffmpeg::outputs_command(&[path], &[null]);
        let decoded = Command::new(&decode[0])
            .args(&decode[1..])
            .output()
            .unwrap();
        eprintln!("{}: {}{}", path.display(), text(&probed), text(&decoded));
        probed.status.success() && decoded.status.success()
    };
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata");
    let mut found = Vec::new();
    walk(&fixtures, &mut found);
    found.retain(|path| !path.starts_with(fixtures.join("editions")));
    assert!(found.len() >= 7, "{found:?}");
    for fixture in &found {
        assert!(read(fixture), "{}", fixture.display());
    }

    // A JPEG longer than the first probe is read by its name, by image2;
    // a name image2 would take for a sequence is never read as one.
    let h = Home::new();
    let dir = h.root.join("in");
    std::fs::create_dir_all(&dir).unwrap();
    let long = dir.join("cover.jpg");
    ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            "mandelbrot=s=600x600",
            "-frames:v",
            "1",
        ],
        &long,
    );
    assert!(read(&long));
    std::fs::copy(&long, dir.join("cover1.jpg")).unwrap();
    std::fs::copy(&long, dir.join("cover%d.jpg")).unwrap();
    assert!(!read(&dir.join("cover%d.jpg")));
    std::fs::copy(&long, dir.join("half 50%.jpg")).unwrap();
    assert!(read(&dir.join("half 50%.jpg")));
    std::fs::copy(fixtures.join("silence.flac"), dir.join("take%d.flac")).unwrap();
    assert!(read(&dir.join("take%d.flac")));

    // Each fixture of audio as a song, a picture beside the FLAC as its cover.
    let pictures = ["png", "jpg", "webp"].map(std::ffi::OsStr::new);
    let mut songs = Vec::new();
    for fixture in found
        .iter()
        .filter(|f| f.extension().is_none_or(|e| !pictures.contains(&e)))
    {
        let ext = fixture.extension().unwrap().to_str().unwrap();
        let song = dir.join(format!("Fixture {ext}.{ext}"));
        std::fs::copy(fixture, &song).unwrap();
        songs.push(song.to_str().unwrap().to_string());
    }
    std::fs::copy(fixtures.join("pixel.png"), dir.join("Fixture flac.png")).unwrap();
    let args: Vec<&str> = ["add", "--new"]
        .into_iter()
        .chain(songs.iter().map(String::as_str))
        .collect();
    let added = h.muman(&args);
    assert!(added.status.success(), "{}", text(&added));
    let mut written = Vec::new();
    walk(&h.root.join("library"), &mut written);
    assert_eq!(written.len(), songs.len(), "{written:?}");
}

/// A signal that stops muman stops what it started: SIGTERM reaches
/// muman alone, as `kill` and a service manager send it, so an aria2c
/// that outlived it would go on fetching into the home.
#[cfg(unix)]
#[test]
#[ignore = "needs ffmpeg"]
fn a_signal_stops_muman_and_every_program_it_started() {
    use std::os::unix::fs::PermissionsExt;
    use std::time::Instant;

    let home = Home::new();
    let pid_file = home.root.join("aria2c.pid");
    let aria2c = home.root.join("aria2c");
    std::fs::write(
        &aria2c,
        format!(
            "#!/bin/sh\n\
             [ \"$1\" = --version ] && {{ echo 'aria2 version 1.37.0'; exit 0; }}\n\
             echo $$ > '{}'\nexec sleep 600\n",
            pid_file.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&aria2c, std::fs::Permissions::from_mode(0o755)).unwrap();
    let songs = home.root.join("home").join("songs.toml");
    let listed = std::fs::read_to_string(&songs).unwrap();
    let tool = format!(
        "[tools.aria2c]\ncommand = [{:?}]\n",
        aria2c.display().to_string()
    );
    std::fs::write(&songs, format!("{listed}\n{tool}")).unwrap();
    let torrent = home.root.join("Lantern Weather.torrent");
    let mut bytes = b"d4:infod6:lengthi1e4:name6:a.flac12:piece lengthi16384e6:pieces20:".to_vec();
    bytes.extend([0; 20]);
    bytes.extend(b"ee");
    std::fs::write(&torrent, bytes).unwrap();

    let mut muman = Command::new(env!("CARGO_BIN_EXE_muman"))
        .arg("--home")
        .arg(home.root.join("home"))
        .arg("--library")
        .arg(home.root.join("library"))
        .args(["--trust", "add", "--no-match"])
        .arg(&torrent)
        .spawn()
        .unwrap();
    let waited = |done: &dyn Fn() -> bool| {
        let start = Instant::now();
        while !done() && start.elapsed() < Duration::from_secs(30) {
            std::thread::sleep(Duration::from_millis(50));
        }
        done()
    };
    assert!(waited(
        &|| std::fs::read_to_string(&pid_file).is_ok_and(|p| p.ends_with('\n'))
    ));
    let aria2c_pid = std::fs::read_to_string(&pid_file)
        .unwrap()
        .trim()
        .to_string();
    let signal = |sig: &str, pid: &str| {
        Command::new("kill")
            .args([sig, pid])
            .status()
            .unwrap()
            .success()
    };
    assert!(signal("-TERM", &muman.id().to_string()));
    let status = muman.wait().unwrap();
    assert_eq!(status.code(), Some(130), "{status}");
    assert!(
        waited(&|| !signal("-0", &aria2c_pid)),
        "aria2c outlived muman"
    );
}

/// Every file under `dir`, by its path from it, with its bytes.
fn files_of(dir: &Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
    let mut found = Vec::new();
    walk(dir, &mut found);
    found
        .into_iter()
        .map(|p| {
            let bytes = std::fs::read(&p).unwrap();
            (p.strip_prefix(dir).unwrap().to_path_buf(), bytes)
        })
        .collect()
}

#[test]
#[ignore = "needs ffmpeg and ffprobe"]
fn a_library_changed_step_by_step_is_the_one_built_at_once() {
    let h = Home::new();
    let first = h.song("first.flac", 1, "Lantern Weather");
    let other = h.song("other.flac", 2, "Low Orchard");
    let added = h.muman(&[
        "add",
        "-y",
        first.to_str().unwrap(),
        other.to_str().unwrap(),
    ]);
    assert!(added.status.success(), "{}", text(&added));
    let songs = h.root.join("home").join("songs.toml");
    let edit = |from: &str, to: &str| {
        let list = std::fs::read_to_string(&songs).unwrap();
        assert!(list.contains(from), "{from}");
        std::fs::write(&songs, list.replacen(from, to, 1)).unwrap();
        let synced = h.muman(&["sync"]);
        assert!(synced.status.success(), "{}", text(&synced));
    };
    for args in [
        &["set", "-y", "title:Orchard", "title=Low Orchard Road"][..],
        &["remove", "-y", "title:Lantern"],
        &["restore", "-y", "title:Lantern"],
    ] {
        let done = h.muman(args);
        assert!(done.status.success(), "{}", text(&done));
    }
    edit(
        "template = \"{{ album_artist }}/{{ album }}/{{ disc_track }}{{ title }}\"",
        "template = \"{{ artist }} - {{ title }}\"",
    );
    edit("lossless = \"flac\"", "lossless = \"wavpack\"");
    edit(
        "codecs = [\"opus\", \"vorbis\", \"aac\", \"mp3\", \"flac\"]",
        "codecs = [\"opus\", \"vorbis\", \"aac\", \"mp3\"]",
    );
    edit("mode = \"tags\"", "mode = \"audio\"");
    let stepped = files_of(&h.root.join("library"));
    assert_eq!(
        stepped
            .keys()
            .filter(|p| p.extension().is_some_and(|e| e == "wv"))
            .count(),
        2,
        "{:?}",
        stepped.keys()
    );

    let fresh = Home::new();
    let sources = files_of(&h.root.join("home").join("sources"));
    for (rel, bytes) in &sources {
        let to = fresh.root.join("home").join("sources").join(rel);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::write(&to, bytes).unwrap();
    }
    std::fs::copy(&songs, fresh.root.join("home").join("songs.toml")).unwrap();
    let built = fresh.muman(&["sync"]);
    assert!(built.status.success(), "{}", text(&built));
    let at_once = files_of(&fresh.root.join("library"));
    assert_eq!(
        stepped.keys().collect::<Vec<_>>(),
        at_once.keys().collect::<Vec<_>>()
    );
    for (rel, bytes) in &stepped {
        assert!(&at_once[rel] == bytes, "{} differs", rel.display());
    }
}
