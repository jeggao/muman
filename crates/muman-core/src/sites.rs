//! The sites yt-dlp fetches from, as the song list's `[sites]` describes
//! them: which of yt-dlp's extractors each names its sources by, the
//! kinds of source it holds, the shape of each kind's IDs and the address
//! one is fetched again from. Adding a site is a table in
//! `new.toml`, the defaults every song list starts from; no code
//! names a site but the YouTube Music lookups, which are YouTube's own.
//!
//! A source fetched by an extractor a site lists is named by that site,
//! whichever address it was found at, its ID led by the extractor's
//! prefix: YouTube's tab extractor fetches playlists, so its IDs read
//! `playlist/<id>`. A source of any other extractor is named by the
//! domain of its page ([`crate::source::page`]), or by the extractor
//! where it has no page. A kind is told by the longest prefix its key's
//! ID begins with; a key of a site that lists kinds, whose ID none of
//! them takes, is refused where the song list is read. A kind with a
//! `fetch` address is fetched again from it, `{id}` its ID without the
//! prefix, percent-encoded but for `/` and the characters RFC 3986
//! leaves unreserved: archive.org reads its path as a form does, so a
//! `+` in a file's name left as it is reads as a space and names no
//! file. One without is fetched again from the page its song records.
//! A key of a kind without a prefix is archived for yt-dlp's
//! `--download-archive` once by each of its site's extractors of no
//! prefix, as a playlist's entries may be another extractor's than a
//! page of one: an Audius playlist lists its tracks by `AudiusTrack`,
//! where a track's own page is read by `Audius`.
//!
//! Extractors listed for a site name what they fetch by that site from
//! then on, where what they fetched before is named by each page's: list
//! one only where its pages are the site's own, or a source fetched again
//! is listed twice. The table is part of the song list, so one list names
//! its sources alike on every machine; the list's tables lie over the
//! built-in ones a site at a time, so a list naming one site keeps the
//! rest.
//!
//! What a page's domain named before is named by its site where the site
//! lists that domain among its `aliases`: a fetch from it names the site,
//! and a sync renames a key of it ([`Sites::renamed`]). The built-in
//! table alone, [`built_in`], reads an extractor's key wherever a key is
//! read, without the song list.
//!
//! A file yt-dlp's generic extractor fetched from its address is named by
//! the address, not by yt-dlp's ID, which is the file's name alone and so
//! names every file of that name on the host: two files `01.mp3` in two
//! folders would be one key, the second fetched over the first's file. An
//! address a kind's `fetch` makes names that kind's key, its `{id}` read
//! back, so a site describing its files by their addresses fetches them
//! again under the keys its songs list. Any other names the file by its
//! path, decoded, as `files.example:disc1/01 Lantern.mp3`; a port or a
//! query tells two files apart too, and a query may hold a token, so an
//! address with either, or with a path no key holds or one longer than
//! `PATH_BYTES`, names it by the digest of all after its host instead. The
//! path is under the page's domain only where no table describes the
//! domain, and else under `generic`, after the domain: a described site's
//! kinds would read it as theirs. An earlier muman named such a file by
//! yt-dlp's ID, as `files.example:01` or `generic:01`: a key so named is
//! the file's where its song records the address fetched
//! ([`Sites::fetched_as`]), and yt-dlp's archive is given no line for
//! `generic:<id>`, which every generic file of that name has.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::LazyLock;

use anyhow::{Context, Result, bail};
use regex::Regex;
use serde::Deserialize;
use serde::de::{DeserializeSeed, Deserializer, MapAccess, Visitor};

use crate::source::{SourceKey, domain_of};

/// yt-dlp's extractor of a file at any address, lower-cased.
const GENERIC: &str = "generic";

/// The most bytes of an address's path a key holds as it is: a key is
/// read in the song list and in what muman says, where a longer path, a
/// generated one more often than not, reads no better than its digest.
const PATH_BYTES: usize = 200;

/// One site as the song list writes it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    /// yt-dlp's extractors, lower-cased, each with the prefix its IDs
    /// take in a key.
    #[serde(default, deserialize_with = "crate::units::serde_as::table")]
    extractors: BTreeMap<String, String>,
    #[serde(default)]
    kinds: Vec<WrittenKind>,
    /// Other domains its sources were named by, as the address they were
    /// found at once named them.
    #[serde(default)]
    aliases: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenKind {
    #[serde(default)]
    prefix: String,
    /// A regular expression the ID after the prefix matches.
    #[serde(default)]
    id: Option<String>,
    /// The address it is fetched again from, `{id}` its ID.
    #[serde(default)]
    fetch: Option<String>,
}

