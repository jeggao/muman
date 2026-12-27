//! The song list with the secrets it holds replaced by [`PLACEHOLDER`],
//! for `export --redact` to hand on: every other byte, comments and
//! formatting included, stays as written, so the list still reads and
//! says where a secret was. A comment is no TOML to read a secret from,
//! so one inside the value of a setting that holds secrets, and what a
//! comment gives such a setting after `=`, is hidden whole: too much
//! hidden costs a remark, too little a password. Any other comment loses
//! what names itself: a login or a secret in an address, a long option's
//! value, a `po_token=`. A secret told in its prose stays.
//!
//! | Where | Replaced |
//! |---|---|
//! | `[providers.*] key` | The key |
//! | `[ytdlp] args` | The value of each option in [`YTDLP`] |
//! | `[ytdlp] extractor_args`, and `--extractor-args` in `args` | Each argument that holds a token, a password or a session, as `po_token` |
//! | `--downloader-args`, `--postprocessor-args` and their other names in `args` | The same long options of either program, and curl's `-u`, given to the program yt-dlp runs |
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

/// The tables whose settings name a program or a server.
const REACHES: [&str; 6] = ["hook", "providers", "sites", "tools", "torrent", "ytdlp"];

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
        n += remarks(ytdlp.get_mut("args"))?;
        n += options(ytdlp.get_mut("args"), &mut |words| {
            redact_words(words, YTDLP) + handed_on(words)
        });
        n += remarks(ytdlp.get_mut("extractor_args"))?;
        if let Some(by) = ytdlp
            .get_mut("extractor_args")
            .and_then(Item::as_table_like_mut)
        {
            for (_, args) in by.iter_mut() {
                n += remarks(Some(args))? + strings(args, &mut extractor_args);
            }
        }
    }
    if let Some(torrent) = table(&mut doc, "torrent") {
        n += remarks(torrent.get_mut("args"))?;
        n += options(torrent.get_mut("args"), &mut |words| {
            redact_words(words, ARIA2C)
        });
    }
    if let Some(providers) = table(&mut doc, "providers") {
        for (_, provider) in providers.iter_mut() {
            let Some(provider) = provider.as_table_like_mut() else {
                continue;
            };
            n += remarks(provider.get_mut("key"))? + remarks(provider.get_mut("url"))?;
            if let Some(key) = provider.get_mut("key") {
                n += strings(key, &mut |s| {
                    *s = PLACEHOLDER.into();
                    1
                });
            }
            if let Some(url) = provider.get_mut("url") {
                n += strings(url, &mut |s| login_of_a_host(s, false));
            }
        }
    }
    if let Some(torrents) = table(&mut doc, "torrents") {
        for (_, torrent) in torrents.iter_mut() {
            if let Some(trackers) = torrent
                .as_table_like_mut()
                .and_then(|t| t.get_mut("trackers"))
            {
                n += remarks(Some(&mut *trackers))? + strings(trackers, &mut address_value);
            }
        }
    }
    match doc.get_mut("hook") {
        Some(Item::ArrayOfTables(hooks)) => {
            for hook in hooks.iter_mut() {
                n += remarks(hook.get_mut("run"))?;
            }
        }
        hooks => n += remarks(hooks)?,
    }
    // Every string, as a secret's shape is the same wherever it is; but
    // `a:b@c` is a login only where a program or a server is named.
    for (name, item) in doc.iter_mut() {
        let reaches = REACHES.contains(&name.get());
        n += strings(item, &mut |s| {
            address(s) + if reaches { login_of_a_host(s, true) } else { 0 }
        });
    }
    let (text, commented) = in_comments(&doc.to_string(), &mut comment);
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
    login_of_a_host(&mut text, true);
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
        n += address(&mut words[i]) + login_of_a_host(&mut words[i], true);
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
    let long = long_options();
    let mut n = 0;
    for i in 0..words.len() {
        let Some((_, _, joined)) = secret_option(&words[i], &HANDS_ON) else {
            continue;
        };
        let (i, start) = joined.map_or((i + 1, 0), |args| (i, words[i].len() - args.len()));
        let Some(word) = words.get_mut(i) else {
            continue;
        };
        let args = word.split_off(start);
        // The program's name, as `aria2c:`, and not an address's scheme; a
        // comment's word may hold the quote around both.
        let (program, args) = args
            .split_once(':')
            .filter(|(name, _)| {
                name.trim_start_matches(['"', '\''])
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "_+-".contains(c))
            })
            .map_or((None, args.as_str()), |(name, args)| (Some(name), args));
        // Another program's short options are its own, as ffmpeg's
        // `-preset`, which would read as yt-dlp's `-p`.
        let curl = [("-u", Takes::Secret)];
        let known = match program {
            Some(name) if name.ends_with("curl") => [&long[..], &curl[..]].concat(),
            _ => long.clone(),
        };
        let (args, hidden) = in_shell_words(args, &known);
        n += hidden;
        if let Some(name) = program {
            word.push_str(name);
            word.push(':');
        }
        word.push_str(&args);
    }
    n
}

