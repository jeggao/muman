//! The subprocess seam: every yt-dlp, aria2c, ffmpeg and ffprobe call
//! goes through [`Runner`], so tests drive the pipeline without spawning
//! one; [`System`] is the one that spawns, with each tool as
//! [`crate::tools`] finds it from the song list's `[tools.*]`.
//!
//! Every program [`System`] starts is held in `LIVE` until it has been
//! waited for, so a signal that stops muman stops them too ([`stop`]):
//! a `kill` or a service manager's stop reaches muman alone, and
//! aria2c, left behind, would go on fetching into the home. Once
//! [`stop`] begins nothing more starts, so none is spawned between it
//! and the exit. While a program of the user's own runs in the terminal,
//! as an editor, a signal is that program's to answer ([`Interactive`]):
//! Ctrl-C in vim is no stop.
//!
//! What those programs started is stopped with them where the system
//! allows. On Unix each starts in a process group of its own, and
//! [`stop`] kills the whole group: a hook's background job, the ffmpeg
//! a yt-dlp started, the program a wrapper script runs. A Ctrl-C at the
//! terminal so reaches muman alone, which stops each group. On Windows
//! the program muman started is ended alone: a job object would hold
//! what it starts, and no safe interface offers one, so what it started
//! runs on, though a Ctrl-C at the console reaches every program there.
//!
//! A program streamed is waited for, not what it leaves running: a
//! background job it started, as a hook's `mpc update &` or a daemon,
//! holds its pipes open, so once it exits they are read for
//! [`AFTER_EXIT`] more at most, for what it wrote last, and let go.
//!
//! What a program says can follow what it reads: ffmpeg says a line for
//! each packet it cannot decode, of which a small file can name
//! millions, and yt-dlp prints a playlist's title however long its site
//! made it. So of a program's stderr only the end is kept
//! ([`STDERR_KEPT`]), and of a line only its start ([`LONGEST_LINE`]),
//! far past the one line yt-dlp's `--dump-json` says a video in.
//! ffprobe unpacks a compressed tag, 160 KB of an MP3 to 150 MB of its
//! answer, so one past [`MOST_PROBED`] is refused and ffprobe stopped.

use std::borrow::Cow;
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

use shared_child::SharedChild;

use anyhow::{Context, Result, anyhow};

use crate::tools::{self, Found, Named, Status, Tool, ToolError};

/// Every program started and not yet waited for, and whether muman is
/// stopping, which refuses any more.
static LIVE: Mutex<(bool, Vec<Arc<SharedChild>>)> = Mutex::new((false, Vec::new()));

/// How many programs of the user's own run in the terminal now.
static INTERACTIVE: AtomicUsize = AtomicUsize::new(0);

/// The exit code of a run a signal stopped: 128 and SIGINT's number, as
/// shells report a program Ctrl-C stopped.
pub const STOPPED_EXIT: u8 = 130;

/// Stop every program muman started and start no more: what a signal
/// does before muman exits. `false` while a program of the user's own
/// runs in the terminal, whose signal it is.
pub fn stop() -> bool {
    if INTERACTIVE.load(Ordering::SeqCst) > 0 {
        return false;
    }
    let mut live = LIVE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    live.0 = true;
    for child in &live.1 {
        end(child);
    }
    true
}

/// [`stop`], then exit with [`STOPPED_EXIT`]: what Ctrl-C or a signal to
/// stop does, at a prompt too. Returns while a program of the user's own
/// runs in the terminal.
pub fn stop_and_exit() {
    if stop() {
        std::process::exit(i32::from(STOPPED_EXIT));
    }
}

/// Kill `child` and, on Unix, every program in its process group.
fn end(child: &SharedChild) {
    #[cfg(unix)]
    if let Ok(group) = i32::try_from(child.id()) {
        let _ = nix::sys::signal::killpg(
            nix::unistd::Pid::from_raw(group),
            nix::sys::signal::Signal::SIGKILL,
        );
    }
    let _ = child.kill();
}

/// Held while a program of the user's own runs in the terminal, so a
/// signal is left to it.
#[derive(Debug)]
pub struct Interactive(());

impl Interactive {
    #[must_use]
    pub fn begin() -> Self {
        INTERACTIVE.fetch_add(1, Ordering::SeqCst);
        Self(())
    }
}

impl Drop for Interactive {
    fn drop(&mut self) {
        INTERACTIVE.fetch_sub(1, Ordering::SeqCst);
    }
}

/// A program started and held in [`LIVE`] until dropped.
struct Spawned(Arc<SharedChild>);

impl Spawned {
    fn new(command: &mut Command, cmd: &[OsString]) -> Result<Self> {
        let mut live = LIVE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        anyhow::ensure!(!live.0, "muman is stopping; {} was not started", name(cmd));
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(command, 0);
        let child = Arc::new(
            SharedChild::spawn(command).with_context(|| format!("spawning {}", name(cmd)))?,
        );
        live.1.push(Arc::clone(&child));
        Ok(Self(child))
    }

    /// Wait for it: its exit, its stdout, and the end of its stderr
    /// ([`Self::said_last`]); stopped and refused, as `cmd`, once it writes
    /// more than `most` bytes to stdout.
    fn output(self, cmd: &[OsString], most: u64) -> Result<(ExitStatus, Vec<u8>, Vec<u8>)> {
        let said = self.said_last();
        let mut stdout = Vec::new();
        if let Some(out) = self.0.take_stdout() {
            let _ = out.take(most.saturating_add(1)).read_to_end(&mut stdout);
        }
        if stdout.len() as u64 > most {
            end(&self.0);
            let _ = self.0.wait();
            anyhow::bail!("{} wrote more than {}", name(cmd), crate::units::Size(most));
        }
        Ok((self.0.wait()?, stdout, said()))
    }