/// One kind of source a site holds.
#[derive(Debug, Clone)]
struct Kind {
    prefix: String,
    id: Option<Regex>,
    fetch: Option<String>,
}

#[derive(Debug, Clone)]
struct Site {
    extractors: BTreeMap<String, String>,
    kinds: Vec<Kind>,
    aliases: Vec<String>,
}

/// Every site the song list describes, by domain.
#[derive(Debug, Clone)]
pub struct Sites {
    written: BTreeMap<String, Written>,
    sites: BTreeMap<String, Site>,
}

impl PartialEq for Sites {
    fn eq(&self, other: &Self) -> bool {
        self.written == other.written
    }
}

impl TryFrom<BTreeMap<String, Written>> for Sites {
    type Error = anyhow::Error;

    /// The song list's tables over the built-in ones, a site at a time.
    fn try_from(own: BTreeMap<String, Written>) -> Result<Self> {
        let mut written = BUILT_IN.written.clone();
        written.extend(own);
        Self::build(written)
    }
}

impl Sites {
    fn build(written: BTreeMap<String, Written>) -> Result<Self> {
        let sites = written
            .iter()
            .map(|(domain, w)| Ok((domain.clone(), site(domain, w)?)))
            .collect::<Result<BTreeMap<_, _>>>()?;
        let mut named = BTreeMap::new();
        for (domain, site) in &sites {
            for alias in &site.aliases {
                if sites.contains_key(alias) {
                    bail!("[sites] `{alias}` is a site of its own and an alias of `{domain}`");
                }
                if let Some(other) = named.insert(alias.clone(), domain.clone()) {
                    bail!("[sites] alias `{alias}` is listed by `{other}` and `{domain}`");
                }
            }
        }
        let mut owners = BTreeMap::new();
        for (domain, site) in &sites {
            for extractor in site.extractors.keys() {
                if let Some(other) = owners.insert(extractor.clone(), domain.clone()) {
                    bail!("[sites] extractor `{extractor}` is listed by `{other}` and `{domain}`");
                }
            }
        }
        Ok(Self { written, sites })
    }
}

/// The site `w` writes for `domain`, or what in it contradicts itself.
fn site(domain: &str, w: &Written) -> Result<Site> {
    if domain_of(domain).as_deref() != Some(domain) {
        bail!("[sites] `{domain}` is no domain, lower-cased and without `www.`");
    }
    let mut kinds = Vec::new();
    for k in &w.kinds {
        if kinds.iter().any(|seen: &Kind| seen.prefix == k.prefix) {
            bail!("[sites.\"{domain}\"] lists the prefix {:?} twice", k.prefix);
        }
        if k.fetch.as_deref().is_some_and(|f| !f.contains("{id}")) {
            bail!("[sites.\"{domain}\"] a `fetch` address must hold {{id}}");
        }
        let id =
            k.id.as_deref()
                .map(Regex::new)
                .transpose()
                .with_context(|| format!("[sites.\"{domain}\"] `id`"))?;
        kinds.push(Kind {
            prefix: k.prefix.clone(),
            id,
            fetch: k.fetch.clone(),
        });
    }
    for (extractor, prefix) in &w.extractors {
        if *extractor != extractor.to_ascii_lowercase() {
            bail!("[sites.\"{domain}\"] extractor `{extractor}` must be lower-case");
        }
        if !kinds.is_empty() && !kinds.iter().any(|k| k.prefix == *prefix) {
            bail!("[sites.\"{domain}\"] extractor `{extractor}` takes a prefix no kind has");
        }
    }
    for alias in &w.aliases {
        if domain_of(alias).as_deref() != Some(alias.as_str()) || alias == domain {
            bail!(
                "[sites.\"{domain}\"] alias `{alias}` is no other domain, lower-cased and without `www.`"
            );
        }
    }
    Ok(Site {
        extractors: w.extractors.clone(),
        kinds,
        aliases: w.aliases.clone(),
    })
}