/// The options of either program that take a secret, but the short ones:
/// one letter is another program's too, and a comment's `-23 LUFS`.
fn long_options() -> Vec<(&'static str, Takes)> {
    YTDLP
        .iter()
        .chain(ARIA2C)
        .filter(|(option, _)| option.starts_with("--"))
        .copied()
        .collect()
}

/// `text`, a command line, with the secrets among its words replaced as
/// [`redact_words`] does, and how many were. It is split as yt-dlp's
/// `shlex` splits it, so a value ends where the program's does; a quote
/// never closed runs to the end. Only a word that changes is written
/// anew, quoted where it must be.
fn in_shell_words(text: &str, known: &[(&str, Takes)]) -> (String, usize) {
    static WORD: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?s)(?:"(?:\\.|[^"\\])*\\?"?|'[^']*'?|\\.?|[^\s"'\\])+"#).expect("valid")
    });
    let found: Vec<Match<'_>> = WORD.find_iter(text).collect();
    let words: Vec<String> = found.iter().map(|m| unquoted(m.as_str())).collect();
    let mut hidden = words.clone();
    let n = redact_words(&mut hidden, known);
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for ((was, word), now) in found.iter().zip(&words).zip(&hidden) {
        out.push_str(&text[at..was.start()]);
        at = was.end();
        if now == word {
            out.push_str(was.as_str());
        } else if now.contains(|c: char| c.is_whitespace() || "\"'\\".contains(c)) {
            out.push('\'');
            out.push_str(&now.replace('\'', "'\\''"));
            out.push('\'');
        } else {
            out.push_str(now);
        }
    }
    out.push_str(&text[at..]);
    (out, n)
}

/// `word`, one of a command line, without its quotes and escapes, as
/// `shlex` reads it.
fn unquoted(word: &str) -> String {
    let mut out = String::with_capacity(word.len());
    let mut quote = None;
    let mut chars = word.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(open), _) if open == c => quote = None,
            (None | Some('"'), '\\') => {
                let next = chars.next();
                if quote.is_some() && !matches!(next, Some('"' | '\\')) {
                    out.push(c);
                }
                out.extend(next);
            }
            _ => out.push(c),
        }
    }
    out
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

/// `word`, an address with no scheme, as `user:pass@host/path`, alone or
/// after an option's `=`, with its login replaced; how many were.
/// `colon`: only one with a password, as `someone@host` may name a
/// mailbox, and none whose name holds what no login's does, as ffmpeg's
/// `[0:v]scale@a`.
fn login_of_a_host(word: &mut String, colon: bool) -> usize {
    let start = word
        .split_once('=')
        .filter(|(name, _)| {
            colon
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "_-".contains(c))
        })
        .map_or(0, |(name, _)| name.len() + 1);
    let end = word[start..]
        .find(['/', '?', '#'])
        .map_or(word.len(), |end| start + end);
    let Some(at) = word[start..end].rfind('@').map(|at| start + at) else {
        return 0;
    };
    let login = &word[start..at];
    let reads = !login.contains(char::is_whitespace)
        && (!colon
            || login
                .split_once(':')
                .is_some_and(|(user, _)| !user.contains(['[', '(', '{'])));
    if !reads || login == PLACEHOLDER {
        return 0;
    }
    word.replace_range(start..at, PLACEHOLDER);
    1
}

