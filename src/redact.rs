//! The song list with the secrets it holds replaced by [`PLACEHOLDER`],
//! for `export --redact` to hand on: every other byte, comments and
//! formatting included, stays as written, so the list still reads and
//! says where a secret was. A setting commented out keeps the secret it
//! held, so each comment is read for the same ones, word by word, as it
//! need not be TOML; one told in a comment's own prose stays.
//!
//! | Where | Replaced |
//! |---|---|
//! | `[providers.*] key` | The key |
//! | `[ytdlp] args` | The value of each option in [`YTDLP`] |
//! | `[ytdlp] extractor_args`, and `--extractor-args` in `args` | Each argument that holds a token, a password or a session, as `po_token` |
//! | `--downloader-args`, `--postprocessor-args` and their other names in `args` | The same options of either program, given to the program yt-dlp runs |
//! | `[torrent] args` | The value of each option in [`ARIA2C`] |
//! | `[torrents.*] trackers` | All after each tracker's host, where a passkey may be |
//! | Every string | The user name and password in an address, as `https://user:pass@host`, each value of its query or fragment named as a secret is, as `?token=` or `&client=`, and each tracker of a magnet link |
//!
//! The options are the ones a trace hides, read from one table
//! ([`crate::runner::YTDLP_SECRET`], [`crate::runner::ARIA2C_SECRET`]),
//! so the two never disagree; the trust prompt ([`crate::trust`]) hides
//! a setting's secrets through [`words`], [`text`] and [`extractor`].
//! An option's value is replaced given apart (`--password x`), joined by
//! `=` (`--password=x`), or, for a short option, joined on (`-px`), its
//! name whole or given as the programs take it, by its start or among
//! other short ones ([`crate::runner::secret_option`]). A
//! header keeps its field's name, so `--add-header Cookie:x` says which
//! header was sent. An address an
//! option takes, as a proxy or a tracker, keeps its scheme and host
//! alone, with or without a scheme, as `user:pass@proxy:3128`: a
//! tracker's passkey may be in its path. A path is no secret: `--cookies`
//! and `--load-cookies` name a file the export does not hold, and
//! `--netrc-cmd` a command that prints one. A hook's or a program's own
//! options are not known, so of their words only an address's
//! credentials and query can be told apart; any other secret in them
//! stays, which the docs say.

use std::sync::LazyLock;

use anyhow::{Context, Result};
use regex::{Captures, Match, Regex};
use toml_edit::{DocumentMut, Item, TableLike, Value};

/// What a secret is replaced by.
pub const PLACEHOLDER: &str = "<redacted>";

pub use crate::runner::Takes;
use crate::runner::{
    ARIA2C_SECRET as ARIA2C, YTDLP_SECRET as YTDLP, extractor_secret, secret_option,
};

/// `text`, a song list, with each secret replaced, and how many were.
pub fn redact(text: &str) -> Result<(String, usize)> {
    let mut doc: DocumentMut = text
        .trim_start_matches('\u{feff}')
        .parse()
        .context("the song list is not valid TOML")?;
    let mut n = 0;
    if let Some(ytdlp) = table(&mut doc, "ytdlp") {
        n += options(ytdlp.get_mut("args"), &mut |words| {
            redact_words(words, YTDLP) + handed_on(words)
        });
        if let Some(by) = ytdlp
            .get_mut("extractor_args")
            .and_then(Item::as_table_like_mut)
        {
            for (_, args) in by.iter_mut() {
                n += strings(args, &mut extractor_args);
            }
        }
    }
    if let Some(torrent) = table(&mut doc, "torrent") {
        n += options(torrent.get_mut("args"), &mut |words| {
            redact_words(words, ARIA2C)
        });
    }
    if let Some(providers) = table(&mut doc, "providers") {
        for (_, provider) in providers.iter_mut() {
            if let Some(key) = provider.as_table_like_mut().and_then(|p| p.get_mut("key")) {
                n += strings(key, &mut |s| {
                    *s = PLACEHOLDER.into();
                    1
                });
            }
        }
    }
    if let Some(torrents) = table(&mut doc, "torrents") {
        for (_, torrent) in torrents.iter_mut() {
            if let Some(trackers) = torrent
                .as_table_like_mut()
                .and_then(|t| t.get_mut("trackers"))
            {
                n += strings(trackers, &mut address_value);
            }
        }
    }
    // Every string, as a secret's shape is the same wherever it is.
    for (_, item) in doc.iter_mut() {
        n += strings(item, &mut address);
    }
    let (text, commented) = comments(&doc.to_string());
    Ok((text, n + commented))
}