impl<'de> Deserialize<'de> for Sites {
    /// The song list's tables over the built-in ones, each site checked as
    /// it is read, so an error names the table at fault.
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Own;
        impl<'de> Visitor<'de> for Own {
            type Value = BTreeMap<String, Written>;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a map")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut own = BTreeMap::new();
                while let Some(domain) = map.next_key::<String>()? {
                    let w = map.next_value_seed(Checked(&domain))?;
                    own.insert(domain, w);
                }
                Ok(own)
            }
        }
        let own = d.deserialize_map(Own)?;
        Self::try_from(own).map_err(serde::de::Error::custom)
    }
}

/// A site's table, read and checked for the domain it is listed under.
struct Checked<'a>(&'a str);

impl<'de> DeserializeSeed<'de> for Checked<'_> {
    type Value = Written;

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Written, D::Error> {
        let w = Written::deserialize(d)?;
        site(self.0, &w).map_err(serde::de::Error::custom)?;
        Ok(w)
    }
}

/// The table `new.toml` writes, read once; a test reads it too,
/// so a table that does not read fails the build's tests.
static BUILT_IN: LazyLock<Sites> = LazyLock::new(|| {
    let doc: toml::Table = toml::from_str(crate::defaults::NEW).unwrap_or_default();
    doc.get("sites")
        .cloned()
        .and_then(|t| t.try_into::<BTreeMap<String, Written>>().ok())
        .and_then(|w| Sites::build(w).ok())
        .unwrap_or_else(|| Sites {
            written: BTreeMap::new(),
            sites: BTreeMap::new(),
        })
});

impl Default for Sites {
    fn default() -> Self {
        BUILT_IN.clone()
    }
}

/// The built-in table, which reads the keys an earlier muman named by an
/// extractor it lists wherever a key is read, without a song list's.
#[must_use]
pub fn built_in() -> &'static Sites {
    &BUILT_IN
}

impl Sites {
    /// The site that lists `extractor`, lower-cased, and the prefix its
    /// IDs take.
    #[must_use]
    pub fn of_extractor(&self, extractor: &str) -> Option<(&str, &str)> {
        self.sites.iter().find_map(|(domain, site)| {
            site.extractors
                .get(extractor)
                .map(|prefix| (domain.as_str(), prefix.as_str()))
        })
    }

    /// The site a domain names: the one listing it as an alias, else itself.
    fn site_of_domain(&self, domain: String) -> String {
        self.sites
            .iter()
            .find(|(_, site)| site.aliases.contains(&domain))
            .map_or(domain, |(d, _)| d.clone())
    }

    /// How `key` is named now, where the table names it otherwise: a key
    /// of an extractor it lists, as an earlier muman named sources, by
    /// that extractor's site, and one of an alias by the site that lists it.
    #[must_use]
    pub fn renamed(&self, key: &SourceKey) -> Option<SourceKey> {
        let SourceKey::Remote { site, id } = key else {
            return None;
        };
        let now = match self.of_extractor(site) {
            Some((domain, prefix)) if !site.contains('.') => format!("{domain}:{prefix}{id}"),
            _ => format!("{}:{id}", self.site_of_domain(site.clone())),
        };
        SourceKey::parse(&now).ok().filter(|now| now != key)
    }

    /// The extractor an earlier muman named `key` by, and its ID then: the
    /// first of its site's extractors whose prefix its ID begins with.
    #[must_use]
    pub fn extractor_of(&self, key: &SourceKey) -> Option<(&str, String)> {
        let SourceKey::Remote { site, id } = key else {
            return None;
        };
        let site = self.sites.get(site)?;
        site.extractors
            .iter()
            .filter(|(_, p)| id.starts_with(p.as_str()))
            .max_by_key(|(_, p)| p.len())
            .map(|(e, p)| (e.as_str(), id[p.len()..].to_string()))
    }