/// `text`, TOML, with `f` applied to each run of comments in it: lines
/// with nothing else between them, as a list commented out runs over
/// several. The sum of what `f` returns.
fn in_comments(text: &str, f: &mut dyn FnMut(&mut String) -> usize) -> (String, usize) {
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
            n += f(&mut piece);
        }
        piece
    });
    (replaced.into_owned(), n)
}

/// `item`, a setting that holds a secret, with each comment inside its
/// value hidden whole, as an older value put aside there is told by no
/// word beside it; and what the comment after it quotes. How many were.
fn remarks(item: Option<&mut Item>) -> Result<usize> {
    static QUOTED: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#""[^"\n]+"|'[^'\n]+'"#).expect("valid"));
    let Some(value) = item.and_then(Item::as_value_mut) else {
        return Ok(0);
    };
    let mut decor = std::mem::take(value.decor_mut());
    let (text, mut n) = in_comments(&value.to_string(), &mut hide);
    if n > 0 {
        *value = text.parse().context("hiding a setting's comments")?;
    }
    let after = decor.suffix().and_then(|s| s.as_str()).unwrap_or_default();
    let hidden = format!("\"{PLACEHOLDER}\"");
    let quoted = QUOTED.replace_all(after, |c: &Captures<'_>| {
        n += usize::from(c[0] != hidden);
        hidden.clone()
    });
    if let Some(quoted) = (quoted != after).then(|| quoted.into_owned()) {
        decor.set_suffix(quoted);
    }
    *value.decor_mut() = decor;
    Ok(n)
}

/// `text`, a comment's lines or the end of one, with all each says
/// replaced; how many said anything.
fn hide(text: &mut String) -> usize {
    static LINE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?m)^([ \t]*#)?([^\r\n]*[\p{Alphabetic}\d][^\r\n]*)").expect("valid")
    });
    let mut n = 0;
    let hidden = LINE.replace_all(text, |c: &Captures<'_>| {
        n += usize::from(c[2].trim() != PLACEHOLDER);
        format!("{} {PLACEHOLDER}", c.get(1).map_or("", |m| m.as_str()))
    });
    *text = hidden.into_owned();
    n
}

/// A comment's `text` with each value it gives a setting that holds a
/// secret hidden whole, so that no way of writing one is missed, and the
/// rest read [`loosely`]; how many were.
fn comment(text: &mut String) -> usize {
    static SETTING: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r#"(tags\.)?\b(?:args|extractor_args|trackers|key|url|run)\b["']?(?:\.[\w"'-]+)*[ \t]*="#,
        )
        .expect("valid")
    });
    let known = long_options();
    let mut n = 0;
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for named in SETTING.captures_iter(text) {
        // A song's musical key is no secret.
        let Some(setting) = named.get(0).filter(|_| named.get(1).is_none()) else {
            continue;
        };
        if setting.start() < at {
            continue;
        }
        let after = &text[setting.end()..];
        let mut value = after[..value_end(after)].to_string();
        let mut before = text[at..setting.end()].to_string();
        at = setting.end() + value.len();
        n += loosely(&mut before, &known) + hide(&mut value);
        out.push_str(&before);
        out.push_str(&value);
    }
    let mut rest = text[at..].to_string();
    n += loosely(&mut rest, &known);
    out.push_str(&rest);
    *text = out;
    n
}

/// Where the value `text` begins with ends, at the end of a line: a list
/// or a table where its brackets close, any other on its line, and one
/// whose quotes do not pair with the text, as its end cannot be told.
fn value_end(text: &str) -> usize {
    static PARTS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#""(?:\\.|[^"\\\n])*"|'[^'\n]*'|[\[\]{}"']"#).expect("valid"));
    let line = |from: usize| text[from..].find('\n').map_or(text.len(), |at| from + at);
    let start = text.trim_start();
    if start.starts_with(r#"""""#) || start.starts_with("'''") {
        return text.len();
    }
    if !start.starts_with(['[', '{']) {
        return line(0);
    }
    let mut open = 0_usize;
    for part in PARTS.find_iter(text) {
        match part.as_str() {
            "[" | "{" => open += 1,
            "]" | "}" if open <= 1 => return line(part.end()),
            "]" | "}" => open -= 1,
            "\"" | "'" => return text.len(),
            _ => {}
        }
    }
    text.len()
}