    /// Its stderr read on a thread of its own, so a program writing much
    /// to it never stalls: what waits for its end, the last
    /// [`STDERR_KEPT`] bytes.
    fn said_last(&self) -> impl FnOnce() -> Vec<u8> + use<> {
        let reading = self
            .0
            .take_stderr()
            .map(|pipe| std::thread::spawn(move || last_of(pipe)));
        || reading.and_then(|t| t.join().ok()).unwrap_or_default()
    }
}

impl Drop for Spawned {
    fn drop(&mut self) {
        let mut live = LIVE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        live.1.retain(|c| !Arc::ptr_eq(c, &self.0));
    }
}

/// One line a streamed program wrote, without its line ending.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Line<'a> {
    Out(&'a str),
    Err(&'a str),
}

/// `Sync`, as library builds and lookups run on several threads.
pub trait Runner: Sync {
    /// Run to completion with stdout discarded; an error carries the
    /// tail of stderr.
    fn run(&self, cmd: &[OsString]) -> Result<()>;

    /// Run to completion and return stdout.
    fn output(&self, cmd: &[OsString]) -> Result<Vec<u8>>;

    /// Run with each line it writes, on either stream, handed to
    /// `on_line` as it arrives. Returns whether it exited successfully.
    fn stream(&self, cmd: &[OsString], on_line: &mut dyn FnMut(Line<'_>)) -> Result<bool>;

    /// Run to completion with stdout handed to `on_bytes` as it arrives,
    /// in pieces of any size; an error carries the tail of stderr. One
    /// that cannot stream hands it over whole at the end.
    fn pipe(&self, cmd: &[OsString], on_bytes: &mut dyn FnMut(&[u8])) -> Result<()> {
        self.output(cmd).map(|out| on_bytes(&out))
    }

    /// The Chromaprint words of the audio `fingerprint::output` decoded
    /// to `pcm`. Tests answer with chosen prints instead of computing.
    fn fingerprint(&self, pcm: &Path) -> Result<Vec<u32>> {
        crate::fingerprint::compute(pcm)
    }

    /// [`Self::stream`] with `env` added to the program's environment, and
    /// its stdout and stderr one pipe, so their lines keep the order they
    /// were written in, each a [`Line::Out`].
    fn stream_env(
        &self,
        cmd: &[OsString],
        env: &[(String, String)],
        on_line: &mut dyn FnMut(Line<'_>),
    ) -> Result<bool> {
        let _ = env;
        self.stream(cmd, on_line)
    }

    /// The tool called `name` as this runner finds it, for `info`; a
    /// runner that runs no real program names none.
    fn tool(&self, name: &str) -> Option<Status> {
        let _ = name;
        None
    }

    /// Fail now, with [`ToolError`], when the tool called `name` cannot
    /// be found or is below its floor, so a run that needs it stops
    /// before its first song rather than failing every one; a runner that
    /// runs no real program has every one.
    fn require(&self, name: &str) -> Result<()> {
        let _ = name;
        Ok(())
    }
}

/// The production runner. Commands name a tool by its bare name; each
/// is found and its version read the first time it runs
/// ([`crate::tools`]), so a run that never fetches never needs yt-dlp.
#[derive(Debug)]
pub struct System {
    /// Each of [`tools::TOOLS`] as the song list names it.
    named: [Named; tools::TOOLS.len()],
    found: [OnceLock<Result<Found, ToolError>>; tools::TOOLS.len()],
}

impl Default for System {
    fn default() -> Self {
        Self::new(tools::TOOLS.each_ref().map(Named::default_for))
    }
}

impl System {
    /// Each of [`tools::TOOLS`] run as `named` names it, in that order.
    #[must_use]
    pub fn new(named: [Named; tools::TOOLS.len()]) -> Self {
        Self {
            named,
            found: Default::default(),
        }
    }

    /// The tool at `index` of [`tools::TOOLS`], found and checked once.
    fn tool(&self, index: usize) -> Result<&Found, ToolError> {
        let tool = &tools::TOOLS[index];
        self.found[index]
            .get_or_init(|| locate(tool, std::env::var_os(tool.variable), &self.named[index]))
            .as_ref()
            .map_err(Clone::clone)
    }

    /// `cmd` with its tool resolved, ready to spawn.
    // Every program muman runs is started here.
    #[expect(clippy::disallowed_methods)]
    fn command(&self, cmd: &[OsString]) -> Result<Command> {
        let tool = tools::TOOLS.iter().position(|t| cmd[0] == t.name);
        let program: Vec<OsString> = match tool {
            Some(i) => self.tool(i)?.command.clone(),
            None => vec![cmd[0].clone()],
        };
        let mut command = Command::new(&program[0]);
        command.args(&program[1..]);
        if tool.is_some() {
            command.env(ELSEWHERE, "1");
        }
        if cmd[0] == "yt-dlp" {
            // yt-dlp finds ffmpeg on PATH only; tell it which one muman uses.
            if let Ok(Found {
                command: ffmpeg, ..
            }) = self.tool(0)
            {
                command.arg("--ffmpeg-location").arg(&ffmpeg[0]);
            }
            python(&mut command, &program);
        }
        command.args(&cmd[1..]).stdin(Stdio::null());
        Ok(command)
    }
}

/// The variable that has Windows, and cmd.exe above all, look for a
/// program a tool starts on `PATH` alone, not in the current folder
/// first: a `.cmd` wrapper's `python` could else be one a downloaded
/// folder holds. Other systems never look there. A hook is started
/// without it, as its author may mean a program beside where muman runs.
const ELSEWHERE: &str = "NoDefaultCurrentDirectoryInExePath";

/// Python writes a pipe in the legacy code page on Windows, which
/// mangles any path outside it; UTF-8 everywhere. Run as a module, as
/// `python -m yt_dlp` is, it looks for that module, yt-dlp's plugins and
/// its own library in the current folder first, so a downloaded folder
/// muman is run in could hold code of its author's; `PYTHONSAFEPATH`,
/// since Python 3.11, leaves that folder out ([`runs_module`]).
fn python(command: &mut Command, words: &[OsString]) {
    command
        .env("PYTHONUTF8", "1")
        .env("PYTHONIOENCODING", "utf-8");
    if runs_module(words) {
        command.env("PYTHONSAFEPATH", "1");
    }
}

/// Whether `words`, a command, starts a Python on a module where muman is
/// run: none started on a script, which may load what lies beside it, nor
/// after a word that is an option, as `env -C /src/yt-dlp python3 -m
/// yt_dlp` and `sh -c` name the folder the module is in.
fn runs_module(words: &[OsString]) -> bool {
    let is_python = |w: &&OsString| {
        let name = Path::new(w).file_name().map(|n| n.to_string_lossy());
        name.is_some_and(|n| {
            let n = n.to_ascii_lowercase();
            !n.contains(char::is_whitespace)
                && (n.starts_with("python") || ["py", "py.exe"].contains(&n.as_str()))
        })
    };
    // Python reads `-um` as `-u -m`; what follows an X or W is its value.
    let module = |w: &OsString| {
        w.to_string_lossy().strip_prefix('-').is_some_and(|flags| {
            (flags.chars())
                .take_while(|c| c.is_ascii_alphanumeric() && !"XW".contains(*c))
                .any(|c| "mc".contains(c))
        })
    };
    let before = words.iter().take_while(|w| !is_python(w)).count();
    let (before, python) = words.split_at(before);
    !before.iter().any(|w| w.to_string_lossy().starts_with('-'))
        && python.iter().skip(1).any(module)
}

/// `tool` as `variable`, this machine's, names it, else as `named` does,
/// with its version read and, where `named` asks, checked.
fn locate(
    tool: &'static Tool,
    variable: Option<OsString>,
    named: &Named,
) -> Result<Found, ToolError> {
    let variable = variable.filter(|v| !v.is_empty());
    let missing = ToolError::Missing {
        tool,
        named: named.other_than(tool).filter(|_| variable.is_none()),
    };
    let command = tools::find(variable, named).ok_or(missing)?;
    match version_of(tool, &command) {
        Ok(printed) => tools::accept(tool, command, &printed, named.version_check),
        Err(_) if !named.version_check => Ok(Found {
            command,
            version: None,
        }),
        Err(e) => Err(e),
    }
}

/// What `tool`, started by `command`, prints for its version flag.
// Runs a tool for its version.
#[expect(clippy::disallowed_methods)]
fn version_of(tool: &'static Tool, command: &[OsString]) -> Result<String, ToolError> {
    let program = command[0].to_string_lossy().into_owned();
    let unusable = |error: String| ToolError::Unusable {
        tool,
        program: program.clone(),
        error,
    };
    let mut version = Command::new(&command[0]);
    version
        .args(&command[1..])
        .arg(tool.version_flag)
        .env(ELSEWHERE, "1")
        .stdin(Stdio::null());
    if tool.name == "yt-dlp" {
        python(&mut version, command);
    }
    version.stdout(Stdio::piped()).stderr(Stdio::piped());
    let (status, stdout, stderr) = Spawned::new(&mut version, command)
        .and_then(|v| v.output(command, MOST_PROBED))
        .map_err(|e| unusable(format!("{e:#}")))?;
    if !status.success() {
        let stderr = String::from_utf8_lossy(&stderr);
        let said = stderr.lines().last().unwrap_or_default().trim();
        return Err(unusable(format!(
            "exit {}{}{said}",
            status.code().unwrap_or(-1),
            if said.is_empty() { "" } else { ", " }
        )));
    }
    Ok(String::from_utf8_lossy(&stdout).into_owned())
}

impl Runner for System {
    fn run(&self, cmd: &[OsString]) -> Result<()> {
        self.output(cmd).map(drop)
    }

    fn output(&self, cmd: &[OsString]) -> Result<Vec<u8>> {
        let mut command = self.command(cmd)?;
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        let most = if cmd[0] == "ffprobe" {
            MOST_PROBED
        } else {
            u64::MAX
        };
        let (status, stdout, stderr) = Spawned::new(&mut command, cmd)?.output(cmd, most)?;
        if status.success() {
            return Ok(stdout);
        }
        Err(failed(cmd, status, &stderr))
    }

    fn pipe(&self, cmd: &[OsString], on_bytes: &mut dyn FnMut(&[u8])) -> Result<()> {
        let mut command = self.command(cmd)?;
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        let child = Spawned::new(&mut command, cmd)?;
        let said = child.said_last();
        if let Some(mut out) = child.0.take_stdout() {
            let mut buf = vec![0; 64 * 1024];
            loop {
                match out.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => on_bytes(&buf[..n]),
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(e) => return Err(e).with_context(|| format!("reading {}", name(cmd))),
                }
            }
        }
        let stderr = said();
        let status = child.0.wait()?;
        if status.success() {
            Ok(())
        } else {
            Err(failed(cmd, status, &stderr))
        }
    }

    fn stream(&self, cmd: &[OsString], on_line: &mut dyn FnMut(Line<'_>)) -> Result<bool> {
        let mut command = self.command(cmd)?;
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        let child = Spawned::new(&mut command, cmd)?;
        let (tx, rx) = mpsc::sync_channel(AHEAD);
        if let Some(r) = child.0.take_stdout() {
            reader(r, true, tx.clone());
        }
        if let Some(r) = child.0.take_stderr() {
            reader(r, false, tx.clone());
        }
        relayed(&child, tx, &rx, on_line)
    }

    fn stream_env(
        &self,
        cmd: &[OsString],
        env: &[(String, String)],
        on_line: &mut dyn FnMut(Line<'_>),
    ) -> Result<bool> {
        let mut command = self.command(cmd)?;
        let (pipe, write) = std::io::pipe().context("making a pipe")?;
        command
            .envs(env.iter().map(|(k, v)| (k, v)))
            .stdout(write.try_clone().context("making a pipe")?)
            .stderr(write);
        let child = Spawned::new(&mut command, cmd)?;
        // It holds muman's copies of the pipe's end, which would keep the
        // pipe open once the program's close.
        drop(command);
        let (tx, rx) = mpsc::sync_channel(AHEAD);
        reader(pipe, true, tx.clone());
        relayed(&child, tx, &rx, on_line)
    }

    fn tool(&self, name: &str) -> Option<Status> {
        let index = tools::TOOLS.iter().position(|t| t.name == name)?;
        Some(Status {
            tool: &tools::TOOLS[index],
            found: self.tool(index).cloned(),
        })
    }

    fn require(&self, name: &str) -> Result<()> {
        let index = tools::TOOLS
            .iter()
            .position(|t| t.name == name)
            .ok_or_else(|| anyhow!("{name} is not a tool muman runs"))?;
        self.tool(index).map(drop).map_err(Into::into)
    }
}

/// A program muman ran that ended in failure: its name, its exit code,
/// none when a signal stopped it, and the last line it said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exited {
    pub program: String,
    pub code: Option<i32>,
    pub said: String,
}

impl Exited {
    /// Whether it ended for no fault of what it read: stopped by a
    /// signal, or exiting with a code past 128, as a shell says a program
    /// a signal stopped did. The same file may read the next time.
    #[must_use]
    pub fn by_chance(&self) -> bool {
        self.code.is_none_or(|c| c > 128)
    }
}

impl std::fmt::Display for Exited {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.code {
            Some(code) => write!(f, "{} failed (exit {code}): {}", self.program, self.said),
            None => write!(
                f,
                "{} failed (stopped by a signal): {}",
                self.program, self.said
            ),
        }
    }
}

impl std::error::Error for Exited {}

/// Whether `e` says nothing of the file a program read: a program a
/// signal stopped, or one that could not be started.
#[must_use]
pub fn by_chance(e: &anyhow::Error) -> bool {
    e.chain().any(|c| {
        c.downcast_ref::<Exited>().is_some_and(Exited::by_chance)
            || c.downcast_ref::<std::io::Error>().is_some()
    })
}

/// The error of `cmd` exiting with `status`, in one line: the last line
/// of `stderr` that says anything, where ffmpeg and ffprobe say what
/// stopped them. The lines before it go to a trace, not to every sync
/// that meets the same file.
fn failed(cmd: &[OsString], status: std::process::ExitStatus, stderr: &[u8]) -> anyhow::Error {
    let stderr = String::from_utf8_lossy(stderr);
    let said = stderr
        .lines()
        .map(str::trim)
        .rfind(|l| !l.is_empty())
        .map(|l| without_logins(&without_addresses(l)).into_owned())
        .unwrap_or_default();
    anyhow::Error::new(Exited {
        program: name(cmd),
        code: status.code(),
        said,
    })
}

/// `text` without the memory addresses ffmpeg names its parts by, as
/// `[mp3 @ 0x55d0c1a2]`, which say nothing to a reader: `[mp3]`.
fn without_addresses(text: &str) -> String {
    static ADDRESS: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r" @ 0x[0-9a-fA-F]+\]").expect("valid"));
    ADDRESS.replace_all(text, "]").into_owned()
}

/// `text`, a program's own words, without the login of any address in
/// it, as `https://user:password@host/path`, which yt-dlp repeats in
/// each line of what it was given to fetch; the rest of the address stays,
/// as it says which was meant.
#[must_use]
pub fn without_logins(text: &str) -> Cow<'_, str> {
    static LOGIN: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"([A-Za-z][A-Za-z0-9+.-]*://)[^/?#\s]*@").expect("valid")
    });
    LOGIN.replace_all(text, "$1")
}