    /// The site and the rest of its ID for a key, with the kind it is.
    fn kind_of<'s>(&'s self, key: &SourceKey) -> Option<(&'s Site, Option<&'s Kind>, String)> {
        let SourceKey::Remote { site, id } = key else {
            return None;
        };
        let site = self.sites.get(site)?;
        let kind = site
            .kinds
            .iter()
            .filter(|k| id.starts_with(&k.prefix))
            .max_by_key(|k| k.prefix.len());
        let rest = kind.map_or(id.as_str(), |k| &id[k.prefix.len()..]);
        Some((site, kind, rest.to_string()))
    }

    /// Whether the site a key names takes its ID: any ID of a site the
    /// table does not describe, or of one listing no kinds.
    #[must_use]
    pub fn accepts(&self, key: &SourceKey) -> bool {
        match self.kind_of(key) {
            None => true,
            Some((site, _, _)) if site.kinds.is_empty() => true,
            Some((_, None, _)) => false,
            Some((_, Some(kind), rest)) => kind.id.as_ref().is_none_or(|re| re.is_match(&rest)),
        }
    }

    /// What yt-dlp fetched, by the extractor key it printed, the page
    /// [`crate::source::page`] picks and the ID: named by the site that
    /// lists the extractor, else the site of the page's domain, else the
    /// extractor; a file of yt-dlp's generic extractor by its page, as the
    /// module docs say. The one place a fetched source is named.
    #[must_use]
    pub fn fetched(&self, extractor: &str, page: Option<&str>, id: &str) -> Option<SourceKey> {
        let extractor = extractor.to_ascii_lowercase();
        match page {
            Some(page) if extractor == GENERIC && self.of_extractor(GENERIC).is_none() => {
                self.direct(page)
            }
            _ => self.by_id(&extractor, page, id),
        }
    }

    /// [`Self::fetched`], read as a song lists it: a file of yt-dlp's
    /// generic extractor that an earlier muman named by yt-dlp's ID is
    /// that key's where `recorded`, the address a listed key records it
    /// came from, says the key came from `page`, so it is fetched again
    /// under the key its song lists.
    #[must_use]
    pub fn fetched_as<'r>(
        &self,
        extractor: &str,
        page: Option<&str>,
        id: &str,
        recorded: impl Fn(&SourceKey) -> Option<&'r str>,
    ) -> Option<SourceKey> {
        let now = self.fetched(extractor, page, id)?;
        let before = self
            .by_id(&extractor.to_ascii_lowercase(), page, id)
            .filter(|before| *before != now && page.is_some() && recorded(before) == page);
        Some(match before {
            Some(before) if recorded(&now) != page => before,
            _ => now,
        })
    }

    /// What yt-dlp fetched, named by its ID, as [`Self::fetched`] names it
    /// but a file of yt-dlp's generic extractor, which this names as an
    /// earlier muman did.
    fn by_id(&self, extractor: &str, page: Option<&str>, id: &str) -> Option<SourceKey> {
        let listed = self
            .of_extractor(extractor)
            .map(|(domain, prefix)| (domain.to_string(), prefix.to_string()));
        let paged = page.and_then(domain_of).map(|d| self.site_of_domain(d));
        let (site, prefix) = match (listed, paged) {
            (Some(listed), _) => listed,
            // A file of any address, read by yt-dlp's generic extractor, is
            // none of a described site's kinds, which would misread its ID.
            (None, Some(d)) if extractor == GENERIC && self.sites.contains_key(&d) => {
                (extractor.to_string(), String::new())
            }
            (None, Some(d)) => (d, String::new()),
            (None, None) => (extractor.to_string(), String::new()),
        };
        let key = SourceKey::parse(&format!("{site}:{prefix}{id}")).ok()?;
        self.accepts(&key).then_some(key)
    }

    /// The key of a file yt-dlp's generic extractor fetched from `page`,
    /// the address it was given, as the module docs say.
    fn direct(&self, page: &str) -> Option<SourceKey> {
        if let Some(key) = self.by_fetch(page) {
            return Some(key);
        }
        let text = match domain_of(page) {
            Some(domain)
                if self
                    .sites
                    .contains_key(&self.site_of_domain(domain.clone())) =>
            {
                format!("{GENERIC}:{domain}/{}", file_id(page))
            }
            Some(domain) => format!("{domain}:{}", file_id(page)),
            None => {
                let whole = page.split('#').next().unwrap_or_default();
                format!("{GENERIC}:{}", crate::hash::digest(whole.as_bytes()))
            }
        };
        let key = SourceKey::parse(&text).ok()?;
        self.accepts(&key).then_some(key)
    }

    /// The key of the kind whose `fetch` address `page` is, its `{id}`
    /// read back.
    fn by_fetch(&self, page: &str) -> Option<SourceKey> {
        self.sites.iter().find_map(|(domain, site)| {
            site.kinds.iter().find_map(|kind| {
                let (head, tail) = kind.fetch.as_deref()?.split_once("{id}")?;
                let id = decoded(page.strip_prefix(head)?.strip_suffix(tail)?)?;
                let key = SourceKey::parse(&format!("{domain}:{}{id}", kind.prefix)).ok()?;
                (self.accepts(&key) && self.fetch_url(&key).as_deref() == Some(page)).then_some(key)
            })
        })
    }

    /// The address a key's kind is fetched again from, if it has one.
    #[must_use]
    pub fn fetch_url(&self, key: &SourceKey) -> Option<String> {
        let (_, kind, rest) = self.kind_of(key)?;
        let id: Vec<String> = rest.split('/').map(crate::http::percent_encode).collect();
        Some(kind?.fetch.as_deref()?.replace("{id}", &id.join("/")))
    }

    /// Each kind's `fetch` address, as its site's domain, the kind's
    /// prefix and the address.
    pub fn fetches(&self) -> impl Iterator<Item = (&str, &str, &str)> {
        self.sites.iter().flat_map(|(domain, site)| {
            site.kinds.iter().filter_map(move |k| {
                Some((domain.as_str(), k.prefix.as_str(), k.fetch.as_deref()?))
            })
        })
    }

    /// Every domain the table describes, every alias and every extractor
    /// it lists.
    pub fn schemes(&self) -> impl Iterator<Item = &str> {
        self.sites.iter().flat_map(|(domain, site)| {
            std::iter::once(domain.as_str())
                .chain(site.extractors.keys().map(String::as_str))
                .chain(site.aliases.iter().map(String::as_str))
        })
    }

    /// yt-dlp's `--download-archive` lines for a key, `<extractor> <id>`:
    /// a key of a kind without a prefix, by each of its site's extractors
    /// of no prefix, or one an earlier muman named by its extractor, as is,
    /// but for the generic extractor's, whose ID, a file's name, every file
    /// of that name has.
    #[must_use]
    pub fn archive_line(&self, key: &SourceKey) -> Option<String> {
        let SourceKey::Remote { site, id } = key else {
            return None;
        };
        key.site()?;
        if !site.contains('.') {
            return (site != GENERIC).then(|| format!("{site} {id}\n"));
        }
        let (described, kind, _) = self.kind_of(key)?;
        if kind.is_some_and(|k| !k.prefix.is_empty()) {
            return None;
        }
        let lines = described
            .extractors
            .iter()
            .filter(|(_, p)| p.is_empty())
            .fold(String::new(), |mut lines, (extractor, _)| {
                let _ = writeln!(lines, "{extractor} {id}");
                lines
            });
        (!lines.is_empty()).then_some(lines)
    }
}