/// `words`, a program's arguments, with each value of `known`'s options,
/// and each address's credentials, replaced.
#[must_use]
pub fn words(words: &[String], known: &[(&str, Takes)]) -> Vec<String> {
    let mut words = words.to_vec();
    redact_words(&mut words, known);
    words
}

/// `text`, an address or a word, with its credentials and secret query
/// values replaced.
#[must_use]
pub fn text(text: &str) -> String {
    let mut text = text.to_string();
    address(&mut text);
    text
}

/// `text`, yt-dlp's extractor arguments, with each secret one's value
/// and each address's credentials replaced.
#[must_use]
pub fn extractor(text: &str) -> String {
    let mut text = text.to_string();
    extractor_args(&mut text);
    address(&mut text);
    text
}

fn table<'a>(doc: &'a mut DocumentMut, name: &str) -> Option<&'a mut dyn TableLike> {
    doc.get_mut(name).and_then(Item::as_table_like_mut)
}

/// Apply `f` to every string in `item`, each one changed written back
/// where it was; the sum of what `f` returns.
fn strings(item: &mut Item, f: &mut dyn FnMut(&mut String) -> usize) -> usize {
    match item {
        Item::Value(v) => value_strings(v, f),
        Item::Table(t) => t.iter_mut().map(|(_, i)| strings(i, f)).sum(),
        Item::ArrayOfTables(a) => a
            .iter_mut()
            .flat_map(toml_edit::Table::iter_mut)
            .map(|(_, i)| strings(i, f))
            .sum(),
        Item::None => 0,
    }
}

fn value_strings(v: &mut Value, f: &mut dyn FnMut(&mut String) -> usize) -> usize {
    match v {
        Value::String(s) => {
            let mut text = s.value().clone();
            let n = f(&mut text);
            if text != *s.value() {
                let decor = s.decor().clone();
                *s = toml_edit::Formatted::new(text);
                *s.decor_mut() = decor;
            }
            n
        }
        Value::Array(a) => a.iter_mut().map(|v| value_strings(v, f)).sum(),
        Value::InlineTable(t) => t.iter_mut().map(|(_, v)| value_strings(v, f)).sum(),
        _ => 0,
    }
}

/// Apply `f` to the arguments `item` lists, each one changed written back
/// where it was; what `f` returns.
fn options(item: Option<&mut Item>, f: &mut dyn FnMut(&mut [String]) -> usize) -> usize {
    let Some(array) = item.and_then(Item::as_array_mut) else {
        return 0;
    };
    let mut words: Vec<String> = array
        .iter()
        .map(|v| v.as_str().unwrap_or_default().to_string())
        .collect();
    let n = f(&mut words);
    for (v, word) in array.iter_mut().zip(words) {
        if v.as_str().is_some_and(|s| s != word) {
            value_strings(v, &mut |s| {
                s.clone_from(&word);
                0
            });
        }
    }
    n
}

/// `words` with each value of `known`'s options, and each address's
/// credentials, replaced; how many were.
fn redact_words(words: &mut [String], known: &[(&str, Takes)]) -> usize {
    let mut n = 0;
    let mut i = 0;
    while i < words.len() {
        n += address(&mut words[i]);
        let given = secret_option(&words[i], known)
            .map(|(_, takes, value)| (takes, value.map(str::to_string)));
        match given {
            Some((takes, Some(mut value))) => {
                let at = words[i].len() - value.len();
                n += redact_value(takes, &mut value);
                words[i].replace_range(at.., &value);
            }
            Some((takes, None)) => {
                if let Some(next) = words.get_mut(i + 1) {
                    n += redact_value(takes, next);
                    i += 1;
                }
            }
            None => {}
        }
        i += 1;
    }
    n
}

