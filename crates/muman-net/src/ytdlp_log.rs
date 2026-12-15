//! yt-dlp's output, never passed through as it is: each line is said to
//! come from yt-dlp, its errors and warnings become muman's own, and
//! its progress goes into the run's step, counting each video it
//! finishes; on a terminal with no status line, it is one line rewritten
//! in place. Every line is shown as [`crate::ui::printable`] makes it,
//! since a video's title is the uploader's to choose and can hold what a
//! terminal acts on.
//!
//! Two kinds of line are also noted for the fetch to act on
//! ([`Relay::flags`]). One says yt-dlp could not read a site as it is
//! now: YouTube changes what it serves within months, and a yt-dlp
//! behind it fails with "Sign in to confirm you're not a bot", a failed
//! `nsig` extraction, a format that is not available or a 403, which
//! the next yt-dlp release most often reads again, so a fetch that fails
//! with one says to update it. The other says muman's own postprocessors
//! did not load, as a plugin folder yt-dlp refuses or a postprocessor
//! it does not know: the fetch is run again without them, since album
//! art and caption filtering are worth less than the download.
//!
//! Each is read only from the lines that report a failure, in the form
//! yt-dlp writes them: the first from its `ERROR:` and `WARNING:` lines,
//! the second from the last line of the traceback Python writes to
//! stderr as yt-dlp stops before fetching anything, as
//! `ValueError: Invalid plugin directory: <folder>` or
//! `KeyError: 'AlbumArtPP'`. A progress line carries a title the uploader
//! chose, and `-v` in `[ytdlp] args` names the plugin folder in a
//! `[debug]` line, so a line that only mentions either says nothing.

use std::io::Write;

use crate::ui::Style;

use crate::runner::Line;

/// What every progress line starts with, so it is told from the rest.
const PROGRESS: &str = "muman-progress";

/// Texts of a yt-dlp that reads a site no longer, in its errors and
/// warnings.
const STALE: [&str; 6] = [
    "not a bot",
    "nsig extraction failed",
    "Requested format is not available",
    "Unable to extract",
    "Some formats may be missing",
    "HTTP Error 403",
];

/// Texts of an error that reached no server: a name that does not
/// resolve, a connection refused or timed out, a proxy failing to connect,
/// as Python's socket and urllib3 word them on every platform.
const UNREACHABLE: [&str; 9] = [
    "Unable to connect to proxy",
    "Failed to establish a new connection",
    "Temporary failure in name resolution",
    "Name or service not known",
    "nodename nor servname",
    "getaddrinfo failed",
    "Connection refused",
    "Network is unreachable",
    "No route to host",
];

/// Whether a yt-dlp error says it reached no server, as when the network
/// or a proxy is down: every other request would fail alike, as an
/// unreachable lookup does ([`crate::http::TransportError::Unreachable`]).
#[must_use]
pub fn unreachable(line: &str) -> bool {
    UNREACHABLE.iter().any(|t| line.contains(t))
}

/// What a fetch learns from yt-dlp's lines beyond the files it finished.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Flags {
    /// An error or warning that a newer yt-dlp most often clears.
    pub stale: bool,
    /// muman's postprocessors did not load.
    pub plugins_failed: bool,
}

/// Whether a line says muman's postprocessors did not load: the last of
/// the traceback Python writes to stderr as yt-dlp stops, for a plugin
/// folder refused or one of [`crate::plugins::POSTPROCESSORS`] not found.
fn plugins_failed(line: Line<'_>) -> bool {
    let Line::Err(text) = line else {
        return false;
    };
    let text = text.trim_end();
    text.starts_with("ValueError: Invalid plugin directory: ")
        || crate::plugins::POSTPROCESSORS
            .iter()
            .any(|pp| text == format!("KeyError: '{pp}PP'"))
}

/// The yt-dlp options that write progress as one parsable line each.
#[must_use]
pub fn progress_args() -> [String; 3] {
    [
        "--newline".to_string(),
        "--progress-template".to_string(),
        format!(
            "download:{PROGRESS}\t%(progress._percent_str)s\t%(progress._total_bytes_str,progress._total_bytes_estimate_str)s\t%(progress._speed_str)s\t%(info.title)s"
        ),
    ]
}

/// Relays one yt-dlp run's lines to `out`.
pub struct Relay<'a, W: Write> {
    out: &'a mut W,
    /// Whether `out` is a terminal, where a line can be rewritten.
    live: bool,
    /// The width of the line now showing, to blank what a shorter one
    /// leaves.
    shown: usize,
    /// The terminal's width in columns, which a status line must stay
    /// under or it wraps and can no longer be rewritten in place.
    columns: usize,
    /// The step the downloads count towards.
    step: Option<&'a crate::progress::Step>,
    /// The video downloading now; another's progress means it is done.
    title: Option<String>,
    flags: Flags,
}