/// A runner that says each command, as a shell would read it, before
/// running it.
#[derive(Debug)]
pub struct Traced<R>(pub R);

impl<R: Runner> Traced<R> {
    // Shows a traced command on stderr.
    #[expect(clippy::disallowed_methods)]
    fn say(cmd: &[OsString]) {
        let line = redacted(cmd)
            .iter()
            .map(|a| quoted(a))
            .collect::<Vec<_>>()
            .join(" ");
        let _ = crate::ui::trace(&mut std::io::stderr().lock(), &line);
    }
}

impl<R: Runner> Runner for Traced<R> {
    fn run(&self, cmd: &[OsString]) -> Result<()> {
        Self::say(cmd);
        self.0.run(cmd)
    }

    fn output(&self, cmd: &[OsString]) -> Result<Vec<u8>> {
        Self::say(cmd);
        self.0.output(cmd)
    }

    fn stream(&self, cmd: &[OsString], on_line: &mut dyn FnMut(Line<'_>)) -> Result<bool> {
        Self::say(cmd);
        self.0.stream(cmd, on_line)
    }

    fn pipe(&self, cmd: &[OsString], on_bytes: &mut dyn FnMut(&[u8])) -> Result<()> {
        Self::say(cmd);
        self.0.pipe(cmd, on_bytes)
    }

    fn fingerprint(&self, pcm: &Path) -> Result<Vec<u32>> {
        self.0.fingerprint(pcm)
    }

    fn stream_env(
        &self,
        cmd: &[OsString],
        env: &[(String, String)],
        on_line: &mut dyn FnMut(Line<'_>),
    ) -> Result<bool> {
        Self::say(cmd);
        self.0.stream_env(cmd, env, on_line)
    }

    fn tool(&self, name: &str) -> Option<Status> {
        self.0.tool(name)
    }

    fn require(&self, name: &str) -> Result<()> {
        self.0.require(name)
    }
}

/// The path of an output ffmpeg writes to its stdout.
pub const PIPE: &str = "pipe:1";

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

/// yt-dlp's options whose value is, or may hold, a secret: its account,
/// two-factor and TV provider logins, a video's password, a client
/// certificate's password, headers sent, extractor arguments, and
/// proxies, `--cn-verification-proxy` among them, which its help no
/// longer names and it still takes.
pub const YTDLP_SECRET: &[(&str, Takes)] = &[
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
    ("--add-header", Takes::Header),
    ("--add-headers", Takes::Header),
    ("--extractor-args", Takes::ExtractorArgs),
    ("--proxy", Takes::Address),
    ("--geo-verification-proxy", Takes::Address),
    ("--cn-verification-proxy", Takes::Address),
];

/// yt-dlp's short options that take a value, which what follows one in a
/// word is, rather than more options.
const YTDLP_SHORT_TAKES: &str = "2INOPRSafoprtu";

/// Options that take no secret, though their name is the start of one's
/// that does.
const NOT_SECRET: &[&str] = &["--client-certificate"];

/// aria2c's options whose value is, or may hold, a secret: HTTP, FTP and
/// proxy logins, proxies, the RPC interface's secret and login, headers
/// sent, and trackers. Given in `[torrent] args`, each goes to the run's
/// config file rather than its command line (`aria2.rs`).
pub const ARIA2C_SECRET: &[(&str, Takes)] = &[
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
    ("--bt-exclude-tracker", Takes::Address),
];

/// The option of `known` that `word` gives, as yt-dlp and aria2c read
/// it: its name, what its value holds, and the value where the word joins
/// it on, as `--password=x` and `-px` do; without one, the next word is
/// the value.
///
/// Both programs take the start of a long option's name for the whole
/// where only one begins so, as `--passw`, and yt-dlp reads `-qpx` as
/// `-q -p x`. A start several options share they refuse, so it is taken
/// for the secret one here.
#[must_use]
pub fn secret_option<'w, 'k>(
    word: &'w str,
    known: &[(&'k str, Takes)],
) -> Option<(&'k str, Takes, Option<&'w str>)> {
    if let Some(long) = word.strip_prefix("--") {
        let (name, value) = match word.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (word, None),
        };
        if long.is_empty() || name == "--" || NOT_SECRET.contains(&name) {
            return None;
        }
        let (option, takes) = known
            .iter()
            .find(|(o, _)| *o == name)
            .or_else(|| known.iter().find(|(o, _)| o.starts_with(name)))?;
        return Some((option, *takes, value));
    }
    for (at, c) in word.strip_prefix('-')?.char_indices() {
        let short = |o: &str| o.strip_prefix('-').is_some_and(|o| o.chars().eq([c]));
        if let Some((option, takes)) = known.iter().find(|(o, _)| short(o)) {
            let value = &word[1 + at + c.len_utf8()..];
            return Some((option, *takes, Some(value).filter(|v| !v.is_empty())));
        }
        if YTDLP_SHORT_TAKES.contains(c) {
            return None;
        }
    }
    None
}

/// Whether an extractor argument named `key` holds a secret: a token, as
/// YouTube's `po_token`, a password, a cookie or a key, as the generic
/// extractor's `hls_key`; what names a signed-in account's session,
/// YouTube's `visitor_data` and `data_sync_id`; or the query a stream's
/// address is signed by, `variant_query` and `fragment_query`.
#[must_use]
pub fn extractor_secret(key: &str) -> bool {
    // yt-dlp takes `-` for `_` in one.
    let key = key.trim().to_ascii_lowercase().replace('-', "_");
    [
        "token",
        "password",
        "secret",
        "cookie",
        "key",
        "session",
        "auth",
        "credential",
    ]
    .iter()
    .any(|s| key.contains(s))
        || [
            "visitor_data",
            "data_sync_id",
            "variant_query",
            "fragment_query",
        ]
        .contains(&key.as_str())
}

/// What stands for a value hidden.
const HIDDEN: &str = "<hidden>";

/// `cmd` as a trace says it: the value of each option that may carry a
/// secret hidden, given apart or joined on ([`secret_option`]), a
/// header's name kept; in yt-dlp's `--extractor-args`, a PO token and
/// visitor data, which stand for a session; and the login of any other
/// address.
fn redacted(cmd: &[OsString]) -> Vec<String> {
    let mut known = YTDLP_SECRET.to_vec();
    if cmd.first().is_none_or(|p| p != "yt-dlp") {
        // Another program's short options are its own.
        known.retain(|(o, _)| o.starts_with("--"));
        known.extend(ARIA2C_SECRET);
    }
    let mut said = Vec::new();
    let mut next: Option<Takes> = None;
    let mut options = true;
    for arg in cmd.iter().map(|a| a.to_string_lossy()) {
        if let Some(takes) = next.take() {
            said.push(hidden(takes, &arg));
            continue;
        }
        options &= arg != "--";
        match secret_option(&arg, &known).filter(|_| options) {
            Some((_, takes, Some(value))) => {
                let option = &arg[..arg.len() - value.len()];
                said.push(format!("{option}{}", hidden(takes, value)));
            }
            given => {
                next = given.map(|(_, takes, _)| takes);
                said.push(without_logins(&arg).into_owned());
            }
        }
    }
    said
}

/// `value`, given to an option that `takes` it, as a trace says it.
fn hidden(takes: Takes, value: &str) -> String {
    match (takes, value.split_once(':')) {
        (Takes::ExtractorArgs, Some((extractor, args))) => {
            let args: Vec<String> = args
                .split(';')
                .map(|part| match part.split_once('=') {
                    Some((key, _)) if extractor_secret(key) => format!("{key}={HIDDEN}"),
                    _ => part.to_string(),
                })
                .collect();
            format!("{extractor}:{}", args.join(";"))
        }
        (Takes::ExtractorArgs, None) => value.to_string(),
        (Takes::Header, Some((header, _))) => format!("{header}: {HIDDEN}"),
        _ => HIDDEN.to_string(),
    }
}

/// `arg` as one shell word.
fn quoted(arg: &str) -> String {
    let plain = !arg.is_empty()
        && arg
            .chars()
            .all(|c| c.is_alphanumeric() || "-_./:=,+@%".contains(c));
    if plain {
        arg.to_string()
    } else {
        format!("'{}'", arg.replace('\'', "'\\''"))
    }
}

/// What a streamed program said: a line, on stdout or not, or that it
/// exited.
enum Said {
    Line(bool, String),
    Exited,
}

/// How long a streamed program's pipes are read after it exits, for
/// what a program it left running holds open.
const AFTER_EXIT: Duration = Duration::from_secs(1);

/// How many lines a streamed program's pipes are read ahead of the one
/// handed on, so a program saying much faster than it is relayed waits
/// rather than fill memory.
const AHEAD: usize = 1024;

/// The most ffprobe may say of a file, far past any real one's tags,
/// lyrics and chapters.
const MOST_PROBED: u64 = 64 << 20;

/// How much of a program's stderr is kept, from its end: far more than
/// the last line, which says what stopped it.
const STDERR_KEPT: usize = 64 * 1024;

/// The most of a streamed program's line on stdout that is handed on: as
/// much as ffprobe may answer, since yt-dlp's `--dump-json` says a video
/// in one line, 100 KB of it and more. A line on stderr is said to a
/// reader alone, and cut at [`STDERR_KEPT`].
const LONGEST_LINE: usize = 64 << 20;

/// The last [`STDERR_KEPT`] bytes of `pipe`, read to its end.
fn last_of(mut pipe: impl Read) -> Vec<u8> {
    let (mut kept, mut buf) = (Vec::new(), vec![0; STDERR_KEPT]);
    loop {
        match pipe.read(&mut buf) {
            Ok(0) => return kept,
            Ok(n) => {
                kept.extend_from_slice(&buf[..n]);
                kept.drain(..kept.len().saturating_sub(STDERR_KEPT));
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return kept,
        }
    }
}

/// Send each line of `pipe` until it closes, cut at [`LONGEST_LINE`] or,
/// on stderr, [`STDERR_KEPT`]; a carriage return ends a line too, as
/// progress written in place does. Not joined: a program left running by
/// the one streamed may hold the pipe for ever.
fn reader<R: Read + Send + 'static>(pipe: R, out: bool, tx: mpsc::SyncSender<Said>) {
    std::thread::spawn(move || {
        let mut pipe = BufReader::new(pipe);
        let mut line = Vec::new();
        let longest = if out { LONGEST_LINE } else { STDERR_KEPT };
        let send = |line: &mut Vec<u8>| {
            let text = String::from_utf8_lossy(line).into_owned();
            line.clear();
            text.is_empty() || tx.send(Said::Line(out, text)).is_ok()
        };
        loop {
            let read = match pipe.fill_buf() {
                Ok([]) => break,
                Ok(bytes) => {
                    for part in bytes.split_inclusive(|b| matches!(b, b'\r' | b'\n')) {
                        let ends = matches!(part.last(), Some(b'\r' | b'\n'));
                        let text = &part[..part.len() - usize::from(ends)];
                        line.extend_from_slice(&text[..text.len().min(longest - line.len())]);
                        if ends && !send(&mut line) {
                            return;
                        }
                    }
                    bytes.len()
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => 0,
                Err(_) => break,
            };
            pipe.consume(read);
        }
        send(&mut line);
    });
}

/// Hand each line of `child`'s that `rx` brings to `on_line`, as it
/// comes, and whether it exited successfully; `tx` says when it exits.
fn relayed(
    child: &Spawned,
    tx: mpsc::SyncSender<Said>,
    rx: &mpsc::Receiver<Said>,
    on_line: &mut dyn FnMut(Line<'_>),
) -> Result<bool> {
    let waited = Arc::clone(&child.0);
    std::thread::spawn(move || {
        let _ = waited.wait();
        let _ = tx.send(Said::Exited);
    });
    relay(rx, on_line);
    Ok(child.0.wait()?.success())
}

/// Hand each line `rx` brings to `on_line` until every pipe closes, or
/// [`AFTER_EXIT`] once the program has exited.
fn relay(rx: &mpsc::Receiver<Said>, on_line: &mut dyn FnMut(Line<'_>)) {
    let mut exited: Option<Instant> = None;
    loop {
        let said = match exited {
            None => rx.recv().ok(),
            Some(at) => match AFTER_EXIT.checked_sub(at.elapsed()) {
                Some(left) => rx.recv_timeout(left).ok(),
                None => None,
            },
        };
        match said {
            None => return,
            Some(Said::Exited) => exited = Some(Instant::now()),
            Some(Said::Line(true, line)) => on_line(Line::Out(&line)),
            Some(Said::Line(false, line)) => on_line(Line::Err(&line)),
        }
    }
}

fn name(cmd: &[OsString]) -> String {
    cmd.first()
        .map_or_else(|| "?".to_string(), |s| s.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_names_no_memory_address() {
        assert_eq!(
            without_addresses("[mp3 @ 0x558127e226c0] Invalid frame size (176)"),
            "[mp3] Invalid frame size (176)"
        );
    }

    #[cfg(unix)]
    #[test]
    fn an_error_names_no_login_of_an_address() {
        let script = "echo 'ERROR: https://marlo:canary01@files.example/a?v=1: gone' >&2; exit 1";
        let cmd = ["sh", "-c", script].map(OsString::from);
        let said = System::default().output(&cmd).unwrap_err().to_string();
        assert_eq!(
            said,
            "sh failed (exit 1): ERROR: https://files.example/a?v=1: gone"
        );
    }

    #[test]
    fn a_trace_hides_every_login_password_header_and_token() {
        let cmd = |args: &[&str]| args.iter().map(OsString::from).collect::<Vec<_>>();
        let ytdlp = cmd(&[
            "yt-dlp",
            "--username",
            "marlo",
            "--password=hunter-0001",
            "-pHUNTER-0002",
            "-u",
            "marlo",
            "--add-headers",
            "Authorization:Bearer 0003",
            "--extractor-args",
            "youtube:po_token=web.gvs+0004;player_client=default",
            "--format",
            "ba/b",
            "--",
            "-p",
        ]);
        assert_eq!(
            redacted(&ytdlp).join(" "),
            "yt-dlp --username <hidden> --password=<hidden> -p<hidden> -u <hidden> \
             --add-headers Authorization: <hidden> --extractor-args \
             youtube:po_token=<hidden>;player_client=default --format ba/b -- -p"
        );
        let aria2c = cmd(&[
            "aria2c",
            "--header=Cookie: uid=0005",
            "--http-passwd",
            "0006",
            "--rpc-secret=0007",
            "-p",
            "--bt-tracker=https://tracker.example/0008/announce",
        ]);
        let said = redacted(&aria2c).join(" ");
        assert!(!said.contains("000"), "{said}");
        assert!(said.contains("--header=Cookie: <hidden>"), "{said}");
        assert!(said.contains(" -p "), "an option of aria2c's own: {said}");
        let ytdlp = cmd(&[
            "yt-dlp",
            "--proxy",
            "canary01:pw@proxy.example:3128",
            "--geo-verification-proxy=https://canary02@geo.example",
            "--extractor-args",
            "youtube:data_sync_id=canary03;player_client=web",
        ]);
        let aria2c = cmd(&[
            "aria2c",
            "--all-proxy=marlo:canary04@proxy.example:3128",
            "--https-proxy",
            "http://canary05@proxy.example",
        ]);
        for said in [redacted(&ytdlp), redacted(&aria2c)] {
            let said = said.join(" ");
            assert!(!said.contains("canary"), "{said}");
        }
    }

    #[test]
    fn a_trace_hides_a_secret_given_by_the_start_of_its_option_or_among_short_ones() {
        let said = |line: &str| {
            let cmd: Vec<OsString> = line.split(' ').map(OsString::from).collect();
            redacted(&cmd).join(" ")
        };
        assert_eq!(
            said("yt-dlp --passw canary01 --add-head=Cookie:canary02 -qpcanary03 -xu canary04"),
            "yt-dlp --passw <hidden> --add-head=Cookie: <hidden> -qp<hidden> -xu <hidden>"
        );
        assert_eq!(
            said("yt-dlp --cn-verification-proxy canary05 --client-certificate a.pem -oup"),
            "yt-dlp --cn-verification-proxy <hidden> --client-certificate a.pem -oup"
        );
        assert_eq!(
            said("yt-dlp --extractor-args generic:hls_key=canary06;impersonate=chrome"),
            "yt-dlp --extractor-args generic:hls_key=<hidden>;impersonate=chrome"
        );
        assert_eq!(
            said(
                "aria2c --http-pass=canary07 --bt-exclude-tracker canary08 --bt-tracker-timeout=9"
            ),
            "aria2c --http-pass=<hidden> --bt-exclude-tracker <hidden> --bt-tracker-timeout=9"
        );
        assert_eq!(
            said("yt-dlp -- https://marlo:canary09@files.example/a?v=1"),
            "yt-dlp -- https://files.example/a?v=1"
        );
    }

    #[test]
    fn a_tool_that_is_no_program_is_unusable() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("ffmpeg");
        std::fs::write(&file, "not a program").unwrap();
        let tool = tools::tool("ffmpeg").unwrap();
        let err = version_of(tool, &[file.clone().into_os_string()]).unwrap_err();
        assert!(matches!(err, ToolError::Unusable { .. }), "{err}");
        assert!(err.to_string().contains("MUMAN_FFMPEG"));
    }

    #[test]
    fn a_program_whose_version_is_not_checked_runs_though_it_prints_none() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir
            .path()
            .join(format!("ffmpeg-fork{}", std::env::consts::EXE_SUFFIX));
        std::fs::write(&file, "not a program").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let tool = tools::tool("ffmpeg").unwrap();
        let mut named = Named {
            command: vec![file.clone().into_os_string()],
            version_check: false,
        };
        let found = locate(tool, None, &named).unwrap();
        assert_eq!(
            (found.command, found.version),
            (vec![file.into_os_string()], None)
        );
        named.version_check = true;
        let err = locate(tool, None, &named).unwrap_err();
        assert!(matches!(err, ToolError::Unusable { .. }), "{err}");
    }

    #[test]
    fn a_program_the_song_list_names_and_no_machine_has_is_named_in_the_error() {
        let tool = tools::tool("yt-dlp").unwrap();
        let named = Named {
            command: vec!["muman-no-such-fork".into()],
            version_check: true,
        };
        let err = locate(tool, None, &named).unwrap_err().to_string();
        assert!(
            err.contains("[tools.yt-dlp] command names muman-no-such-fork"),
            "{err}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_program_stopped_takes_what_it_started_with_it() {
        let dir = tempfile::tempdir().unwrap();
        let late = dir.path().join("late");
        let script = format!("(sleep 1; touch '{}') & wait", late.display());
        let cmd = ["sh", "-c", &script].map(OsString::from);
        let mut command = System::default().command(&cmd).unwrap();
        let started = Spawned::new(&mut command, &cmd).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(200));
        end(&started.0);
        assert!(!started.0.wait().unwrap().success());
        std::thread::sleep(std::time::Duration::from_millis(1500));
        assert!(!late.exists(), "the background job outlived its program");
    }

    #[cfg(unix)]
    #[test]
    fn a_program_streamed_is_not_held_by_the_job_it_left_running() {
        let cmd = ["sh", "-c", "sleep 30 & echo done"].map(OsString::from);
        let start = Instant::now();
        let mut said = Vec::new();
        let ran = System::default().stream(&cmd, &mut |line| {
            let (Line::Out(l) | Line::Err(l)) = line;
            said.push(l.to_string());
        });
        assert!(ran.unwrap());
        assert_eq!(said, ["done"]);
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "{:?}",
            start.elapsed()
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_program_s_stdout_and_stderr_lines_keep_their_order() {
        let script = "for n in 1 2 3 4 5 6 7 8; do echo out $n; echo err $n >&2; done";
        let cmd = ["sh", "-c", script].map(OsString::from);
        let mut said = Vec::new();
        let ran = System::default().stream_env(&cmd, &[], &mut |line| {
            let (Line::Out(l) | Line::Err(l)) = line;
            said.push(l.to_string());
        });
        assert!(ran.unwrap());
        let written: Vec<String> = (1..=8)
            .flat_map(|n| [format!("out {n}"), format!("err {n}")])
            .collect();
        assert_eq!(said, written);
    }

    #[cfg(unix)]
    #[test]
    fn a_file_ffprobe_tells_without_end_is_refused() {
        let system = System::default();
        let script = "head -c \"$1\" /dev/zero; sleep 9 & wait";
        let found = Found {
            command: ["sh", "-c", script, "ffprobe"].map(OsString::from).into(),
            version: None,
        };
        let ffprobe = tools::TOOLS.iter().position(|t| t.name == "ffprobe");
        system.found[ffprobe.unwrap()].set(Ok(found)).unwrap();
        let start = Instant::now();
        let refused = system.output(&["ffprobe", "80000000"].map(OsString::from));
        let error = refused.map(|out| out.len()).unwrap_err().to_string();
        assert!(
            error.contains("ffprobe wrote more than 64.0 MiB"),
            "{error}"
        );
        assert!(start.elapsed() < Duration::from_secs(8), "it is stopped");
    }

    #[cfg(unix)]
    #[test]
    fn a_program_a_tool_starts_is_not_looked_for_where_muman_is_run() {
        let dir = tempfile::tempdir().unwrap();
        let wrapper = dir.path().join("wrapper");
        let script = "echo \"${NoDefaultCurrentDirectoryInExePath:-unset}\"";
        std::fs::write(&wrapper, script).unwrap();
        for tool in &tools::TOOLS {
            let command = ["sh".into(), wrapper.clone().into_os_string()];
            assert_eq!(version_of(tool, &command).unwrap(), "1\n", "{}", tool.name);
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_python_module_is_not_looked_for_where_muman_is_run() {
        let dir = tempfile::tempdir().unwrap();
        let says = "echo \"${PYTHONSAFEPATH:-unset}\"";
        let (python, module) = (dir.path().join("python3"), dir.path().join("yt_dlp"));
        std::os::unix::fs::symlink(which::which("sh").unwrap(), &python).unwrap();
        std::fs::write(&module, says).unwrap();
        let (python, module) = (python.to_str().unwrap(), module.to_str().unwrap());
        let tool = tools::tool("yt-dlp").unwrap();
        for (command, given) in [
            (&[python, "-m", module][..], "1\n"),
            (&[python, "-um", module], "1\n"),
            (&["env", python, "-m", module], "1\n"),
            // A script finds what lies beside it, and a command that goes
            // to a folder of its own what lies there.
            (&[python, module], "unset\n"),
            (&["sh", "-c", says, python, "-m"], "unset\n"),
        ] {
            let words: Vec<OsString> = command.iter().map(OsString::from).collect();
            assert_eq!(version_of(tool, &words).unwrap(), given, "{command:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_long_line_a_tool_answers_in_is_handed_on_whole() {
        let script = "printf '{\"id\": \"'; head -c 200000 /dev/zero | tr '\\0' e; echo '\"}'";
        let mut said = Vec::new();
        System::default()
            .stream(&["sh", "-c", script].map(OsString::from), &mut |line| {
                let (Line::Out(l) | Line::Err(l)) = line;
                said.push(serde_json::from_str::<serde_json::Value>(l).is_ok());
            })
            .unwrap();
        assert_eq!(said, [true]);
    }

    #[test]
    fn an_extractor_argument_is_a_secret_spelled_with_either_dash() {
        for key in [
            "visitor-data",
            "Data-Sync-ID",
            "variant-query",
            "fragment_query",
        ] {
            assert!(extractor_secret(key), "{key}");
        }
        assert!(!extractor_secret("player-client"));
    }

    #[cfg(unix)]
    #[test]
    fn what_a_program_says_without_end_is_not_kept_whole() {
        let without_end = "head -c 8000000 /dev/zero | tr '\\0' e";
        let cmd = |script: String| ["sh", "-c", &script].map(OsString::from);
        let loud = cmd(format!("{without_end} >&2; echo; echo why >&2; exit 1"));
        let mut command = System::default().command(&loud).unwrap();
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        let (_, _, stderr) = Spawned::new(&mut command, &loud)
            .unwrap()
            .output(&loud, u64::MAX)
            .unwrap();
        assert!(stderr.len() < 1 << 20, "{} bytes kept", stderr.len());
        assert!(stderr.ends_with(b"why\n"));

        let mut said = Vec::new();
        System::default()
            .stream(
                &cmd(format!("{without_end} >&2; echo >&2; echo done >&2")),
                &mut |line| {
                    let (Line::Out(l) | Line::Err(l)) = line;
                    said.push(l.to_string());
                },
            )
            .unwrap();
        assert!(said[0].len() < 1 << 20, "{} bytes in a line", said[0].len());
        assert_eq!(said.last().map(String::as_str), Some("done"));
    }

    #[test]
    fn the_running_executable_prints_no_version_a_tool_would() {
        let exe = std::env::current_exe().unwrap();
        let tool = tools::tool("ffmpeg").unwrap();
        let printed = version_of(tool, &[exe.into_os_string()]);
        assert!(printed.is_err() || tools::Version::parse(&printed.unwrap()).is_none());
    }
}