/// `words`, yt-dlp's arguments, with the secrets in those it hands on to
/// a program it runs, as `--downloader-args aria2c:--http-passwd=x`,
/// replaced; how many were.
fn handed_on(words: &mut [String]) -> usize {
    const HANDS_ON: [(&str, Takes); 4] = [
        ("--downloader-args", Takes::Secret),
        ("--external-downloader-args", Takes::Secret),
        ("--postprocessor-args", Takes::Secret),
        ("--ppa", Takes::Secret),
    ];
    let mut n = 0;
    for i in 0..words.len() {
        let Some((_, _, joined)) = secret_option(&words[i], &HANDS_ON) else {
            continue;
        };
        let (i, start) = joined.map_or((i + 1, 0), |args| (i, words[i].len() - args.len()));
        let Some(word) = words.get_mut(i) else {
            continue;
        };
        // The program's name, as `aria2c:`, and not an address's scheme.
        let name = word[start..].split(':').next().unwrap_or_default().len();
        let named = word[start..][name..].starts_with(':')
            && word[start..][..name]
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "_+-".contains(c));
        let mut args = word.split_off(start + if named { name + 1 } else { 0 });
        n += loosely(&mut args);
        word.push_str(&args);
    }
    n
}

/// `value`, given to an option that `takes` it, with its secret
/// replaced; how many were.
fn redact_value(takes: Takes, value: &mut String) -> usize {
    match takes {
        Takes::Secret => *value = PLACEHOLDER.into(),
        Takes::Header => {
            *value = match value.split_once(':') {
                Some((field, _)) => format!("{field}:{PLACEHOLDER}"),
                None => PLACEHOLDER.into(),
            };
        }
        Takes::ExtractorArgs => {
            let Some((extractor, args)) = value.split_once(':') else {
                return 0;
            };
            let mut args = args.to_string();
            let n = extractor_args(&mut args);
            *value = format!("{extractor}:{args}");
            return n;
        }
        Takes::Address => return address_value(value),
    }
    1
}

/// `value`, addresses split by `,` as aria2c's `--bt-tracker` takes
/// them, each with its login and all after its host replaced, with or
/// without a scheme: a tracker's passkey may be in its path. How many
/// were.
fn address_value(value: &mut String) -> usize {
    let mut addresses: Vec<String> = Vec::new();
    for part in value.split(',') {
        match addresses.last_mut() {
            // A comma of the address before, as in its password.
            Some(before) if !part.contains("://") => {
                before.push(',');
                before.push_str(part);
            }
            _ => addresses.push(part.to_string()),
        }
    }
    let mut n = 0;
    let parts: Vec<String> = addresses
        .iter()
        .map(|part| {
            let (scheme, rest) = match part.find("://") {
                Some(at) => part.split_at(at + 3),
                None => ("", part.as_str()),
            };
            let (login, rest) = match rest.rsplit_once('@') {
                Some((login, rest)) if !login.contains('/') => (Some(login), rest),
                _ => (None, rest),
            };
            let (host, after) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
            let login = login.filter(|l| *l != PLACEHOLDER);
            let after = (!after.is_empty() && after != format!("/{PLACEHOLDER}")).then_some(after);
            if login.is_some() || after.is_some() {
                n += 1;
            }
            let login = if login.is_some() || rest.len() < part.len() - scheme.len() {
                format!("{PLACEHOLDER}@")
            } else {
                String::new()
            };
            let after = if after.is_some() || rest.len() > host.len() {
                format!("/{PLACEHOLDER}")
            } else {
                String::new()
            };
            format!("{scheme}{login}{host}{after}")
        })
        .collect();
    *value = parts.join(",");
    n
}

/// yt-dlp's extractor arguments, `key=value` pairs split by `;`, with
/// each secret one's value replaced.
fn extractor_args(text: &mut String) -> usize {
    let mut n = 0;
    let parts: Vec<String> = text
        .split(';')
        .map(|part| match part.split_once('=') {
            Some((key, value)) if extractor_secret(key) => {
                n += usize::from(value != PLACEHOLDER);
                format!("{key}={PLACEHOLDER}")
            }
            _ => part.to_string(),
        })
        .collect();
    *text = parts.join(";");
    n
}