impl<'a, W: Write> Relay<'a, W> {
    // Asks the terminal on stderr how wide yt-dlp's line may be.
    #[expect(clippy::disallowed_methods)]
    pub fn new(out: &'a mut W, live: bool) -> Self {
        let columns = terminal_size::terminal_size_of(std::io::stderr())
            .map_or(80, |(w, _)| usize::from(w.0));
        Self {
            out,
            live,
            shown: 0,
            columns,
            step: None,
            title: None,
            flags: Flags::default(),
        }
    }

    #[must_use]
    pub fn flags(&self) -> Flags {
        self.flags
    }

    /// Count each video yt-dlp finishes towards `step`, and say what it is
    /// downloading in it.
    #[must_use]
    pub fn counting(mut self, step: &'a crate::progress::Step) -> Self {
        self.step = Some(step);
        self
    }

    pub fn line(&mut self, line: Line<'_>) {
        let text = match line {
            Line::Out(t) | Line::Err(t) => t.trim_end(),
        };
        if text.is_empty() {
            return;
        }
        self.flags.plugins_failed |= plugins_failed(line);
        if let Some(rest) = text.strip_prefix("ERROR:") {
            self.flags.stale |= STALE.iter().any(|s| rest.contains(s));
            self.settle();
            let _ = crate::ui::error(self.out, &format!("yt-dlp: {}", rest.trim()));
        } else if let Some(rest) = text.strip_prefix("WARNING:") {
            self.flags.stale |= STALE.iter().any(|s| rest.contains(s));
            self.settle();
            let _ = crate::ui::warning(self.out, &format!("yt-dlp: {}", rest.trim()));
        } else if let Some(progress) = text.strip_prefix(PROGRESS) {
            if let Some(step) = self.step {
                let title = progress.split('\t').nth(4).map(|t| t.trim().to_string());
                if self.title.is_some() && title != self.title {
                    step.advance(1);
                }
                self.title = title;
                step.note(progress_line(progress).trim_start_matches("yt-dlp: "));
            }
            if self.live {
                self.status(&progress_line(progress));
            }
        } else if self.live {
            self.status(&format!("yt-dlp: {text}"));
        } else {
            let _ = crate::ui::relayed(self.out, &format!("yt-dlp: {text}"));
        }
    }

    /// Show `text` in place of the line now showing, cut to fit a line;
    /// a wide character such as a CJK one takes two columns.
    fn status(&mut self, text: &str) {
        let mut width = 0;
        let text: String = crate::ui::printable(text)
            .chars()
            .take_while(|c| {
                width += unicode_width::UnicodeWidthChar::width(*c).unwrap_or(0);
                width < self.columns
            })
            .collect();
        let width = unicode_width::UnicodeWidthStr::width(text.as_str());
        let pad = " ".repeat(self.shown.saturating_sub(width));
        let _ = write!(self.out, "\r{}{pad}", Style::Muted.paint(&text));
        let _ = self.out.flush();
        self.shown = width;
    }

    /// Blank the line now showing, so the next message starts clean.
    pub fn settle(&mut self) {
        if self.shown > 0 {
            let _ = write!(self.out, "\r{}\r", " ".repeat(self.shown));
            let _ = self.out.flush();
            self.shown = 0;
        }
    }
}

impl<W: Write> std::fmt::Debug for Relay<'_, W> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Relay")
            .field("live", &self.live)
            .finish_non_exhaustive()
    }
}

impl<W: Write> Drop for Relay<'_, W> {
    fn drop(&mut self) {
        self.settle();
        if let Some(step) = self.step.filter(|_| self.title.is_some()) {
            step.advance(1);
        }
    }
}

