//! What is a secret in what muman shows, traces, records and exports,
//! told in one place: which of yt-dlp's and aria2c's options take one,
//! read as each tool reads an option ([`Options`]), and an address's
//! credentials ([`credentials`]). A command's trace
//! ([`crate::runner::Traced`]), `export --redact` and the trust listing,
//! the config file of aria2c's secret options, and every error that
//! names an address or says what a tool said, hide what these name.
//!
//! yt-dlp reads its options with Python's optparse, aria2c with
//! `getopt_long`, and both take a long option given in part: `--passw` is
//! `--password` to yt-dlp, and `--http-pass` `--http-passwd` to aria2c.
//! Each takes an option named whole as itself, and one given in part as
//! the one option whose name it begins; one that begins several names
//! it refuses, unless, to yt-dlp, they are one option's. So beside each
//! tool's secret options muman lists those of its others whose name the
//! part of a secret one's that tells it from the other secret ones may
//! begin too, as `--rpc-sec` begins aria2c's `--rpc-secure` and
//! `--rpc-secret`: named whole, each is itself, and a part beginning one
//! of them and a secret one is the tool's to refuse. aria2c 1.37's are
//! all listed, so its config file, which takes an option named whole
//! alone, gets what aria2c would read on its command line, and what
//! aria2c would refuse is refused before it runs, its value on no
//! command line. yt-dlp's change with its releases, so only
//! `--client-certificate`, which begins `--client-certificate-password`
//! whole, is listed: a part that begins another of its options too is
//! taken for the secret one, its value hidden, which loses nothing, as
//! yt-dlp refuses it. yt-dlp also takes a short option's value joined
//! on, as `-pX`.
//!
//! An address's credentials are its `user:password@`, up to the last `@`
//! before its path, query or fragment, as a browser reads one, so a
//! password holding an `@` is hidden whole.

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::Regex;

/// What follows an option whose value is, or may hold, a secret, so a
/// trace and an export's redaction hide alike.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Takes {
    /// A secret whole: a password, a user name, a token.
    Secret,
    /// `Field:value`, the field kept.
    Header,
    /// `extractor:key=value;...`, as yt-dlp's `--extractor-args`, of which
    /// the arguments [`extractor_secret`] names.
    ExtractorArgs,
    /// An address, of which all after its host may name a login or a
    /// tracker's passkey, in its path or its query.
    Address,
}

/// One tool's options whose value is, or may hold, a secret.
#[derive(Debug)]
pub struct Options {
    /// Each such option, `--name` or `-x`, and what its value holds.
    secret: &'static [(&'static str, Takes)],
    /// The tool's options that hold no secret and whose name a part of a
    /// secret one's, long enough to tell it from the other secret ones,
    /// begins too: named whole, each is itself.
    own: &'static [&'static str],
}

/// yt-dlp's options whose value is, or may hold, a secret: its account,
/// two-factor and TV provider logins, a video's password, a client
/// certificate's password, headers sent, extractor arguments, and
/// proxies.
pub const YTDLP: Options = Options {
    secret: &[
        ("--username", Takes::Secret),
        ("-u", Takes::Secret),
        ("--password", Takes::Secret),
        ("-p", Takes::Secret),
        ("--twofactor", Takes::Secret),
        ("-2", Takes::Secret),
        ("--video-password", Takes::Secret),
        ("--ap-username", Takes::Secret),
        ("--ap-password", Takes::Secret),
        ("--client-certificate-password", Takes::Secret),
        ("--add-headers", Takes::Header),
        ("--extractor-args", Takes::ExtractorArgs),
        ("--proxy", Takes::Address),
        ("--geo-verification-proxy", Takes::Address),
    ],
    own: &["client-certificate"],
};