/// `word` with each address's user name and password replaced, and the
/// value of each parameter of its query or fragment named as a secret
/// is, as `?token=` or `&client=`, or a magnet link's tracker; how many
/// were. A password may hold an `@`: the last before the path ends it.
fn address(word: &mut String) -> usize {
    static CREDENTIALS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"([A-Za-z][A-Za-z0-9+.-]*://)([^/?#\s]+)@").expect("valid"));
    static QUERY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?ix)([?&;\#](?:
                [a-z0-9_.-]*(?:token|key|secret|passw(?:or)?d|pass|pwd|auth|session|session_?id|sessid
                    |sig|signature|credentials?|cookie|jwt|login|username)
                |client|client_id|uid|sid|tr(?:\.[0-9]+)?
            )=)([^&\#\s]*)",
        )
        .expect("valid")
    });
    let mut n = 0;
    let replaced = CREDENTIALS.replace_all(word, |c: &Captures<'_>| {
        if &c[2] != PLACEHOLDER {
            n += 1;
        }
        format!("{}{PLACEHOLDER}@", &c[1])
    });
    let replaced = QUERY.replace_all(&replaced, |c: &Captures<'_>| {
        if &c[2] != PLACEHOLDER {
            n += 1;
        }
        format!("{}{PLACEHOLDER}", &c[1])
    });
    if n > 0 {
        *word = replaced.into_owned();
    }
    n
}

/// `text`, a song list, with each secret its comments hold replaced, and
/// how many were. Comments on lines one after another are read as one, as
/// a list commented out runs over several.
fn comments(text: &str) -> (String, usize) {
    static PIECES: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r#"(?s)"""(?:\\.|[^\\])*?"{3,5}|'''.*?'{3,5}|"(?:\\.|[^"\\])*"|'[^']*'|#[^\n]*(?:\s*\n\s*#[^\n]*)*"#,
        )
        .expect("valid")
    });
    let mut n = 0;
    let replaced = PIECES.replace_all(text, |c: &Captures<'_>| {
        let mut piece = c[0].to_string();
        if piece.starts_with('#') {
            n += comment(&mut piece);
        }
        piece
    });
    (replaced.into_owned(), n)
}

/// A comment's `text` with the secrets of a setting commented out in it
/// replaced, as the setting's own are: [`loosely`], and a `key = "..."`;
/// how many were.
fn comment(text: &mut String) -> usize {
    static KEY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"([\w.-]*)\b(key\s*=\s*)("[^"\n]+"|'[^'\n]+')"#).expect("valid")
    });
    let mut n = loosely(text);
    let keyless = KEY.replace_all(text, |c: &Captures<'_>| {
        // A song's musical key is no secret.
        if c[1].ends_with("tags.") {
            return c[0].to_string();
        }
        n += 1;
        format!("{}{}\"{PLACEHOLDER}\"", &c[1], &c[2])
    });
    *text = keyless.into_owned();
    n
}