/// `yt-dlp: <title>  45.0% of 12.3MiB at 3.1MiB/s` from the template's
/// tab-separated fields.
fn progress_line(fields: &str) -> String {
    let parts: Vec<&str> = fields.split('\t').map(str::trim).collect();
    let field = |n: usize| {
        parts
            .get(n)
            .copied()
            .filter(|s| !s.is_empty() && *s != "NA" && *s != "N/A")
    };
    let mut line = format!("yt-dlp: {}", field(4).unwrap_or("downloading"));
    for (at, before) in [(1, "  "), (2, " of "), (3, " at ")] {
        if let Some(value) = field(at) {
            line.push_str(before);
            line.push_str(value);
        }
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    fn relay(lines: &[Line<'_>], live: bool) -> String {
        let mut out = Vec::new();
        {
            let mut r = Relay::new(&mut out, live);
            for l in lines {
                r.line(*l);
            }
        }
        String::from_utf8(out).unwrap()
    }

    fn plain(s: &str) -> String {
        crate::ui::plain(s)
    }

    #[test]
    fn a_site_read_no_longer_and_plugins_not_loaded_are_noted() {
        let flags = |lines: &[Line<'_>]| {
            let mut out = Vec::new();
            let mut r = Relay::new(&mut out, false);
            for l in lines {
                r.line(*l);
            }
            r.flags()
        };
        assert_eq!(
            flags(&[Line::Err(
                "ERROR: [youtube] vid00000001: Sign in to confirm you’re not a bot."
            )]),
            Flags {
                stale: true,
                plugins_failed: false
            }
        );
        assert!(
            flags(&[Line::Err(
                "WARNING: [youtube] vid00000001: nsig extraction failed"
            )])
            .stale
        );
        assert!(!flags(&[Line::Out("[youtube] vid00000001: not a bot in sight")]).stale);
        assert!(flags(&[Line::Err("ValueError: Invalid plugin directory: /x")]).plugins_failed);
        assert!(flags(&[Line::Err("KeyError: 'AlbumArtPP'")]).plugins_failed);
        assert!(
            !flags(&[Line::Err("ERROR: [youtube] vid00000001: Video unavailable")]).plugins_failed
        );
    }

    #[test]
    fn only_python_s_last_word_on_stderr_says_the_postprocessors_did_not_load() {
        let failed = |line: Line<'_>| {
            let mut out = Vec::new();
            let mut r = Relay::new(&mut out, false);
            r.line(line);
            r.flags().plugins_failed
        };
        assert!(failed(Line::Err(
            "ValueError: Invalid plugin directory: /cache/yt-dlp-plugins/0123"
        )));
        assert!(failed(Line::Err("KeyError: 'OriginalSubsPP'")));
        let title = "Lantern Weather (yt_dlp_plugins) ValueError: Invalid plugin directory: x";
        for told in [
            Line::Err(
                "[debug] Plugin directories: /cache/yt-dlp-plugins/0123/muman/yt_dlp_plugins",
            ),
            Line::Err(
                "  File \"/cache/yt-dlp-plugins/0123/muman/yt_dlp_plugins/postprocessor/album_art.py\"",
            ),
            Line::Out(&format!("{PROGRESS}\t50%\t1MiB\t1MiB/s\t{title}")),
            Line::Out(&format!("[download] {title}")),
            Line::Out("ValueError: Invalid plugin directory: x"),
            Line::Out("KeyError: 'AlbumArtPP'"),
            Line::Err("KeyError: 'SomeoneElsesPP'"),
        ] {
            assert!(!failed(told), "{told:?}");
        }
    }

    #[test]
    fn every_line_is_said_to_come_from_yt_dlp() {
        let text = plain(&relay(
            &[
                Line::Out("[youtube] abc: Downloading webpage"),
                Line::Err("WARNING: [youtube] slow"),
                Line::Err("ERROR: [youtube] abc: Video unavailable"),
            ],
            false,
        ));
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            lines,
            [
                "yt-dlp: [youtube] abc: Downloading webpage",
                "yt-dlp: [youtube] slow",
                "yt-dlp: [youtube] abc: Video unavailable",
            ]
        );
    }

    #[test]
    fn progress_is_one_rewritten_line_on_a_terminal_and_nothing_elsewhere() {
        let p1 = format!("{PROGRESS}\t  4.0%\t12.30MiB\t3.10MiB/s\tSong");
        let p2 = format!("{PROGRESS}\t100.0%\t12.30MiB\t   N/A\tSong");
        let live = plain(&relay(&[Line::Out(&p1), Line::Out(&p2)], true));
        assert!(!live.contains('\n'), "{live:?}");
        assert!(
            live.contains("\ryt-dlp: Song  4.0% of 12.30MiB at 3.10MiB/s"),
            "{live:?}"
        );
        assert!(
            live.contains("\ryt-dlp: Song  100.0% of 12.30MiB"),
            "{live:?}"
        );
        assert!(
            live.ends_with('\r'),
            "cleared once the run is over: {live:?}"
        );
        assert_eq!(relay(&[Line::Out(&p1)], false), "");
    }

    #[test]
    fn a_title_on_the_rewritten_line_is_printable() {
        let p = format!("{PROGRESS}\t50%\t1MiB\t1MiB/s\tSong \x1b]0;X\x07");
        let live = plain(&relay(&[Line::Out(&p)], true));
        assert!(
            live.starts_with("\ryt-dlp: Song �]0;X�  50% of 1MiB at 1MiB/s"),
            "{live:?}"
        );
    }

    #[test]
    fn an_error_clears_the_progress_line_first() {
        let p = format!("{PROGRESS}\t50%\t1MiB\t1MiB/s\tSong");
        let text = plain(&relay(&[Line::Out(&p), Line::Err("ERROR: gone")], true));
        let at = text.find("yt-dlp: gone").unwrap();
        assert!(text[..at].ends_with('\r'), "{text:?}");
    }
}