/// aria2c's options whose value is, or may hold, a secret: HTTP, FTP and
/// proxy logins, proxies, the RPC interface's secret and login, headers
/// sent, and trackers. Given in `[torrent] args`, each goes to the run's
/// config file rather than its command line (`aria2.rs`).
pub const ARIA2C: Options = Options {
    secret: &[
        ("--header", Takes::Header),
        ("--http-user", Takes::Secret),
        ("--http-passwd", Takes::Secret),
        ("--ftp-user", Takes::Secret),
        ("--ftp-passwd", Takes::Secret),
        ("--all-proxy", Takes::Address),
        ("--all-proxy-user", Takes::Secret),
        ("--all-proxy-passwd", Takes::Secret),
        ("--http-proxy", Takes::Address),
        ("--http-proxy-user", Takes::Secret),
        ("--http-proxy-passwd", Takes::Secret),
        ("--https-proxy", Takes::Address),
        ("--https-proxy-user", Takes::Secret),
        ("--https-proxy-passwd", Takes::Secret),
        ("--ftp-proxy", Takes::Address),
        ("--ftp-proxy-user", Takes::Secret),
        ("--ftp-proxy-passwd", Takes::Secret),
        ("--rpc-user", Takes::Secret),
        ("--rpc-passwd", Takes::Secret),
        ("--rpc-secret", Takes::Secret),
        ("--bt-tracker", Takes::Address),
    ],
    own: &[
        "bt-detach-seed-only",
        "bt-enable-hook-after-hash-check",
        "bt-enable-lpd",
        "bt-exclude-tracker",
        "bt-external-ip",
        "bt-force-encryption",
        "bt-hash-check-seed",
        "bt-load-saved-metadata",
        "bt-lpd-interface",
        "bt-max-open-files",
        "bt-max-peers",
        "bt-metadata-only",
        "bt-min-crypto-level",
        "bt-prioritize-piece",
        "bt-remove-unselected-file",
        "bt-request-peer-speed-limit",
        "bt-require-crypto",
        "bt-save-metadata",
        "bt-seed-unverified",
        "bt-stop-timeout",
        "bt-tracker-connect-timeout",
        "bt-tracker-interval",
        "bt-tracker-timeout",
        "ftp-pasv",
        "help",
        "rpc-private-key",
        "rpc-save-upload-metadata",
        "rpc-secure",
    ],
};

/// One of a tool's secret options, as an argument gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Given {
    /// The option whole, as `--http-passwd`; none for a long option given
    /// in part that begins several options' names, which the tool
    /// refuses.
    pub option: Option<&'static str>,
    /// What its value holds.
    pub takes: Takes,
    /// Where its value starts in the argument when joined on, as in
    /// `--password=x` or `-px`; none when the next argument is its value.
    pub joined: Option<usize>,
}

impl Options {
    /// The secret option `arg` gives, as the tool reads it: a long option
    /// named whole or in part, by itself or as `--name=value`, or a short
    /// one, its value joined on or not.
    #[must_use]
    pub fn given(&self, arg: &str) -> Option<Given> {
        if arg.starts_with("--") {
            return self.long(arg, true);
        }
        self.secret.iter().find_map(|(option, takes)| {
            let short = option.strip_prefix('-').filter(|o| !o.starts_with('-'))?;
            let value = arg.strip_prefix('-')?.strip_prefix(short)?;
            Some(Given {
                option: Some(option),
                takes: *takes,
                joined: (!value.is_empty()).then_some(1 + short.len()),
            })
        })
    }

    /// The secret option `arg` names whole, a long one alone: how the
    /// arguments of a program whose options muman does not know are read.
    #[must_use]
    pub fn named(&self, arg: &str) -> Option<Given> {
        self.long(arg, false)
    }