/// `text`, which need not read as TOML or as a command line, with the
/// secrets among its words replaced; how many were. The words are taken
/// as they come, quoted or not, one joining a value on with `=` as far
/// as that is quoted or goes with no space: an option of `known` with
/// its value, a `name=value` named as an extractor's secret is, and an
/// address.
fn loosely(text: &mut String, known: &[(&str, Takes)]) -> usize {
    static WORDS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#""((?:\\.|[^"\\\n])*)"|'([^'\n]*)'|(--[\w-]+=(?:"(?:\\.|[^"\\\n])*"|'[^'\n]*'|\S)*)|([^\s,\[\]{}"'#][^\s,\[\]{}]*)"#)
            .expect("valid")
    });
    static NAMED: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"([\w.-]+)=([^\s;,&"'\[\]{}]+)"#).expect("valid"));
    let found: Vec<Match<'_>> = WORDS
        .captures_iter(text)
        .filter_map(|c| c.iter().skip(1).flatten().next())
        .collect();
    let mut words: Vec<String> = found.iter().map(|m| m.as_str().to_string()).collect();
    let mut n = redact_words(&mut words, known) + handed_on(&mut words);
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (was, mut word) in found.iter().zip(words) {
        if word.contains("://") && word.contains("/announce") {
            n += address_value(&mut word);
        }
        out.push_str(&text[at..was.start()]);
        out.push_str(&word);
        at = was.end();
    }
    out.push_str(&text[at..]);
    let named = NAMED.replace_all(&out, |c: &Captures<'_>| {
        if !extractor_secret(&c[1]) {
            return c[0].to_string();
        }
        n += usize::from(&c[2] != PLACEHOLDER);
        format!("{}={PLACEHOLDER}", &c[1])
    });
    *text = named.into_owned();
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
    fn a_value_handed_on_is_hidden_to_its_end_and_no_other_word_changed() {
        let cases = [
            (
                "aria2c:--header='Cookie: sid=canary' -x 8",
                "aria2c:--header=Cookie:<redacted> -x 8",
                1,
            ),
            (
                "aria2c:-x 8 --header=\"Authorization: Bearer canary\"",
                "aria2c:-x 8 --header=Authorization:<redacted>",
                1,
            ),
            (
                "aria2c:--http-passwd=x,canary -k 1M",
                "aria2c:--http-passwd=<redacted> -k 1M",
                1,
            ),
            (
                "aria2c:--bt-tracker=https://t1.example/canary/a,https://t2.example/canary/a",
                "aria2c:--bt-tracker=https://t1.example/<redacted>,https://t2.example/<redacted>",
                2,
            ),
            (
                "aria2c:--http-passwd 'moon canary",
                "aria2c:--http-passwd <redacted>",
                1,
            ),
            ("curl:-s -u marlo:canary", "curl:-s -u <redacted>", 1),
            ("ffmpeg:-id3v2_version 3", "ffmpeg:-id3v2_version 3", 0),
            (
                "ffmpeg:-preset slow -pix_fmt yuv420p -metadata 'comment=a  \\ b'",
                "ffmpeg:-preset slow -pix_fmt yuv420p -metadata 'comment=a  \\ b'",
                0,
            ),
            (
                "ffmpeg:-filter_complex [0:v]scale@a=640:360",
                "ffmpeg:-filter_complex [0:v]scale@a=640:360",
                0,
            ),
        ];
        for (given, want, n) in cases {
            let mut words = ["--downloader-args".to_string(), given.to_string()];
            assert_eq!(handed_on(&mut words), n, "{given}");
            assert_eq!(words[1], want, "{given}");
        }
    }

    #[test]
    fn an_option_in_a_comment_is_hidden_to_its_value_s_end() {
        let cases = [
            "--add-header=\"Cookie: sid=canary\"",
            "--password='moon canary'",
            "--http-passwd=x,canary",
            "Marlo's --password canary, don't",
            "--downloader-args \"aria2c:--header='Cookie: sid=canary'\"",
            "--downloader-args=\"aria2c:--http-passwd='moon canary'\"",
        ];
        for given in cases {
            let (redacted, n) = redact(&format!("# {given}\n")).unwrap();
            assert!(!redacted.contains("canary") && n > 0, "{given}: {redacted}");
        }
    }

    #[test]
    fn an_option_keeps_its_name_as_its_address_loses_its_login() {
        let cases = [
            (
                "--all-proxy=marlo:pw@proxy.example:3128",
                "--all-proxy=<redacted>@proxy.example:3128",
            ),
            (
                "--url=marlo:pw@tunes.example/a",
                "--url=<redacted>@tunes.example/a",
            ),
        ];
        for (given, want) in cases {
            assert_eq!(args(given, ARIA2C), (want.to_string(), 1), "{given}");
        }
    }

    #[test]
    fn a_setting_commented_out_keeps_no_secret() {
        let text = r#"version = 1
# my list, by Marlo
[ytdlp]
# args = ["--username", "canary01", "--password", # of the shared account
#         "canary02"]

#   "--ap-password", "canary03"]
args = [ # "-pcanary04",
  "--password",
  # "canary05",
  "--no-progress", # canary06 before
]
#extractor_args={youtube="po_token=canary07;player_client=web"}
# [ytdlp.extractor_args]
# youtube="player_client=web;visitor_data=canary08"
extractor_args = { youtube = "player_client=web" } # was "po_token=canary09"

[torrent]
# args = ['--rpc-secret=canary10', "a ]
# more", "canary11"]

[providers.acoustid]
#key = "canary12"   # from acoustid.org
#key='canary13'
key = "canary14" # was 'canary15'
[library]
template = """a # key = "b\\""" # providers.acoustid."key" = "canary16"

# [torrents."0123456789abcdef0123456789abcdef01234567"]
# trackers = ["https://t.example/canary17/ann"]
# From https://marlo:canary18@hooks.example/ping?token=canary19, with
# --password canary20 or --password=canary21
[[hook]]
on = "changed"
run = [
  "mpc", # "canary22",
  "update",
]
"#;
        let (redacted, _) = redact(text).unwrap();
        assert!(!redacted.contains("canary"), "{redacted}");
        assert_eq!(redacted.lines().count(), text.lines().count());
        for kept in [
            "# my list, by Marlo\n",
            "# args = <redacted>\n# <redacted>\n",
            "\n#extractor_args= <redacted>\n",
            "{ youtube = \"player_client=web\" } # was \"<redacted>\"",
            "a # key = \"b",
            "# From https://<redacted>@hooks.example/ping?token=<redacted>",
        ] {
            assert!(redacted.contains(kept), "{kept}: {redacted}");
        }
        assert_eq!(redact(&redacted).unwrap().0, redacted, "again");
    }

    #[test]
    fn a_comment_that_names_no_secret_stays_as_written() {
        let text = "# target = \"-23 LUFS\", -12 dB quieter than the rest\n\
                    # tags.key = \"Am\"\n[providers.acoustid]\n# key = \"\"\n\
                    url = \"https://aid.example\" # its server\n";
        assert_eq!(redact(text).unwrap(), (text.to_string(), 0));
    }

    #[test]
    fn an_address_with_no_scheme_loses_its_login() {
        let text = "[providers.lrclib]\nurl = \"marlo:canary@lyrics.example:3300/a@b\"\n\
                    [[hook]]\nrun = [\"curl\", \"marlo:canary@hooks.example/ping\"]\n\
                    [[song]]\ntags.title = \"12:30@Low Tide\"\n";
        let (redacted, n) = redact(text).unwrap();
        assert!(!redacted.contains("canary") && n == 2, "{redacted}");
        for kept in [
            "\"<redacted>@lyrics.example:3300/a@b\"",
            "\"<redacted>@hooks.example/ping\"",
            "12:30@Low Tide",
        ] {
            assert!(redacted.contains(kept), "{kept}: {redacted}");
        }
        assert_eq!(super::text("marlo:pw@a.example"), "<redacted>@a.example");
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
            .replace("marlo:tok", PLACEHOLDER)
            .replace("# mine", "# <redacted>");
        assert_eq!(redact(text).unwrap(), (want.clone(), 7));
        let doc: DocumentMut = want.parse().unwrap();
        crate::settings::read(&doc).unwrap();
        crate::providers::read(&doc).unwrap();
        let new = crate::manifest::NEW;
        assert_eq!(redact(new).unwrap(), (new.to_string(), 0));
    }
}
