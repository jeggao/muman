use super::*;

const SONG: &str = "[00:01.00]Paper comets\n[00:03.50]Lantern weather\n";

#[test]
fn a_line_is_a_cue_until_the_next_and_the_last_until_the_song_ends() {
    assert_eq!(
        write(SONG, LyricsFormat::Vtt, true, Some(10_000)).unwrap(),
        "WEBVTT\n\n00:00:01.000 --> 00:00:03.500\nPaper comets\n\n\
         00:00:03.500 --> 00:00:10.000\nLantern weather\n"
    );
    assert_eq!(
        write(SONG, LyricsFormat::Srt, true, Some(10_000)).unwrap(),
        "1\n00:00:01,000 --> 00:00:03,500\nPaper comets\n\n\
         2\n00:00:03,500 --> 00:00:10,000\nLantern weather\n"
    );
    let unknown = write(SONG, LyricsFormat::Srt, true, None).unwrap();
    assert!(
        unknown.ends_with("00:00:03,500 --> 00:00:07,500\nLantern weather\n"),
        "{unknown}"
    );
    let early = write(SONG, LyricsFormat::Srt, true, Some(2000)).unwrap();
    assert_eq!(early, unknown, "a length before the last line is none");
}

#[test]
fn many_lines_make_their_cues_in_time_linear_in_their_number() {
    let mut lrc = String::new();
    for i in 0..50_000 {
        let _ = writeln!(lrc, "[{:02}:{:02}.00]Paper comets {i}", i / 60, i % 60);
    }
    let srt = write(&lrc, LyricsFormat::Srt, false, None).unwrap();
    assert!(
        srt.ends_with("50000\n13:53:19,000 --> 13:53:23,000\nPaper comets 49999\n"),
        "{}",
        &srt[srt.len() - 80..]
    );
}

#[test]
fn a_line_sung_twice_is_two_cues_and_lines_at_one_time_are_one() {
    let lrc = "[00:05.00][00:01.00]Chorus\n[00:01.00](backing)\n[00:02.00]\n[00:03.00]Verse\n";
    assert_eq!(
        write(lrc, LyricsFormat::Srt, true, Some(9000)).unwrap(),
        "1\n00:00:01,000 --> 00:00:02,000\nChorus\n(backing)\n\n\
         2\n00:00:03,000 --> 00:00:05,000\nVerse\n\n\
         3\n00:00:05,000 --> 00:00:09,000\nChorus\n",
        "an empty line ends the cue before it"
    );
    assert_eq!(
        write(lrc, LyricsFormat::Txt, true, None).unwrap(),
        "Chorus\n(backing)\nVerse\nChorus\n"
    );
}

#[test]
fn a_word_s_time_is_kept_inside_its_cue_and_in_order() {
    let lrc = "[00:01.00]<00:01.00>Paper <00:01.50>comets <00:01.20>far <00:04.00>off\n\
               [00:03.00]Lantern\n";
    assert_eq!(
        write(lrc, LyricsFormat::Vtt, true, Some(6000)).unwrap(),
        "WEBVTT\n\n00:00:01.000 --> 00:00:03.000\n\
         Paper <00:00:01.500>comets far off\n\n\
         00:00:03.000 --> 00:00:06.000\nLantern\n"
    );
    let plain = write(lrc, LyricsFormat::Vtt, false, Some(6000)).unwrap();
    assert!(plain.contains("\nPaper comets far off\n"), "{plain}");
    assert!(
        write(lrc, LyricsFormat::Srt, true, Some(6000))
            .unwrap()
            .contains("\nPaper comets far off\n")
    );
    assert_eq!(
        write(lrc, LyricsFormat::Lrc, false, None).unwrap(),
        "[00:01.00]Paper comets far off\n[00:03.00]Lantern\n"
    );
    assert_eq!(
        write(lrc, LyricsFormat::Lrc, true, None).unwrap(),
        lrc,
        "LRC as kept"
    );
}

#[test]
fn what_webvtt_reads_as_markup_is_escaped() {
    let lrc = "[00:01.00]a < b & c --> d\n";
    assert_eq!(
        write(lrc, LyricsFormat::Vtt, true, Some(3000)).unwrap(),
        "WEBVTT\n\n00:00:01.000 --> 00:00:03.000\na &lt; b &amp; c --&gt; d\n"
    );
}

#[test]
fn untimed_lyrics_make_no_cues_and_plain_text_drops_id_tags() {
    let untimed = "[ar:Marlo Venn]\nPaper comets\n\n  Lantern weather\n";
    assert_eq!(write(untimed, LyricsFormat::Vtt, true, Some(9000)), None);
    assert_eq!(write(untimed, LyricsFormat::Srt, true, Some(9000)), None);
    assert_eq!(
        write(untimed, LyricsFormat::Txt, true, None).unwrap(),
        "Paper comets\nLantern weather\n"
    );
    assert_eq!(
        write(untimed, LyricsFormat::Lrc, true, None).unwrap(),
        untimed
    );
}