/// `text`, which need not read as TOML or as a command line, with the
/// secrets among its words replaced; how many were. The words are taken
/// as they come, quoted or not: an option of either program with its
/// value, an extractor's arguments, a tracker, and any other address.
fn loosely(text: &mut String) -> usize {
    static WORDS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#""((?:\\.|[^"\\\n])*)"|'([^'\n]*)'|([^\s,\[\]{}"'#][^\s,\[\]{}]*)"#)
            .expect("valid")
    });
    let found: Vec<Match<'_>> = WORDS
        .captures_iter(text)
        .filter_map(|c| c.iter().skip(1).flatten().next())
        .collect();
    let mut words: Vec<String> = found.iter().map(|m| m.as_str().to_string()).collect();
    let known: Vec<(&str, Takes)> = [YTDLP, ARIA2C].concat();
    let mut n = redact_words(&mut words, &known) + handed_on(&mut words);
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (was, mut word) in found.iter().zip(words) {
        n += extractor_args(&mut word);
        if word.contains("://") && word.contains("/announce") {
            n += address_value(&mut word);
        }
        out.push_str(&text[at..was.start()]);
        out.push_str(&word);
        at = was.end();
    }
    out.push_str(&text[at..]);
    *text = out;
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `line`'s words, split at spaces, as `known`'s arguments redacted.
    fn args(line: &str, known: &[(&str, Takes)]) -> (String, usize) {
        let mut words: Vec<String> = line.split(' ').map(String::from).collect();
        let n = redact_words(&mut words, known);
        (words.join(" "), n)
    }

    #[test]
    fn yt_dlp_s_logins_headers_and_tokens_are_redacted_apart_joined_and_short() {
        let given = "--username marlo --password=hunter2 -psecret -u venn --video-password v \
                     --ap-password=b -2 123456 --no-progress";
        let want = "--username <redacted> --password=<redacted> -p<redacted> -u <redacted> \
                    --video-password <redacted> --ap-password=<redacted> -2 <redacted> \
                    --no-progress";
        assert_eq!(args(given, YTDLP), (want.to_string(), 7));
        let given = "--add-header Cookie:session=1 --add-headers=Authorization:Bearer_x \
                     --cookies /home/someone/cookies.txt --netrc-cmd pass";
        let want = "--add-header Cookie:<redacted> --add-headers=Authorization:<redacted> \
                    --cookies /home/someone/cookies.txt --netrc-cmd pass";
        assert_eq!(args(given, YTDLP), (want.to_string(), 2));
        let given = "--extractor-args youtube:po_token=xyz;skip=dash \
                     --extractor-args=youtube:player_skip=js";
        let want = "--extractor-args youtube:po_token=<redacted>;skip=dash \
                    --extractor-args=youtube:player_skip=js";
        assert_eq!(args(given, YTDLP), (want.to_string(), 1));
        let mut text = "po_token=web.gvs+AAAA;player_client=web;visitor_data=CgtB".to_string();
        assert_eq!(extractor_args(&mut text), 2);
        assert_eq!(
            text,
            "po_token=<redacted>;player_client=web;visitor_data=<redacted>"
        );
    }

    #[test]
    fn aria2c_s_logins_secrets_and_headers_are_redacted() {
        let given = "--http-user=marlo --http-passwd p --ftp-user f --ftp-passwd=q \
                     --rpc-secret=s --rpc-user r --rpc-passwd=t --header=X-Key:abc \
                     --max-upload-limit=50K";
        let want = "--http-user=<redacted> --http-passwd <redacted> --ftp-user <redacted> \
                    --ftp-passwd=<redacted> --rpc-secret=<redacted> --rpc-user <redacted> \
                    --rpc-passwd=<redacted> --header=X-Key:<redacted> --max-upload-limit=50K";
        assert_eq!(args(given, ARIA2C), (want.to_string(), 8));
    }

    #[test]
    fn an_address_loses_its_credentials_only() {
        let given = "--proxy=socks5://marlo:pw@proxy.example:1080/x https://tunes.example/a@b";
        let want = "--proxy=socks5://<redacted>@proxy.example:1080/<redacted> \
                    https://tunes.example/a@b";
        assert_eq!(args(given, YTDLP), (want.to_string(), 2));
    }

    /// A song list with a marked secret in each form a secret takes.
    const CANARIES: &str = r#"version = 4
[ytdlp]
args = ["--username", "canary01", "--password=canary02", "-pcanary03",
        "--proxy", "canary04:pw@proxy.example:3128", "--add-header", "X-Key:canary05",
        "--extractor-args", "youtube:po_token=canary06",
        "--geo-verification-proxy=https://canary07@geo.example"]
extractor_args = { youtube = "data_sync_id=canary08;player_client=web" }

[torrent]
args = ["--bt-tracker=https://tracker.example/announce?passkey=canary09",
        "--bt-tracker", "https://tracker.example/canary10/announce",
        "--all-proxy=marlo:canary11@proxy.example:3128", "--http-passwd", "canary12",
        "--http-proxy", "http://canary13:x@proxy.example"]

[providers.acoustid]
key = "canary14"
url = "https://aid.example/v2?client=canary15&format=json"