    /// `arg`, a long option, as one of the secret ones, read in part too
    /// when `in_part`.
    fn long(&self, arg: &str, in_part: bool) -> Option<Given> {
        let long = arg.strip_prefix("--")?;
        let (name, joined) = match long.split_once('=') {
            Some((name, _)) => (name, Some(2 + name.len() + 1)),
            None => (long, None),
        };
        if name.is_empty() {
            return None;
        }
        let secret = || {
            self.secret
                .iter()
                .filter_map(|(o, takes)| Some((*o, o.strip_prefix("--")?, *takes)))
        };
        if let Some((option, _, takes)) = secret().find(|(_, n, _)| *n == name) {
            return Some(Given {
                option: Some(option),
                takes,
                joined,
            });
        }
        if !in_part || self.own.contains(&name) {
            return None;
        }
        let begun: Vec<(&'static str, Takes)> = secret()
            .filter(|(_, n, _)| n.starts_with(name))
            .map(|(o, _, takes)| (o, takes))
            .collect();
        let (option, takes) = match begun[..] {
            [] => return None,
            [(option, takes)] if !self.own.iter().any(|o| o.starts_with(name)) => {
                (Some(option), takes)
            }
            [(_, takes), ..] if begun.iter().all(|(_, t)| *t == takes) => (None, takes),
            _ => (None, Takes::Secret),
        };
        Some(Given {
            option,
            takes,
            joined,
        })
    }
}

/// Whether an extractor argument named `key` holds a secret: a token, as
/// YouTube's `po_token`, a password or a cookie, or what names a
/// signed-in account's session, YouTube's `visitor_data` and
/// `data_sync_id`.
#[must_use]
pub fn extractor_secret(key: &str) -> bool {
    let key = key.trim().to_ascii_lowercase();
    ["token", "password", "secret", "cookie", "api_key"]
        .iter()
        .any(|s| key.contains(s))
        || ["visitor_data", "data_sync_id"].contains(&key.as_str())
}

/// `text` with the credentials of each address in it, the
/// `user:password@` of `https://user:password@host/`, replaced by what
/// `with` makes of them, given without their `@`.
#[must_use]
pub fn credentials(text: &str, mut with: impl FnMut(&str) -> String) -> Cow<'_, str> {
    static CREDENTIALS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"([A-Za-z][A-Za-z0-9+.-]*://)([^/?#\s]+)@").expect("valid"));
    CREDENTIALS.replace_all(text, |c: &regex::Captures<'_>| {
        format!("{}{}", &c[1], with(&c[2]))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_option_given_in_part_is_the_one_it_begins() {
        let given = |options: &Options, arg| options.given(arg).map(|g| (g.option, g.takes));
        assert_eq!(
            given(&YTDLP, "--passw"),
            Some((Some("--password"), Takes::Secret))
        );
        assert_eq!(
            given(&YTDLP, "--add-head"),
            Some((Some("--add-headers"), Takes::Header))
        );
        assert_eq!(given(&YTDLP, "--client-certificate"), None, "its own");
        assert_eq!(
            given(&YTDLP, "--client-cert"),
            Some((None, Takes::Secret)),
            "begins its own and a secret one's, which yt-dlp refuses"
        );
        assert_eq!(given(&YTDLP, "--format"), None);
        assert_eq!(given(&YTDLP, "--"), None);
        assert_eq!(given(&YTDLP, "--=x"), None);
        assert_eq!(
            given(&ARIA2C, "--http-proxy"),
            Some((Some("--http-proxy"), Takes::Address)),
            "named whole, though it begins others"
        );
        assert_eq!(
            given(&ARIA2C, "--http-proxy-"),
            Some((None, Takes::Secret)),
            "several, alike"
        );
        assert_eq!(
            given(&ARIA2C, "--http-pro"),
            Some((None, Takes::Secret)),
            "several, unlike"
        );
        assert_eq!(given(&ARIA2C, "--bt-tracker-timeout"), None);
        assert_eq!(
            given(&ARIA2C, "--rpc-sec"),
            Some((None, Takes::Secret)),
            "begins --rpc-secure too, which aria2c refuses"
        );
        assert_eq!(
            given(&ARIA2C, "--rpc-secr"),
            Some((Some("--rpc-secret"), Takes::Secret))
        );
        assert_eq!(given(&ARIA2C, "--bt-track"), Some((None, Takes::Address)));
        assert_eq!(given(&ARIA2C, "--passw"), None, "yt-dlp's");
    }

    #[test]
    fn a_value_is_joined_on_or_the_next_argument() {
        let joined = |options: &Options, arg| options.given(arg).map(|g| g.joined);
        assert_eq!(joined(&YTDLP, "--passw=x"), Some(Some(8)));
        assert_eq!(joined(&YTDLP, "--passw"), Some(None));
        assert_eq!(joined(&YTDLP, "-px"), Some(Some(2)));
        assert_eq!(joined(&YTDLP, "-p"), Some(None));
        assert_eq!(joined(&YTDLP, "-x"), None);
        assert_eq!(joined(&ARIA2C, "-p"), None, "aria2c's own");
        assert_eq!(YTDLP.named("--passw"), None, "only whole");
        assert_eq!(
            YTDLP.named("--password=x").map(|g| g.joined),
            Some(Some(11))
        );
    }

    #[test]
    fn an_address_s_credentials_run_to_its_last_at() {
        let hidden = |text| credentials(text, |_| "<hidden>@".into()).into_owned();
        assert_eq!(
            hidden("at https://marlo:pa@ss@tunes.example:80/a@b?c=d@e, ftp://x@y"),
            "at https://<hidden>@tunes.example:80/a@b?c=d@e, ftp://<hidden>@y"
        );
        assert_eq!(
            hidden("https://tunes.example/a@b"),
            "https://tunes.example/a@b"
        );
        assert_eq!(hidden("marlo@tunes.example"), "marlo@tunes.example");
    }
}