/// What reading, moving and writing make of lyrics in four encodings,
/// short Shift-JIS whose letter pairs alone favour Windows-1251 among
/// them, GBK with a stray byte, with control characters, and with times
/// after a space, with [`crate::lyrics::WRITING`].
const WRITTEN: (&str, &str) = (
    "7",
    "4d4376497849dddaef528b7cfea8b165f8245f9a2f2b5dd4f28ab994178961ee",
);

#[test]
fn writing_rises_with_what_it_makes() {
    let lrc = "[ar:Lantern Hollow]\r\n[00:01.20]<00:01.20>Paper <00:01.80>comets\r\n\
               [00:04.50](Guitar solo)\r\n[00:09.05]on Kessler Row\r\n";
    let utf16: Vec<u8> = [0xFF, 0xFE]
        .into_iter()
        .chain(lrc.encode_utf16().flat_map(u16::to_le_bytes))
        .collect();
    let sources = [
        lrc.as_bytes().to_vec(),
        utf16,
        encoding_rs::WINDOWS_1252
            .encode("[00:02.00]Caf\u{e9} lights\n")
            .0
            .into_owned(),
        encoding_rs::SHIFT_JIS
            .encode("[00:03.00]\u{591c}\u{306e}\u{706f}\u{53f0}\n")
            .0
            .into_owned(),
        encoding_rs::SHIFT_JIS
            .encode("[00:01.00]青い灯台の上で\n[00:04.00]ふたりは歌った\n")
            .0
            .into_owned(),
        b"[00:03,50]Comma lights\n[00:99.99]Past the minute\n".to_vec(),
        b"[offset:+500]\n[offset:-900]\n[00:04.00]Two offsets\n".to_vec(),
        b"[00:04.00]Near\n[00:10.00][59:00.00]Far past\n[00:30.00]Gone\n".to_vec(),
        b"[00:05.00]Bell\x07 and \x1b[1mbold\x1b[0m\r\n[00:06.00]End\r\n\x1a".to_vec(),
        b" [00:02.00]Indented\n\t[00:03.00] [00:05.00]Spaced\n".to_vec(),
        [
            &encoding_rs::GBK
                .encode("[00:02.00]灯塔下的雨\n[00:04.00]")
                .0[..],
            b"\xFF",
            &encoding_rs::GBK.encode("我们走回家\n").0,
        ]
        .concat(),
    ];
    let mut digest = crate::testing::Digest::default();
    digest.debug(&crate::facts::LRC_ARGS);
    for bytes in sources {
        let text = crate::lyrics::decode(&bytes);
        digest.text(&text);
        for (offset_ms, stretch_ppm) in [(0, 0), (1500, 0), (-700, 2500)] {
            let moved = crate::lyrics::shift_lrc(&text, offset_ms, stretch_ppm);
            let (moved, _) = crate::lyrics::until(&moved, 9_000);
            digest.text(&moved);
            for format in [
                LyricsFormat::Lrc,
                LyricsFormat::Vtt,
                LyricsFormat::Srt,
                LyricsFormat::Txt,
            ] {
                for words in [true, false] {
                    for end_ms in [None, Some(12_000)] {
                        digest.debug(&write(&moved, format, words, end_ms));
                    }
                }
            }
        }
    }
    crate::testing::check(WRITTEN, &crate::lyrics::WRITING.to_string(), &digest.hex());
}

#[test]
fn a_long_line_of_many_times_never_makes_a_file_many_times_its_size() {
    let mut line = String::new();
    for i in 0..2000 {
        let _ = write!(line, "[{:02}:{:02}.{:02}]", i / 6000, i / 100 % 60, i % 100);
    }
    let words = "Paper comets ".repeat(1260);
    let lrc = format!("{line}{words}\n[01:00.00]Lantern weather\n");
    for format in [LyricsFormat::Vtt, LyricsFormat::Srt, LyricsFormat::Txt] {
        let made = write(&lrc, format, true, None).unwrap();
        assert!(made.len() < 17 << 20, "{format:?}: {}", made.len());
        assert!(made.contains("Lantern weather"), "{format:?}");
    }
}

#[test]
fn a_time_at_the_end_of_time_makes_a_cue() {
    let srt = write("[153722867280912:55.807]x\n", LyricsFormat::Srt, true, None).unwrap();
    assert!(srt.ends_with("\nx\n"), "{srt}");
}