[[hook]]
on = "changed"
run = ["curl", "https://hooks.example/ping?token=canary16",
       "https://marlo:canary17@hooks.example/"]
"#;

    #[test]
    fn an_address_an_option_takes_keeps_its_scheme_and_host() {
        let cases = [
            (
                "https://tracker.example/announce?passkey=x",
                "https://tracker.example/<redacted>",
                1,
            ),
            (
                "marlo:pw@proxy.example:3128",
                "<redacted>@proxy.example:3128",
                1,
            ),
            ("proxy.example:3128", "proxy.example:3128", 0),
            (
                "https://tracker.example/a@b",
                "https://tracker.example/<redacted>",
                1,
            ),
            (
                "udp://a.example:80/x,udp://b.example:80",
                "udp://a.example:80/<redacted>,udp://b.example:80",
                1,
            ),
        ];
        for (given, want, n) in cases {
            let mut value = given.to_string();
            assert_eq!(address_value(&mut value), n, "{given}");
            assert_eq!(value, want, "{given}");
            assert_eq!(address_value(&mut value), 0, "again: {given}");
            assert_eq!(value, want, "again: {given}");
        }
    }

    #[test]
    fn no_secret_of_any_form_is_left() {
        let (text, n) = redact(CANARIES).unwrap();
        assert!(!text.contains("canary"), "{text}");
        assert!(n >= 17, "{n}: {text}");
        assert!(
            text.contains("proxy.example:3128"),
            "the host stays: {text}"
        );
        assert!(text.contains("format=json"), "{text}");
    }

    #[test]
    fn an_option_given_by_its_start_or_in_a_bundle_is_redacted() {
        let cases = [
            ("--passw hunter2", "--passw <redacted>", 1),
            ("--add-head=Cookie:s1", "--add-head=Cookie:<redacted>", 1),
            ("-qphunter2", "-qp<redacted>", 1),
            ("-qp hunter2", "-qp <redacted>", 1),
            ("-ip=x -o p2", "-ip<redacted> -o p2", 1),
            ("-op2 -fu", "-op2 -fu", 0),
            (
                "--client-certificate me.pem",
                "--client-certificate me.pem",
                0,
            ),
            ("--no-progress --print id", "--no-progress --print id", 0),
        ];
        for (given, want, n) in cases {
            assert_eq!(args(given, YTDLP), (want.to_string(), n), "{given}");
        }
        assert_eq!(
            args("--http-passw=p --rpc-sec s", ARIA2C),
            (
                "--http-passw=<redacted> --rpc-sec <redacted>".to_string(),
                2
            )
        );
    }

    #[test]
    fn a_login_holding_an_at_or_a_comma_is_redacted_whole() {
        let cases = [
            (
                "https://marlo:p@ss@tunes.example/a@b",
                "https://<redacted>@tunes.example/a@b",
            ),
            (
                "HTTPS://marlo%40x:p%2Fw@tunes.example",
                "HTTPS://<redacted>@tunes.example",
            ),
            (
                "https://tunes.example/a?u=b@c",
                "https://tunes.example/a?u=b@c",
            ),
        ];
        for (given, want) in cases {
            assert_eq!(text(given), want, "{given}");
        }
        let mut proxy = "http://marlo:a,b@proxy.example:3128".to_string();
        assert_eq!(address_value(&mut proxy), 1);
        assert_eq!(proxy, "http://<redacted>@proxy.example:3128");
    }

    #[test]
    fn a_query_s_or_a_fragment_s_secret_is_redacted_and_a_magnet_s_tracker() {
        let cases = [
            ("?pwd=x&page=2", "?pwd=<redacted>&page=2"),
            ("?login=x", "?login=<redacted>"),
            ("?a=1&PHPSESSID=x", "?a=1&PHPSESSID=<redacted>"),
            ("?X-Amz-Credential=x", "?X-Amz-Credential=<redacted>"),
            ("?a=1;token=x;b=2", "?a=1;token=<redacted>"),
            ("#access_token=x", "#access_token=<redacted>"),
            ("?format=json&monkey_bars=2", "?format=json&monkey_bars=2"),
        ];
        for (given, want) in cases {
            let base = "https://tunes.example/a";
            assert_eq!(text(&format!("{base}{given}")), format!("{base}{want}"));
        }
        assert_eq!(
            text("magnet:?xt=urn:btih:0&tr=https%3A%2F%2Ft.example%2Fk1%2Fannounce&dn=a"),
            "magnet:?xt=urn:btih:0&tr=<redacted>&dn=a"
        );
    }

    #[test]
    fn what_yt_dlp_hands_a_program_it_runs_keeps_no_secret() {
        let text = r#"[ytdlp]
args = ["--downloader-args", "aria2c:--http-passwd=canary01 --header 'Cookie: a=canary02' -x 4",
        "--external-downloader-args=aria2c:--all-proxy=http://canary03:x@proxy.example",
        "--ppa", "ffmpeg:-threads 2"]
"#;
        let (redacted, n) = redact(text).unwrap();
        assert!(!redacted.contains("canary"), "{redacted}");
        assert_eq!(n, 3, "{redacted}");
        assert!(
            redacted.contains(" -x 4\"") && redacted.contains("ffmpeg:-threads 2"),
            "{redacted}"
        );
    }

    #[test]
    fn a_setting_commented_out_keeps_no_secret() {
        let text = r#"version = 1
# my list, by Marlo # the old key = kept nowhere
[ytdlp]
# args = ["--username", "canary01", "--password",
#         "canary02", "--add-header", "Cookie: a=canary03; b=canary03"]
args = [ # "-pcanary04",
  "--no-progress", # --password canary05 "is" it
]
# extractor_args = { youtube = "po_token=canary06;player_client=web" }

[torrent]
# args = ['--rpc-secret=canary07']

[providers.acoustid]
#key = "canary08"   # from acoustid.org
#key='canary09'
[library]
template = """a # key = "b\\""" # providers.acoustid.key = "canary10"

# [torrents."0123456789abcdef0123456789abcdef01234567"]
# trackers = ["https://t.example/canary11/announce"]
# [[hook]]
# run = ["curl", "https://marlo:canary12@hooks.example/ping?token=canary13"]
"#;
        let (redacted, n) = redact(text).unwrap();
        assert!(!redacted.contains("canary"), "{redacted}");
        assert_eq!(n, 13, "{redacted}");
        assert_eq!(redacted.lines().count(), text.lines().count());
        for kept in [
            "# my list, by Marlo # the old key = kept nowhere",
            "player_client=web",
            "# from acoustid.org",
            "a # key = \"b",
            "#         \"<redacted>\", \"--add-header\", \"Cookie:<redacted>\"]",
            "\"--no-progress\", # --password <redacted> \"is\" it",
        ] {
            assert!(redacted.contains(kept), "{kept}: {redacted}");
        }
        assert_eq!(redact(&redacted).unwrap().0, redacted, "again");
    }

    #[test]
    fn a_song_list_keeps_all_but_its_secrets_as_written() {
        let text = r#"version = 1
# my list
[ytdlp]
args = ["--username", "marlo",   # mine
        "--password", "hunter2"]
extractor_args = { youtube = "po_token=AAAA;player_client=web" }

[torrent]
args = ["--rpc-secret=s3"]

[providers.acoustid]
key = "k0000000" # from acoustid.org

[[hook]]
on = "changed"
run = ["curl", "https://marlo:tok@hooks.example/ping"]

[[song]]
sources = ["youtube.com:vid00000001"]
tags.title = "Paper Comets"
"#;
        let want = text
            .replace("\"marlo\"", "\"<redacted>\"")
            .replace("hunter2", PLACEHOLDER)
            .replace("AAAA", PLACEHOLDER)
            .replace("=s3", "=<redacted>")
            .replace("k0000000", PLACEHOLDER)
            .replace("marlo:tok", PLACEHOLDER);
        assert_eq!(redact(text).unwrap(), (want.clone(), 6));
        let doc: DocumentMut = want.parse().unwrap();
        crate::settings::read(&doc).unwrap();
        crate::providers::read(&doc).unwrap();
        let new = crate::manifest::NEW;
        assert_eq!(redact(new).unwrap(), (new.to_string(), 0));
    }
}
