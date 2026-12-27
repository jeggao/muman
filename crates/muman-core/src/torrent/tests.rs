use sha1::Sha1;
use sha2::Sha256;

use super::*;

/// A bencoded value to build a torrent from, written as a test reads.
enum B {
    I(i64),
    S(Vec<u8>),
    L(Vec<B>),
    D(Vec<(&'static str, B)>),
}

fn s(text: &str) -> B {
    B::S(text.as_bytes().to_vec())
}

fn path(parts: &[&str]) -> B {
    B::L(parts.iter().map(|p| s(p)).collect())
}

fn encode(value: &B) -> Vec<u8> {
    match value {
        B::I(n) => format!("i{n}e").into_bytes(),
        B::S(bytes) => [format!("{}:", bytes.len()).into_bytes(), bytes.clone()].concat(),
        B::L(items) => [
            b"l".to_vec(),
            items.iter().flat_map(encode).collect(),
            b"e".to_vec(),
        ]
        .concat(),
        B::D(entries) => {
            let mut sorted: Vec<&(&str, B)> = entries.iter().collect();
            sorted.sort_by_key(|(k, _)| *k);
            let body: Vec<u8> = sorted
                .iter()
                .flat_map(|(k, v)| [encode(&s(k)), encode(v)].concat())
                .collect();
            [b"d".to_vec(), body, b"e".to_vec()].concat()
        }
    }
}

/// A torrent of `info`, announced at `trackers`, and its info's bytes.
fn torrent(info: B, trackers: &[&str]) -> (Vec<u8>, Vec<u8>) {
    let raw = encode(&info);
    let mut top = vec![("info", info)];
    if let Some(first) = trackers.first() {
        top.push(("announce", s(first)));
        top.push((
            "announce-list",
            B::L(trackers.iter().map(|t| B::L(vec![s(t)])).collect()),
        ));
    }
    (encode(&B::D(top)), raw)
}

fn album_v1() -> B {
    B::D(vec![
        ("name", s("Marlo Venn - Lantern Weather")),
        ("piece length", B::I(16384)),
        ("pieces", B::S(vec![0; 20])),
        (
            "files",
            B::L(vec![
                B::D(vec![
                    ("length", B::I(300)),
                    ("path", path(&["01 Paper Comets.flac"])),
                ]),
                B::D(vec![
                    ("length", B::I(12)),
                    ("path", path(&[".pad", "12"])),
                    ("attr", s("p")),
                ]),
                B::D(vec![
                    ("length", B::I(200)),
                    ("path", path(&["Scans", "front.jpg"])),
                    ("path.utf-8", path(&["Scans", "Front.jpg"])),
                ]),
            ]),
        ),
    ])
}

#[test]
fn a_v1_torrent_is_named_by_the_sha1_of_its_info() {
    let (bytes, raw) = torrent(album_v1(), &["udp://tracker.example:1337/announce"]);
    let meta = Metainfo::read(&bytes).unwrap();
    assert_eq!(meta.v1.as_deref(), Some(hex(&Sha1::digest(&raw)).as_str()));
    assert_eq!(meta.v2, None);
    assert_eq!(meta.hash(), meta.v1.as_deref().unwrap());
    assert!(meta.fetchable());
    assert_eq!(meta.name, "Marlo Venn - Lantern Weather");
    assert!(!meta.private);
    assert_eq!(meta.trackers, ["udp://tracker.example:1337/announce"]);
    let files: Vec<(PathBuf, u64, usize)> = meta
        .files
        .iter()
        .map(|f| (f.path.clone(), f.length, f.index))
        .collect();
    assert_eq!(
        files,
        [
            (PathBuf::from("01 Paper Comets.flac"), 300, 1),
            (["Scans", "Front.jpg"].iter().collect(), 200, 3),
        ],
        "the padding file is no file of it, but keeps its place in the count"
    );
    assert_eq!(
        meta.key(&meta.files[0]).to_string(),
        format!("torrent:{}/01 Paper Comets.flac", meta.hash())
    );
}

#[test]
fn a_file_shares_its_end_pieces_with_its_neighbours_alone() {
    let file =
        |name: &str, length: i64| B::D(vec![("length", B::I(length)), ("path", path(&[name]))]);
    let info = B::D(vec![
        ("name", s("Lantern Weather")),
        ("piece length", B::I(100)),
        ("pieces", B::S(vec![0; 5 * 20])),
        (
            "files",
            B::L(vec![
                file("a.nfo", 150),
                file("b.flac", 200),
                file("c.jpg", 50),
                file("d.log", 10),
            ]),
        ),
    ]);
    let (bytes, _) = torrent(info, &[]);
    let meta = Metainfo::read(&bytes).unwrap();
    assert_eq!(meta.piece_length, 100);
    let offsets: Vec<u64> = meta.files.iter().map(|f| f.offset).collect();
    assert_eq!(offsets, [0, 150, 350, 400]);
    let song = [&meta.files[1]];
    let names: Vec<String> = sharing(&meta, &song)
        .iter()
        .map(|f| f.path.display().to_string())
        .collect();
    assert_eq!(names, ["a.nfo", "c.jpg"], "d.log starts a piece of its own");
}

#[test]
fn a_torrent_of_one_file_names_it_by_its_name() {
    let info = B::D(vec![
        ("name", s("Rooms of Salt.flac")),
        ("length", B::I(42)),
        ("piece length", B::I(16384)),
        ("pieces", B::S(vec![0; 20])),
        ("private", B::I(1)),
    ]);
    let (bytes, _) = torrent(info, &["https://tracker.example/a/announce"]);
    let meta = Metainfo::read(&bytes).unwrap();
    assert_eq!(meta.files.len(), 1);
    assert_eq!(meta.files[0].path, Path::new("Rooms of Salt.flac"));
    assert!(meta.private);
}

fn tree_file(length: i64, root: u8) -> B {
    B::D(vec![(
        "",
        B::D(vec![
            ("length", B::I(length)),
            ("pieces root", B::S(vec![root; 32])),
        ]),
    )])
}

#[test]
fn a_hybrid_is_named_by_its_v1_hash_and_keeps_its_v2_hash_and_roots() {
    let B::D(mut info) = album_v1() else {
        unreachable!()
    };
    info.push(("meta version", B::I(2)));
    info.push((
        "file tree",
        B::D(vec![
            ("01 Paper Comets.flac", tree_file(300, 0xab)),
            ("Scans", B::D(vec![("Front.jpg", tree_file(200, 0xcd))])),
        ]),
    ));
    let (bytes, raw) = torrent(B::D(info), &[]);
    let meta = Metainfo::read(&bytes).unwrap();
    assert_eq!(meta.v1.as_deref(), Some(hex(&Sha1::digest(&raw)).as_str()));
    assert_eq!(
        meta.v2.as_deref(),
        Some(hex(&Sha256::digest(&raw)).as_str())
    );
    assert_eq!(meta.hash().len(), V1_HEX);
    assert_eq!(meta.files[0].root, Some("ab".repeat(32)));
    assert_eq!(meta.files[1].root, Some("cd".repeat(32)));
}

#[test]
fn a_v2_torrent_is_named_by_its_v2_hash_and_no_v1_fetcher_takes_it() {
    let info = B::D(vec![
        ("name", s("The Glass Orchards")),
        ("meta version", B::I(2)),
        ("piece length", B::I(16384)),
        (
            "file tree",
            B::D(vec![
                ("b.flac", tree_file(5, 1)),
                ("a.flac", tree_file(7, 2)),
            ]),
        ),
    ]);
    let (bytes, raw) = torrent(info, &[]);
    let meta = Metainfo::read(&bytes).unwrap();
    assert_eq!(meta.v1, None);
    assert_eq!(meta.hash(), hex(&Sha256::digest(&raw)));
    assert!(!meta.fetchable());
    let names: Vec<&Path> = meta.files.iter().map(|f| f.path.as_path()).collect();
    assert_eq!(names, [Path::new("a.flac"), Path::new("b.flac")]);
    assert_eq!(meta.files[1].index, 2);
}

#[test]
fn a_v2_file_with_an_empty_path_refuses_it() {
    for tree in [
        tree_file(315, 1),
        B::D(vec![("", tree_file(5, 1)), ("a.flac", tree_file(7, 2))]),
    ] {
        let info = B::D(vec![
            ("name", s("Lantern Hours.flac")),
            ("meta version", B::I(2)),
            ("piece length", B::I(16384)),
            ("file tree", tree),
        ]);
        let (bytes, _) = torrent(info, &[]);
        let err = Metainfo::read(&bytes).map(|m| m.files).unwrap_err();
        assert!(err.to_string().contains("empty path"), "{err:#}");
    }
}

#[test]
fn a_path_leaving_the_torrent_refuses_it() {
    for parts in [
        &["..", "x.flac"][..],
        &["a/b.flac"],
        &["a\\b.flac"],
        &[""],
        &["."],
        &[".. ", "x.flac"],
        &["..."],
        &["Album\u{1b}]0;Lantern\u{7}", "x.flac"],
        &["x\u{9b}2J.flac"],
        &["x\0.flac"],
    ] {
        let info = B::D(vec![
            ("name", s("Album")),
            ("piece length", B::I(16384)),
            ("pieces", B::S(vec![0; 20])),
            (
                "files",
                B::L(vec![B::D(vec![("length", B::I(1)), ("path", path(parts))])]),
            ),
        ]);
        let (bytes, _) = torrent(info, &[]);
        assert!(Metainfo::read(&bytes).is_err(), "{parts:?}");
    }
}

#[test]
fn a_part_starting_as_a_drive_is_keyed_by_the_colon_s_lookalike() {
    let info = B::D(vec![
        ("name", s("C: The Remixes")),
        ("piece length", B::I(16384)),
        ("pieces", B::S(vec![0; 20])),
        (
            "files",
            B::L(vec![
                B::D(vec![("length", B::I(1)), ("path", path(&["a:b.flac"]))]),
                B::D(vec![
                    ("length", B::I(1)),
                    ("path", path(&["D:", "Act 1: Intro.flac"])),
                ]),
            ]),
        ),
    ]);
    let meta = Metainfo::read(&torrent(info, &[]).0).unwrap();
    assert_eq!(meta.name, "C: The Remixes");
    let keyed: Vec<&Path> = meta.files.iter().map(|f| f.path.as_path()).collect();
    assert_eq!(
        keyed,
        [
            PathBuf::from("a：b.flac"),
            ["D：", "Act 1: Intro.flac"].iter().collect()
        ]
    );
    assert_eq!(meta.files[0].named, ["a:b.flac"]);
    assert_eq!(
        meta.key(&meta.files[1]).to_string(),
        format!("torrent:{}/D：/Act 1: Intro.flac", meta.hash())
    );
    assert_eq!(
        stored(&meta.files[1].path),
        Path::new("D：").join("Act 1： Intro.flac")
    );
    let root = Path::new("from");
    assert_eq!(
        meta.files[0].named_in(root),
        cfg!(not(windows)).then(|| root.join("a:b.flac")),
        "a folder another client left is read by the torrent's names, but on Windows"
    );
}

#[test]
fn what_is_no_torrent_is_refused_without_panicking() {
    let deep = "l".repeat(10_000) + &"e".repeat(10_000);
    for bad in [
        &b""[..],
        b"de",
        b"d4:infoi1ee",
        b"d4:info",
        b"5:abc",
        b"i12",
        b"d4:infodee",
        deep.as_bytes(),
    ] {
        assert!(
            Metainfo::read(bad).is_err(),
            "{}",
            String::from_utf8_lossy(bad)
        );
    }
}

#[test]
fn a_magnet_link_names_its_torrent_by_hex_or_base32() {
    let hex = "0123456789abcdef0123456789abcdef01234567";
    let link = format!(
        "magnet:?xt=urn:btih:{}&dn=Lantern%20Weather&tr=udp%3A%2F%2Ftracker.example%3A1337",
        hex.to_uppercase()
    );
    let magnet = Magnet::parse(&link).unwrap();
    assert_eq!(magnet.hash(), hex);
    assert_eq!(magnet.name.as_deref(), Some("Lantern Weather"));
    assert_eq!(magnet.trackers, ["udp://tracker.example:1337"]);
    assert_eq!(Magnet::parse(&magnet.link()).unwrap(), magnet);
    let base32 = Magnet::parse("magnet:?xt=urn:btih:AERUKZ4JVPG66AJDIVTYTK6N54ASGRLH").unwrap();
    assert_eq!(base32.hash(), hex);
    let lower = Magnet::parse("magnet:?xt=urn:btih:aerukz4jvpg66ajdivtyTK6N54ASGRLH").unwrap();
    assert_eq!(lower.hash(), hex);
    for bad in [
        "AERUKZ4JVPG66AJDIVTYTK6N54ASGR==",
        "AERUKZ4JVPG66AJDIVTYTK6N54ASGRL1",
    ] {
        assert!(
            Magnet::parse(&format!("magnet:?xt=urn:btih:{bad}")).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn a_hybrid_magnet_link_carries_both_hashes() {
    let v1 = "1".repeat(40);
    let v2 = "2".repeat(64);
    let magnet = Magnet::parse(&format!("magnet:?xt=urn:btih:{v1}&xt=urn:btmh:1220{v2}")).unwrap();
    assert_eq!(magnet.v1.as_deref(), Some(v1.as_str()));
    assert_eq!(magnet.v2.as_deref(), Some(v2.as_str()));
    assert_eq!(magnet.hash(), v1);
    let v2_only = Magnet::parse(&format!("magnet:?xt=urn:btmh:1220{v2}")).unwrap();
    assert_eq!(v2_only.hash(), v2);
    for bad in [
        "https://example.org/x",
        "magnet:?dn=nothing",
        "magnet:?xt=urn:btih:abc",
        "magnet:?xt=urn:btmh:1114abcd",
    ] {
        assert!(Magnet::parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn a_file_is_kept_at_a_path_every_system_takes() {
    let kept = |p: &str| stored(&crate::relpath::from_portable(p));
    assert_eq!(
        kept("CD1/01 Paper Comets.flac"),
        Path::new("CD1").join("01 Paper Comets.flac")
    );
    assert_eq!(
        kept("Who? What: Where*.flac"),
        Path::new("Who？ What： Where＊.flac")
    );
    assert_eq!(kept(".hidden.flac"), Path::new("．hidden.flac"));
    assert_eq!(
        kept("Demos. /a.flac"),
        Path::new("Demos．\u{3000}").join("a.flac")
    );
    assert_eq!(kept("con.flac"), Path::new("con_.flac"));
}

#[test]
fn of_two_files_kept_at_one_place_the_first_is_taken() {
    let meta = Metainfo::read(&crate::testing::metainfo(
        "Marlo Venn - Paper Comets",
        &[
            "01 Lantern?.mp3",
            "01 Lantern？.mp3",
            "02 Wren.flac",
            "02 WREN.flac",
            "03 Ash.mp3",
        ],
    ))
    .unwrap();
    let taken: Vec<&Path> = selected(&meta).iter().map(|f| f.path.as_path()).collect();
    assert_eq!(
        taken,
        ["01 Lantern?.mp3", "02 Wren.flac", "03 Ash.mp3"].map(Path::new)
    );
    let lost: Vec<(&Path, &Path)> = shadowed(&meta)
        .iter()
        .map(|(lost, kept)| (lost.path.as_path(), kept.path.as_path()))
        .collect();
    assert_eq!(
        lost,
        [
            (Path::new("01 Lantern？.mp3"), Path::new("01 Lantern?.mp3")),
            (Path::new("02 WREN.flac"), Path::new("02 Wren.flac")),
        ]
    );
}

#[test]
fn of_two_files_keyed_alike_the_first_is_taken() {
    let meta = Metainfo::read(&crate::testing::metainfo(
        "Marlo Venn - Paper Comets",
        &["a:b.flac", "a：b.flac"],
    ))
    .unwrap();
    let taken: Vec<usize> = selected(&meta).iter().map(|f| f.index).collect();
    assert_eq!(taken, [1]);
    let lost: Vec<(usize, PathBuf)> = shadowed(&meta)
        .iter()
        .map(|(lost, kept)| (lost.index, kept.named_path()))
        .collect();
    assert_eq!(lost, [(2, PathBuf::from("a:b.flac"))]);
}

#[test]
fn a_file_checks_when_every_piece_it_spans_does() {
    let pieces: Vec<u8> = [&b"aaaabb"[..], b"bbcc"]
        .iter()
        .flat_map(|p| Sha1::digest(p).to_vec())
        .collect();
    let info = B::D(vec![
        ("name", s("Marlo Venn - Lantern Weather")),
        ("piece length", B::I(6)),
        ("pieces", B::S(pieces)),
        (
            "files",
            B::L(vec![
                B::D(vec![("length", B::I(4)), ("path", path(&["a.flac"]))]),
                B::D(vec![("length", B::I(4)), ("path", path(&["b.flac"]))]),
                B::D(vec![("length", B::I(2)), ("path", path(&["c.flac"]))]),
            ]),
        ),
    ]);
    let meta = Metainfo::read(&torrent(info, &[]).0).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let at = |f: &File| dir.path().join(f.index.to_string());
    let write = |n: usize, bytes: &[u8]| std::fs::write(dir.path().join(n.to_string()), bytes);
    let checked = || {
        meta.files
            .iter()
            .map(|f| checks(&meta, f, at))
            .collect::<Vec<_>>()
    };
    write(1, b"aaaa").unwrap();
    assert_eq!(
        checked(),
        [false, false, false],
        "b.flac's start is missing"
    );
    write(2, b"bbbb").unwrap();
    write(3, b"cX").unwrap();
    assert_eq!(checked(), [true, false, false]);
    write(3, b"cc").unwrap();
    assert_eq!(checked(), [true, true, true]);
}

#[test]
fn a_part_too_long_for_a_name_is_shortened_by_its_hash_and_keeps_its_extension() {
    let long = |c: &str| format!("{} Paper Comets.flac", c.repeat(120));
    let (a, b) = (
        stored(Path::new(&long("?"))),
        stored(Path::new(&long("夜"))),
    );
    for at in [&a, &b] {
        let name = at.to_str().unwrap();
        assert!(
            name.len() <= crate::store::PART_BYTES,
            "{} bytes: {name}",
            name.len()
        );
        assert_eq!(at.extension(), Some(std::ffi::OsStr::new("flac")), "{name}");
    }
    assert_ne!(a, b);
    assert_ne!(
        stored(Path::new(&long("？"))),
        a,
        "a lookalike's hash is its own"
    );
    assert_eq!(
        stored(Path::new("01 Paper Comets.flac")),
        Path::new("01 Paper Comets.flac")
    );
}

/// A v1 torrent of `files`, each a name and a length, in pieces of
/// `piece`, holding `hashes` piece hashes.
fn sized(files: &[(&str, i64)], piece: i64, hashes: usize) -> Vec<u8> {
    let list = files
        .iter()
        .map(|(name, length)| B::D(vec![("length", B::I(*length)), ("path", path(&[name]))]))
        .collect();
    let info = B::D(vec![
        ("name", s("The Glass Orchards")),
        ("piece length", B::I(piece)),
        ("pieces", B::S(vec![0; 20 * hashes])),
        ("files", B::L(list)),
    ]);
    torrent(info, &[]).0
}

/// A v2 torrent of files of `lengths`, in pieces of `piece`.
fn sized_v2(lengths: &[i64], piece: i64) -> Vec<u8> {
    let tree = lengths
        .iter()
        .zip(["a.flac", "b.flac", "c.flac"])
        .map(|(length, name)| (name, tree_file(*length, 1)))
        .collect();
    let info = B::D(vec![
        ("name", s("The Glass Orchards")),
        ("meta version", B::I(2)),
        ("piece length", B::I(piece)),
        ("file tree", B::D(tree)),
    ]);
    torrent(info, &[]).0
}

#[test]
fn a_piece_or_a_torrent_too_long_to_be_real_refuses_it_unread() {
    let huge = 1 << 42;
    assert!(Metainfo::read(&sized(&[("a.flac", huge)], huge, 1)).is_err());
    let most = i64::MAX;
    let three = [("a.flac", most), ("b.flac", most), ("c.flac", most)];
    assert!(Metainfo::read(&sized(&three, 16384, 1)).is_err());
    assert!(Metainfo::read(&sized(&[("a.flac", 1 << 48)], 1 << 28, 1)).is_err());
    for piece in [0, -1, 1 << 30] {
        assert!(
            Metainfo::read(&sized(&[("a.flac", 10)], piece, 1)).is_err(),
            "{piece}"
        );
    }
    assert!(Metainfo::read(&sized_v2(&[most, most, most], 16384)).is_err());
    assert!(Metainfo::read(&sized_v2(&[most, most], most)).is_err());
    assert!(
        Metainfo::read(&sized_v2(&[10], 16383)).is_err(),
        "below 16 KiB"
    );
    assert!(
        Metainfo::read(&sized_v2(&[10], 3 << 14)).is_err(),
        "no power of two"
    );
    assert!(Metainfo::read(&sized_v2(&[10, 10], 1 << 15)).is_ok());
}

#[test]
fn a_v1_torrent_holds_a_hash_for_each_piece_its_files_span() {
    let files = [("a.flac", 150), ("b.flac", 100)];
    assert!(Metainfo::read(&sized(&files, 100, 3)).is_ok());
    for hashes in [0, 2, 4] {
        assert!(
            Metainfo::read(&sized(&files, 100, hashes)).is_err(),
            "{hashes}"
        );
    }
}

#[test]
fn a_name_with_a_colon_past_its_start_is_a_plain_name() {
    let meta = Metainfo::read(&crate::testing::metainfo(
        "Marlo Venn: Lantern Weather",
        &["Act 1: Paper Comets.flac", "1:2.flac", "...x.flac"],
    ))
    .unwrap();
    assert_eq!(meta.name, "Marlo Venn: Lantern Weather");
    assert_eq!(meta.files.len(), 3);
}

#[test]
fn a_piece_longer_than_a_read_is_checked_a_chunk_at_a_time() {
    let piece = CHECK_CHUNK * 3;
    let song: Vec<u8> = (0..CHECK_CHUNK * 2 + 5).map(|i| (i % 251) as u8).collect();
    let pad = piece - song.len();
    let tail = b"tail".to_vec();
    let whole: Vec<u8> = [song.clone(), vec![0; pad], tail.clone(), vec![0; 6]].concat();
    let pieces: Vec<u8> = whole
        .chunks(piece)
        .flat_map(|p| Sha1::digest(p).to_vec())
        .collect();
    let entry = |name: &str, length: usize, padding: bool| {
        let mut e = vec![
            ("length", B::I(i64::try_from(length).unwrap())),
            ("path", path(&[name])),
        ];
        if padding {
            e.push(("attr", s("p")));
        }
        B::D(e)
    };
    let info = B::D(vec![
        ("name", s("Marlo Venn - Lantern Weather")),
        ("piece length", B::I(i64::try_from(piece).unwrap())),
        ("pieces", B::S(pieces)),
        (
            "files",
            B::L(vec![
                entry("a.flac", song.len(), false),
                entry("pad0", pad, true),
                entry("b.flac", tail.len(), false),
                entry("pad1", 6, true),
            ]),
        ),
    ]);
    let meta = Metainfo::read(&torrent(info, &[]).0).unwrap();
    assert_eq!(meta.total, whole.len() as u64);
    let dir = tempfile::tempdir().unwrap();
    let at = |f: &File| dir.path().join(f.index.to_string());
    std::fs::write(dir.path().join("1"), &song).unwrap();
    std::fs::write(dir.path().join("3"), &tail).unwrap();
    assert!(checks(&meta, &meta.files[0], at));
    assert!(
        checks(&meta, &meta.files[1], at),
        "its piece ends in padding"
    );
    let mut damaged = song;
    damaged[CHECK_CHUNK + 7] ^= 1;
    std::fs::write(dir.path().join("1"), &damaged).unwrap();
    assert!(!checks(&meta, &meta.files[0], at));
}

#[test]
fn a_folder_another_client_left_is_read_in_the_spelling_it_holds() {
    let decomposed = "Lante\u{301}rn Weather";
    let composed = "Lant\u{e9}rn Weather";
    let info = B::D(vec![
        ("name", s(decomposed)),
        ("piece length", B::I(16384)),
        ("pieces", B::S(vec![0; 20])),
        (
            "files",
            B::L(vec![B::D(vec![
                ("length", B::I(1)),
                ("path", path(&["Pape\u{301}r Comets.flac"])),
            ])]),
        ),
    ]);
    let meta = Metainfo::read(&torrent(info, &[]).0).unwrap();
    assert_eq!(meta.name, composed, "a name shown and keyed is in NFC");
    assert_eq!(meta.files[0].path, Path::new("Pap\u{e9}r Comets.flac"));
    assert_eq!(meta.files[0].named, ["Pape\u{301}r Comets.flac"]);
    if cfg!(windows) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join(decomposed);
    let file = folder.join("Pape\u{301}r Comets.flac");
    std::fs::create_dir_all(&file).unwrap();
    assert_eq!(meta.folder_in(dir.path()), Some(folder.clone()));
    assert_eq!(meta.files[0].named_in(&folder), Some(file.clone()));
    // Where a filesystem keeps names as given, the composed one is apart.
    std::fs::create_dir_all(folder.join("Pap\u{e9}r Comets.flac")).unwrap();
    assert_eq!(meta.files[0].named_in(&folder), Some(file));

    let other = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(other.path().join(composed).join("Pap\u{e9}r Comets.flac")).unwrap();
    let found = meta.folder_in(other.path()).unwrap();
    assert!(found.is_dir(), "{}", found.display());
    let at = meta.files[0].named_in(&found).unwrap();
    assert!(at.exists(), "a client that composed the names is read too");
}

#[test]
fn a_piece_many_files_share_is_read_once() {
    const MANY: usize = 200;
    let names: Vec<String> = (0..MANY).map(|n| format!("{n:03}.flac")).collect();
    let info = B::D(vec![
        ("name", s("The Glass Orchards")),
        ("piece length", B::I(1 << 20)),
        (
            "pieces",
            B::S(Sha1::digest("song".repeat(MANY).as_bytes()).to_vec()),
        ),
        (
            "files",
            B::L(
                (names.iter())
                    .map(|n| B::D(vec![("length", B::I(4)), ("path", path(&[n]))]))
                    .collect(),
            ),
        ),
    ]);
    let meta = Metainfo::read(&torrent(info, &[]).0).unwrap();
    let dir = tempfile::tempdir().unwrap();
    for f in &meta.files {
        std::fs::write(dir.path().join(f.index.to_string()), "song").unwrap();
    }
    let opened = std::cell::Cell::new(0);
    let at = |f: &File| {
        opened.set(opened.get() + 1);
        dir.path().join(f.index.to_string())
    };
    let files: Vec<&File> = meta.files.iter().collect();
    assert_eq!(whole(&meta, &files, at), [true; MANY]);
    assert_eq!(
        opened.get(),
        MANY,
        "each file opened once for their one piece"
    );
}

#[test]
fn a_torrent_of_more_values_than_any_real_one_holds_is_refused() {
    let (bytes, _) = torrent(album_v1(), &[]);
    let with = |values: usize| {
        let mut crafted = bytes[..bytes.len() - 1].to_vec();
        crafted.extend(b"1:xl");
        crafted.extend(b"0:".repeat(values));
        crafted.extend(b"ee");
        Metainfo::read(&crafted)
    };
    assert!(with(1000).is_ok());
    let refused = format!("{:#}", with(3_000_000).unwrap_err());
    assert!(refused.contains("more values"), "{refused}");
}

#[test]
fn a_magnet_link_s_name_starts_no_line_in_what_its_fetcher_says() {
    let hash = "a".repeat(40);
    let sly = format!("magnet:?xt=urn:btih:{hash}&dn=Glass%0A000001%7COK%20%20%7Cx");
    let magnet = Magnet::parse(&sly).unwrap();
    assert_eq!(magnet.link(), format!("magnet:?xt=urn:btih:{hash}"));
    let plain = format!("magnet:?xt=urn:btih:{hash}&dn=The%20Glass%20Orchards");
    assert_eq!(Magnet::parse(&plain).unwrap().link(), plain);
}

#[test]
fn a_magnet_link_refused_is_said_on_one_line() {
    for sly in [
        "magnet:?xt=urn:btih:x%0AAll%20done",
        "magnet:?xt=urn:btmh:x%0AAll%20done",
    ] {
        let said = format!("{:#}", Magnet::parse(sly).unwrap_err());
        assert_eq!(said.lines().count(), 1, "{said}");
    }
}

#[test]
fn a_name_or_path_longer_than_any_system_takes_refuses_the_torrent() {
    let named = |name: &str, parts: &[&str]| {
        let info = B::D(vec![
            ("name", s(name)),
            ("piece length", B::I(16384)),
            ("pieces", B::S(vec![0; 20])),
            (
                "files",
                B::L(vec![B::D(vec![("length", B::I(1)), ("path", path(parts))])]),
            ),
        ]);
        Metainfo::read(&torrent(info, &[]).0)
    };
    let long = "x".repeat(5000);
    let deep = ["Lantern Weather"; 300];
    assert!(named("The Glass Orchards", &["a.flac"]).is_ok());
    assert!(named(&"x".repeat(300), &deep[..100]).is_ok());
    for refused in [
        named(&long, &["a.flac"]),
        named("The Glass Orchards", &[&long]),
        named("The Glass Orchards", &deep),
    ] {
        let said = format!("{:#}", refused.unwrap_err());
        assert!(said.len() < 200, "{said}");
    }
    let tree = B::D(vec![(&*long.leak(), tree_file(1, 1))]);
    let info = B::D(vec![
        ("name", s("The Glass Orchards")),
        ("meta version", B::I(2)),
        ("piece length", B::I(16384)),
        ("file tree", tree),
    ]);
    assert!(Metainfo::read(&torrent(info, &[]).0).is_err());
    let link = format!(
        "magnet:?xt=urn:btih:{}&dn={}",
        "a".repeat(40),
        "x".repeat(5000)
    );
    assert_eq!(Magnet::parse(&link).unwrap().name, None);
}

#[test]
fn a_dictionary_naming_a_key_twice_refuses_the_torrent() {
    let twice = |outer: bool| {
        let other = B::D(vec![("name", s("Rooms of Salt"))]);
        let mut top = vec![("info", album_v1())];
        if outer {
            top.push(("info", other));
        } else {
            top.push(("x", B::L(vec![B::D(vec![("a", B::I(1)), ("a", B::I(2))])])));
        }
        Metainfo::read(&encode(&B::D(top)))
    };
    for refused in [twice(true), twice(false)] {
        let said = format!("{:#}", refused.unwrap_err());
        assert!(said.contains("twice"), "{said}");
    }
    let raw = encode(&album_v1());
    let unsorted = [b"d4:info".to_vec(), raw, b"1:ai1e4:datai1ee".to_vec()].concat();
    assert!(Metainfo::read(&unsorted).is_ok(), "out of order is read");
}

#[test]
fn a_torrent_s_trackers_are_kept_to_what_a_real_one_names() {
    let named = |n: usize| -> Vec<String> {
        (0..n)
            .map(|n| format!("udp://tracker{n}.example:1337/announce"))
            .collect()
    };
    let read = |trackers: &[String]| {
        let trackers: Vec<&str> = trackers.iter().map(String::as_str).collect();
        let of_file = Metainfo::read(&torrent(album_v1(), &trackers).0).unwrap();
        let link = format!(
            "magnet:?xt=urn:btih:{}&tr={}",
            "a".repeat(40),
            trackers.join("&tr=")
        );
        assert_eq!(Magnet::parse(&link).unwrap().trackers, of_file.trackers);
        of_file.trackers
    };
    assert_eq!(read(&named(200)), named(200));
    assert_eq!(read(&named(5000)), named(MOST_TRACKERS));
    let long = format!("udp://{}.example/", "x".repeat(5000));
    assert_eq!(
        read(&[long, "udp://tracker.example:1".into()]),
        ["udp://tracker.example:1"]
    );
}

#[test]
fn a_magnet_link_refused_is_said_without_its_trackers() {
    let hash = "a".repeat(40);
    for (link, shown) in [
        (
            "magnet:?tr=https://t.example/k3y/announce&xt=urn:btih:x&dn=Glass".to_string(),
            "magnet:?xt=urn:btih:x&dn=Glass",
        ),
        (
            "magnet:?dn=Glass&tr.1=https%3A%2F%2Ft.example%2Fk3y&x.pe=192.0.2.1:1".to_string(),
            "magnet:?dn=Glass&x.pe=192.0.2.1:1",
        ),
        (
            format!("Magnet:?xt=urn:btih:{hash}&TR=https://t.example/k3y"),
            &format!("Magnet:?xt=urn:btih:{hash}"),
        ),
    ] {
        let said = format!("{:#}", Magnet::parse(&link).unwrap_err());
        assert!(said.contains(shown), "{said}");
        assert!(!said.contains("k3y"), "{said}");
    }
}