/// What tells the file at the address `page` from every other file of
/// its host: the address's path, decoded, where that is all that follows
/// the host and a key holds it in at most [`PATH_BYTES`]; else the digest
/// of all that follows the host, its fragment aside, which no server is
/// sent.
fn file_id(page: &str) -> String {
    let rest = page.split_once("://").map_or(page, |(_, r)| r);
    let rest = rest.split('#').next().unwrap_or_default();
    let (host, after) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
    let port = host.find(':').map_or("", |at| &host[at..]);
    port.is_empty()
        .then(|| after.strip_prefix('/'))
        .flatten()
        .filter(|path| !path.contains('?'))
        .and_then(decoded)
        .filter(|path| path.len() <= PATH_BYTES && crate::source::is_remote_id(path))
        .unwrap_or_else(|| crate::hash::digest(format!("{port}{after}").as_bytes()))
}

/// `path` with each part percent-decoded, where each is UTF-8 holding no
/// `/` of its own, which would read as two parts.
fn decoded(path: &str) -> Option<String> {
    let parts = path
        .split('/')
        .map(|part| {
            let part = percent_encoding::percent_decode_str(part)
                .decode_utf8()
                .ok()?;
            (!part.contains('/')).then(|| part.into_owned())
        })
        .collect::<Option<Vec<String>>>()?;
    Some(parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(text: &str) -> SourceKey {
        SourceKey::parse(text).unwrap()
    }

    #[test]
    fn the_built_in_table_reads() {
        let doc: toml::Table = toml::from_str(crate::defaults::NEW).unwrap();
        let written: BTreeMap<String, Written> = doc["sites"].clone().try_into().unwrap();
        Sites::build(written).unwrap();
        let sites = Sites::default();
        assert!(sites.sites.contains_key(crate::source::YOUTUBE));
        assert!(sites.sites.contains_key("archive.org"));
    }

    #[test]
    fn every_key_an_earlier_muman_named_by_its_extractor_reads_as_before() {
        for (old, now) in [
            ("youtube:vid00000001", "youtube.com:vid00000001"),
            ("youtubetab:OLAK5uy_x", "youtube.com:playlist/OLAK5uy_x"),
            ("archiveorg:item0001", "archive.org:item0001"),
            ("soundcloud:1", "soundcloud.com:1"),
            ("bandcamp:1", "bandcamp.com:1"),
            ("vimeo:1", "vimeo.com:1"),
            ("dailymotion:x1", "dailymotion.com:x1"),
            ("mixcloud:a", "mixcloud.com:a"),
            ("audiomack:a", "audiomack.com:a"),
            ("niconico:sm1", "nicovideo.jp:sm1"),
            ("bilibili:BV1", "bilibili.com:BV1"),
            ("twitter:1", "x.com:1"),
            ("tiktok:1", "tiktok.com:1"),
            ("jamendo:1234567", "jamendo.com:1234567"),
            ("audiustrack:aBc12", "audius.co:aBc12"),
        ] {
            assert_eq!(key(old).to_string(), now);
        }
        assert_eq!(
            key("youtube.com:playlist/OLAK5uy_x").spelled_before(),
            Some(SourceKey::Remote {
                site: "youtubetab".into(),
                id: "OLAK5uy_x".into()
            })
        );
    }

    #[test]
    fn an_alias_names_its_sites_sources_and_a_generic_fetch_names_none() {
        let sites = Sites::default();
        let page = "https://licensing.jamendo.com/en/track/1234567/title";
        assert_eq!(
            sites.fetched("JamendoLicensing", Some(page), "1234567"),
            Some(key("jamendo.com:1234567"))
        );
        assert_eq!(
            sites.renamed(&key("licensing.jamendo.com:1234567")),
            Some(key("jamendo.com:1234567"))
        );
        assert_eq!(sites.renamed(&key("jamendo.com:1234567")), None);
        let mirror = "https://archive.org/download/item-1/01.mp3";
        assert_eq!(
            sites.fetched("Generic", Some(mirror), "01"),
            Some(key("generic:archive.org/download/item-1/01.mp3")),
            "an archive.org kind would read `download` as an item"
        );
        assert_eq!(
            sites.fetched("Generic", Some("https://tunes.example/01.mp3"), "01"),
            Some(key("tunes.example:01.mp3"))
        );
    }

    #[test]
    fn two_files_of_one_name_on_one_host_are_two_sources() {
        let sites = Sites::default();
        let at = |page: &str, id| sites.fetched("Generic", Some(page), id).unwrap();
        let (one, two) = (
            at("https://files.example/disc1/01.mp3", "01"),
            at("https://files.example/disc2/01.mp3", "01"),
        );
        assert_ne!(one, two);
        assert_eq!(one, key("files.example:disc1/01.mp3"));
        assert_eq!(
            at("https://archive.org/download/item-1/01.mp3", "01"),
            key("generic:archive.org/download/item-1/01.mp3")
        );
        assert_ne!(
            at("https://archive.org/download/item-1/01.mp3", "01"),
            at("https://archive.org/download/item-2/01.mp3", "01")
        );
        assert_ne!(
            at("http://files.example:8001/disc1/01.mp3", "01"),
            at("http://files.example:8002/disc1/01.mp3", "01")
        );
        assert_ne!(
            at("https://files.example/get.php?file=1", "get"),
            at("https://files.example/get.php?file=2", "get")
        );
    }

    #[test]
    fn an_address_tells_a_file_by_its_path_else_a_digest() {
        let sites = Sites::default();
        let at = |page: &str| sites.fetched("Generic", Some(page), "x").unwrap();
        assert_eq!(
            at("https://user:pass@files.example/Marlo%20Venn/01%20Lantern.mp3#t=5"),
            key("files.example:Marlo Venn/01 Lantern.mp3")
        );
        for page in [
            "https://files.example/a%2Fb.mp3",
            "https://files.example/a/../b.mp3",
            "https://files.example/a//b.mp3",
            "https://files.example/",
            "https://files.example",
            "https://files.example/a.mp3?token=secret0001",
            "https://files.example:8001/a.mp3",
            &format!("https://files.example/{}.mp3", "a".repeat(PATH_BYTES)),
        ] {
            let id = at(page).id().unwrap().to_string();
            assert!(
                id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()),
                "{page}: {id}"
            );
        }
        assert_ne!(
            at("https://files.example/a%2Fb.mp3"),
            at("https://files.example/a/b.mp3")
        );
        assert_eq!(at("http://localhost:8001/a.mp3").site(), Some("generic"));
    }

    #[test]
    fn a_file_an_earlier_muman_named_by_its_name_alone_keeps_that_key() {
        let sites = Sites::default();
        let page = "https://files.example/disc1/01.mp3";
        let old = key("files.example:01");
        let recorded = |k: &SourceKey| (*k == old).then_some(page);
        assert_eq!(
            sites.fetched_as("Generic", Some(page), "01", recorded),
            Some(old.clone())
        );
        let other = "https://files.example/disc2/01.mp3";
        assert_eq!(
            sites.fetched_as("Generic", Some(other), "01", recorded),
            Some(key("files.example:disc2/01.mp3")),
            "another address of the name is another file"
        );
        assert_eq!(
            sites.fetched_as("Generic", Some(page), "01", |_| None),
            Some(key("files.example:disc1/01.mp3"))
        );
        let mirror = "https://archive.org/download/item-1/01.mp3";
        let old = key("generic:01");
        assert_eq!(
            sites.fetched_as("Generic", Some(mirror), "01", |k| (*k == old)
                .then_some(mirror)),
            Some(old.clone())
        );
    }

    #[test]
    fn a_file_a_kinds_fetch_address_names_is_that_kinds_source() {
        let written: BTreeMap<String, Written> = toml::from_str(
            r#"
            ["tunes.example"]
            kinds = [{ prefix = "", fetch = "http://tunes.example:8001/files/{id}.mp3" }]
            "#,
        )
        .unwrap();
        let sites = Sites::try_from(written).unwrap();
        let listed = key("tunes.example:Night Ferry");
        let page = sites.fetch_url(&listed).unwrap();
        assert_eq!(page, "http://tunes.example:8001/files/Night%20Ferry.mp3");
        assert_eq!(
            sites.fetched("Generic", Some(&page), "Night Ferry"),
            Some(listed)
        );
    }

    #[test]
    fn a_youtube_key_needs_a_video_or_playlist_id() {
        let sites = Sites::default();
        assert!(sites.accepts(&key("youtube.com:-dashid_123")));
        assert!(sites.accepts(&key("youtube.com:playlist/OLAK5uy_x")));
        assert!(!sites.accepts(&key("youtube.com:short")));
        assert!(!sites.accepts(&key("youtube.com:playlist/a.b")));
        assert!(sites.accepts(&key("files.example:anything")));
    }

    #[test]
    fn a_fetched_source_is_named_by_one_site_per_extractor_else_its_page() {
        let sites = Sites::default();
        let at = |extractor, page, id| sites.fetched(extractor, page, id).unwrap().to_string();
        assert_eq!(
            at(
                "Youtube",
                Some("https://music.youtube.com/watch?v=vid00000001"),
                "vid00000001"
            ),
            "youtube.com:vid00000001"
        );
        assert_eq!(
            at("YoutubeTab", None, "OLAK5uy_x"),
            "youtube.com:playlist/OLAK5uy_x"
        );
        assert_eq!(
            at("Bandcamp", Some("https://marlo.bandcamp.com/track/a"), "1"),
            "bandcamp.com:1"
        );
        assert_eq!(
            at("Generic", Some("https://www.files.example/a.mp3"), "a"),
            "files.example:a.mp3"
        );
        assert_eq!(at("Funkwhale", None, "b"), "funkwhale:b");
        assert!(sites.fetched("Youtube", None, "short").is_none());
        assert_eq!(
            at(
                "Jamendo",
                Some("https://licensing.jamendo.com/en/track/1000001/a"),
                "1000001"
            ),
            "jamendo.com:1000001"
        );
        assert_eq!(
            at("AudiusTrack", Some("audius:Abc12"), "Abc12"),
            "audius.co:Abc12"
        );
        assert!(sites.fetched("Niconico", None, "watch").is_none());
    }

    #[test]
    fn a_kind_with_an_address_is_fetched_again_from_it() {
        let sites = Sites::default();
        let url = |k: &str| sites.fetch_url(&key(k));
        assert_eq!(
            url("youtube.com:vid00000001").as_deref(),
            Some("https://www.youtube.com/watch?v=vid00000001")
        );
        assert_eq!(
            url("youtube.com:playlist/OLAK5uy_x").as_deref(),
            Some("https://www.youtube.com/playlist?list=OLAK5uy_x")
        );
        assert_eq!(
            url("archive.org:item-1/Part_1.mp3").as_deref(),
            Some("https://archive.org/details/item-1/Part_1.mp3")
        );
        assert_eq!(
            url("archive.org:item-1/Marlo+Venn_-_Lantern(1).mp3").as_deref(),
            Some("https://archive.org/details/item-1/Marlo%2BVenn_-_Lantern%281%29.mp3")
        );
        assert_eq!(
            url("nicovideo.jp:sm00000001").as_deref(),
            Some("https://www.nicovideo.jp/watch/sm00000001")
        );
        assert_eq!(
            url("jamendo.com:1000001").as_deref(),
            Some("https://www.jamendo.com/track/1000001")
        );
        assert_eq!(url("audius.co:Abc12").as_deref(), Some("audius:Abc12"));
        assert_eq!(url("soundcloud.com:1"), None);
        assert_eq!(url("files.example:a"), None);
    }

    #[test]
    fn yt_dlp_archives_a_source_by_its_extractor_where_known() {
        let sites = Sites::default();
        let line = |k: &str| sites.archive_line(&key(k));
        assert_eq!(
            line("youtube.com:vid00000001").as_deref(),
            Some("youtube vid00000001\n")
        );
        assert_eq!(line("soundcloud.com:1").as_deref(), Some("soundcloud 1\n"));
        assert_eq!(
            line("audius.co:Abc12").as_deref(),
            Some("audius Abc12\naudiustrack Abc12\n")
        );
        assert_eq!(line("funkwhale:b").as_deref(), Some("funkwhale b\n"));
        assert_eq!(line("files.example:a"), None);
        assert_eq!(line("youtube.com:playlist/OLAK5uy_x"), None);
        assert_eq!(line("lrclib:7"), None);
        assert_eq!(
            line("generic:01"),
            None,
            "it would skip every file named 01"
        );
    }

    #[test]
    fn a_site_is_added_as_a_table() {
        let written: BTreeMap<String, Written> = toml::from_str(
            r#"
            ["tunes.example"]
            extractors = { tunes = "", tunesset = "set/" }
            kinds = [
                { prefix = "", id = "^[0-9]+$", fetch = "https://tunes.example/t/{id}" },
                { prefix = "set/", fetch = "https://tunes.example/s/{id}" },
            ]
            "#,
        )
        .unwrap();
        let sites = Sites::try_from(written).unwrap();
        assert!(sites.fetch_url(&key("youtube.com:vid00000001")).is_some());
        let k = sites.fetched("Tunes", None, "42").unwrap();
        assert_eq!(k.to_string(), "tunes.example:42");
        assert_eq!(
            sites.fetch_url(&k).as_deref(),
            Some("https://tunes.example/t/42")
        );
        assert!(sites.fetched("Tunes", None, "x1").is_none());
        let set = sites.fetched("TunesSet", None, "a").unwrap();
        assert_eq!(set.to_string(), "tunes.example:set/a");
        assert_eq!(sites.archive_line(&k).as_deref(), Some("tunes 42\n"));
    }

    #[test]
    fn a_table_that_contradicts_itself_is_refused() {
        for bad in [
            r#"["Tunes.example"]"#,
            "[\"tunes.example\"]\nkinds = [{ prefix = \"\" }, { prefix = \"\" }]",
            "[\"tunes.example\"]\nkinds = [{ fetch = \"https://tunes.example/\" }]",
            "[\"tunes.example\"]\nkinds = [{ id = \"(\" }]",
            "[\"tunes.example\"]\nextractors = { Tunes = \"\" }",
            "[\"tunes.example\"]\nextractors = { tunes = \"x/\" }\nkinds = [{}]",
            "[\"a.example\"]\nextractors = { t = \"\" }\n[\"b.example\"]\nextractors = { t = \"\" }",
        ] {
            let written: BTreeMap<String, Written> = toml::from_str(bad).unwrap();
            assert!(Sites::build(written).is_err(), "{bad}");
        }
    }
}
