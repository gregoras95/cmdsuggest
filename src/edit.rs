//! `cmdsuggest edit`: the line editor the bash integration runs at each prompt.
//!
//! Bash starts it from a `bind -x` handler when the prompt is drawn. It takes
//! over the terminal, edits the line itself and draws only what changed plus
//! the dimmed suggestion, so the cursor never jumps. When the line is done it
//! prints what bash should do next on stdout:
//!
//! ```text
//! status    accept | cancel | cancelnow | macro
//! point     cursor position, in characters
//! macro     keys for readline to run next, as \ooo escapes (status macro)
//! pending   hex of keys typed after the last one handled, for the next run
//! line      the line, to the end of the output
//! ```
//!
//! On exit the screen holds the prompt's last line and the line, and the
//! cursor is at the start of that prompt line, which is where readline
//! redraws them after the handler.

use std::env;
use std::fs::File;
use std::io::{self, IsTerminal, Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};

use crate::history::HistEntry;
use crate::{context, history, ignore, paths, rank, runlog};

#[derive(Default)]
struct Opts {
    prompt: String,
    line: String,
    point: usize,
    histfile: String,
    log: String,
    ignore: String,
    cols: usize,
    dim: String,
    pending: Vec<u8>,
    tab_again: bool,
    /// The shell's pid, interrupted after Ctrl-C.
    pid: String,
}

fn parse_opts(args: &[String]) -> Opts {
    let mut o = Opts {
        cols: 80,
        dim: "\x1b[2m".into(),
        ..Opts::default()
    };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--tab-again" {
            o.tab_again = true;
            continue;
        }
        let v = it.next().cloned().unwrap_or_default();
        match a.as_str() {
            "--prompt" => o.prompt = v,
            "--line" => o.line = v,
            "--point" => o.point = v.parse().unwrap_or(usize::MAX),
            "--histfile" => o.histfile = v,
            "--log" => o.log = v,
            "--ignore" => o.ignore = v,
            "--cols" => o.cols = v.parse().unwrap_or(80),
            "--dim" if !v.is_empty() => o.dim = v,
            "--pending" => o.pending = unhex(&v),
            "--pid" => o.pid = v,
            _ => {}
        }
    }
    o.cols = o.cols.max(2);
    o
}

/// What bash does once the editor is done.
enum Exit {
    Accept,
    /// Ctrl-C; `cmdsuggest sigint` interrupts the shell once it is back in readline.
    Cancel,
    /// Ctrl-C, but the shell must interrupt itself.
    CancelNow,
    /// Hand these keys to readline (empty: just give the line back).
    Macro(Vec<u8>),
}

/// `cmdsuggest edit ...`; returns the exit code.
pub fn run(args: &[String]) -> i32 {
    let o = parse_opts(args);
    let Ok(mut tty) = File::options().read(true).write(true).open("/dev/tty") else {
        return 1;
    };
    let line: Vec<char> = o.line.chars().collect();
    let point = o.point.min(line.len());
    let mut ed = Editor::new(line, point, &o);
    // A line readline built with a newline or control character in it is
    // more than this editor draws: leave it to readline.
    if ed.line.iter().any(|c| c.is_control()) {
        print_result(&Exit::Macro(Vec::new()), &ed, &[]);
        return 0;
    }

    let mut scr = Screen::new(&o);
    scr.start(&o.prompt);
    scr.draw(&ed.line, ed.point, "");
    let _ = tty.write_all(&scr.take());

    // Ctrl-C and Ctrl-Z come to us as keys, not signals, until we exit.
    let _sig = SigGuard::new(&tty);
    ed.hist = read_session_history();
    let src = Source::load(&o);
    ed.src = Some(src);

    let mut buf = o.pending.clone();
    let mut chunk = [0u8; 4096];
    let exit = 'outer: loop {
        while let Some((key, n)) = parse_key(&buf) {
            let raw = buf[..n].to_vec();
            buf.drain(..n);
            if let Some(exit) = ed.handle(key, &raw) {
                break 'outer exit;
            }
        }
        ed.update_ghost();
        scr.draw(&ed.line, ed.point, &ed.ghost);
        let _ = tty.write_all(&scr.take());
        match tty.read(&mut chunk) {
            Ok(0) | Err(_) => break Exit::Macro(Vec::new()),
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    };

    // Keys typed after the last one handled.
    let rest = buf;
    let mut exit = exit;
    if let Exit::Cancel = exit {
        // Readline shows ^C at the cursor: put it at the end of the line.
        ed.point = ed.line.len();
        if !interrupt_later(&o.pid) {
            exit = Exit::CancelNow;
        }
    }
    scr.draw(&ed.line, ed.point, "");
    scr.home();
    let _ = tty.write_all(&scr.take());
    print_result(&exit, &ed, &rest);
    0
}

/// Start `cmdsuggest sigint PID` in the background. Bash sets `$?` to 130
/// only for a SIGINT that comes while readline waits for a key, which is
/// after this editor and the key binding that ran it have returned.
fn interrupt_later(pid: &str) -> bool {
    if pid.is_empty() || !pid.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    Command::new(exe)
        .args(["sigint", pid])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .is_ok()
}

/// `cmdsuggest sigint PID`: wait until the shell is back in readline,
/// waiting for a key (in poll or select), then send it SIGINT.
pub fn sigint(args: &[String]) -> i32 {
    let Some(pid) = args
        .first()
        .filter(|p| p.bytes().all(|b| b.is_ascii_digit()))
    else {
        return 2;
    };
    let wchan = format!("/proc/{pid}/wchan");
    let start = std::time::Instant::now();
    loop {
        let Ok(w) = std::fs::read_to_string(&wchan) else {
            return 1; // the shell is gone
        };
        let waiting = w.contains("poll") || w.contains("select");
        // Where the kernel hides wchan, give the shell a moment instead.
        let hidden = w.is_empty() || w == "0";
        let t = start.elapsed();
        if waiting || (hidden && t.as_millis() >= 50) || t.as_secs() >= 2 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let ok = Command::new("kill")
        .args(["-INT", pid])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    i32::from(!ok)
}

fn print_result(exit: &Exit, ed: &Editor, rest: &[u8]) {
    let line: String = ed.line.iter().collect();
    let (status, mac, pending) = match exit {
        Exit::Accept => ("accept", String::new(), hex(rest)),
        Exit::Cancel => ("cancel", String::new(), hex(rest)),
        Exit::CancelNow => ("cancelnow", String::new(), hex(rest)),
        Exit::Macro(keys) => {
            let mut keys = keys.clone();
            // Typed-ahead keys go to readline after the macro's own; a
            // trailing restart (\e[0n) must stay last.
            let restart = b"\x1b[0n";
            if keys.ends_with(restart) {
                keys.truncate(keys.len() - restart.len());
                keys.extend_from_slice(rest);
                keys.extend_from_slice(restart);
            } else {
                keys.extend_from_slice(rest);
            }
            ("macro", keyseq(&keys), String::new())
        }
    };
    let mut out = io::stdout().lock();
    let _ = write!(out, "{status}\n{}\n{mac}\n{pending}\n{line}", ed.point);
    let _ = out.flush();
}

/// Bytes as a readline key sequence, every byte as \ooo.
fn keyseq(bytes: &[u8]) -> String {
    bytes
        .iter()
        .filter(|&&b| b != 0)
        .map(|b| format!("\\{b:03o}"))
        .collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Vec<u8> {
    let s = s.as_bytes();
    s.as_chunks::<2>()
        .0
        .iter()
        .filter_map(|p| u8::from_str_radix(std::str::from_utf8(p).ok()?, 16).ok())
        .filter(|&b| b != 0)
        .collect()
}

/// Turns the terminal's signal keys off (`stty -isig`) and back on when
/// dropped. Readline leaves the terminal raw otherwise, so nothing else changes.
struct SigGuard(Option<File>);

impl SigGuard {
    fn new(tty: &File) -> Self {
        let Ok(t) = tty.try_clone() else {
            return SigGuard(None);
        };
        if stty(&t, "-isig") {
            SigGuard(Some(t))
        } else {
            SigGuard(None)
        }
    }
}

impl Drop for SigGuard {
    fn drop(&mut self) {
        if let Some(t) = &self.0 {
            stty(t, "isig");
        }
    }
}

fn stty(tty: &File, arg: &str) -> bool {
    let Ok(stdin) = tty.try_clone() else {
        return false;
    };
    Command::new("stty")
        .arg(arg)
        .stdin(stdin)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// This session's history, newest first, from `fc -lnr` on stdin: each entry
/// starts with a tab and a space; lines without them continue the entry above.
fn read_session_history() -> Vec<String> {
    let stdin = io::stdin();
    if stdin.is_terminal() {
        return Vec::new();
    }
    let mut raw = Vec::new();
    let _ = stdin.lock().read_to_end(&mut raw);
    parse_fc(&String::from_utf8_lossy(&raw))
}

fn parse_fc(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for l in text.lines() {
        if let Some(cmd) = l.strip_prefix("\t ") {
            out.push(cmd.to_string());
        } else if let Some(last) = out.last_mut() {
            last.push('\n');
            last.push_str(l);
        }
    }
    out
}

/// Everything a suggestion is made from, loaded once per line.
struct Source {
    hist: Vec<HistEntry>,
    ctx: Vec<String>,
    cwd: PathBuf,
    home: PathBuf,
}

impl Source {
    fn load(o: &Opts) -> Self {
        let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let home = crate::home_dir();
        let histfile = crate::flag_or_env(&o.histfile, "HISTFILE")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".bash_history"));
        let log_path = crate::flag_or_env(&o.log, "CMDSUGGEST_LOG")
            .map(PathBuf::from)
            .unwrap_or_else(|| crate::default_log(&home));
        let ignore = ignore::Ignore::new(
            &crate::flag_or_env(&o.ignore, "CMDSUGGEST_IGNORE").unwrap_or_default(),
        );
        let log = runlog::load(&log_path, &cwd);
        let hist = rank::apply_log(history::collect(&histfile), &log, &ignore);
        let ctx = context::suggestions(&context::detect(&cwd))
            .into_iter()
            .filter(|c| !ignore.matches(c))
            .collect();
        Source {
            hist,
            ctx,
            cwd,
            home,
        }
    }

    /// The text to show after `line`, or empty.
    fn ghost(&self, line: &str) -> String {
        if line.trim().is_empty() {
            return String::new();
        }
        let full = rank::complete_best(&self.hist, &self.ctx, line)
            .or_else(|| paths::complete(line, &self.cwd, &self.home));
        match full {
            Some(f) if f.len() > line.len() && f.starts_with(line) => f[line.len()..]
                .chars()
                .take_while(|c| !c.is_control())
                .collect(),
            _ => String::new(),
        }
    }
}

// --- Keys --------------------------------------------------------------------

#[derive(Debug, PartialEq)]
enum Key {
    Char(char),
    /// A C0 control byte or DEL.
    Ctrl(u8),
    /// ESC followed by a byte.
    Alt(u8),
    /// ESC [ ... : the bytes after the bracket, final byte included.
    Csi(Vec<u8>),
    /// ESC O x
    Ss3(u8),
    Esc,
    Paste(Vec<u8>),
    Ignore,
}

/// The first key in `buf` and its length, or None when the key is not all
/// there yet. A lone ESC at the end is the Esc key.
fn parse_key(buf: &[u8]) -> Option<(Key, usize)> {
    let &b = buf.first()?;
    if b == 0x1b {
        return match buf.get(1) {
            None => Some((Key::Esc, 1)),
            Some(b'[') => {
                let mut i = 2;
                while i < buf.len() && (0x20..=0x3f).contains(&buf[i]) {
                    i += 1;
                }
                if i >= buf.len() {
                    return None;
                }
                let body = buf[2..=i].to_vec();
                if body == b"200~" {
                    let end = b"\x1b[201~";
                    let rest = &buf[i + 1..];
                    let at = rest.windows(end.len()).position(|w| w == end)?;
                    return Some((Key::Paste(rest[..at].to_vec()), i + 1 + at + end.len()));
                }
                Some((Key::Csi(body), i + 1))
            }
            Some(b'O') => buf.get(2).map(|&c| (Key::Ss3(c), 3)),
            Some(&c) => Some((Key::Alt(c), 2)),
        };
    }
    if b < 0x20 || b == 0x7f {
        return Some((Key::Ctrl(b), 1));
    }
    if b < 0x80 {
        return Some((Key::Char(b as char), 1));
    }
    let n = match b {
        0xc0..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf7 => 4,
        _ => return Some((Key::Ignore, 1)),
    };
    if buf.len() < n {
        return None;
    }
    match std::str::from_utf8(&buf[..n])
        .ok()
        .and_then(|s| s.chars().next())
    {
        Some(c) if !c.is_control() => Some((Key::Char(c), n)),
        _ => Some((Key::Ignore, 1)),
    }
}

// --- Editing -----------------------------------------------------------------

struct Editor {
    line: Vec<char>,
    point: usize,
    kill: Vec<char>,
    /// Session history, newest first.
    hist: Vec<String>,
    /// Which history entry the line is, None for the line being typed.
    hist_pos: Option<usize>,
    /// The line being typed, kept while browsing history.
    saved: Vec<char>,
    ghost: String,
    ghost_for: Vec<char>,
    src: Option<Source>,
    /// The last run ended with Tab and the line did not change: Tab now lists.
    tab_again: bool,
}

const RESTART: &[u8] = b"\x1b[0n";

impl Editor {
    fn new(line: Vec<char>, point: usize, o: &Opts) -> Self {
        Editor {
            line,
            point,
            kill: Vec::new(),
            hist: Vec::new(),
            hist_pos: None,
            saved: Vec::new(),
            ghost: String::new(),
            ghost_for: Vec::new(),
            src: None,
            tab_again: o.tab_again,
        }
    }

    fn update_ghost(&mut self) {
        if self.point != self.line.len() || self.line.is_empty() {
            self.ghost.clear();
            return;
        }
        if self.ghost_for == self.line && !self.ghost.is_empty() {
            return;
        }
        let s: String = self.line.iter().collect();
        self.ghost = self
            .src
            .as_ref()
            .map(|src| src.ghost(&s))
            .unwrap_or_default();
        self.ghost_for = self.line.clone();
    }

    fn insert(&mut self, text: &[char]) {
        self.line
            .splice(self.point..self.point, text.iter().copied());
        self.point += text.len();
    }

    /// Take the whole suggestion. False when there is none.
    fn take_ghost(&mut self) -> bool {
        self.update_ghost();
        if self.ghost.is_empty() {
            return false;
        }
        let g: Vec<char> = self.ghost.chars().collect();
        self.line.extend(g);
        self.point = self.line.len();
        true
    }

    /// Take the suggestion up to the end of its next word. False when none.
    fn take_ghost_word(&mut self) -> bool {
        self.update_ghost();
        if self.ghost.is_empty() {
            return false;
        }
        let mut full = self.line.clone();
        full.extend(self.ghost.chars());
        let end = word_end(&full, self.point);
        full.truncate(end);
        self.line = full;
        self.point = end;
        true
    }

    fn kill_range(&mut self, from: usize, to: usize) {
        if from < to {
            self.kill = self.line.drain(from..to).collect();
            self.point = from;
        }
    }

    fn set_line(&mut self, s: &str) -> bool {
        self.line = s.chars().collect();
        self.point = self.line.len();
        !self.line.iter().any(|c| c.is_control())
    }

    /// Up (older, `dir` 1) or down (newer, -1) in history. False when the
    /// entry is more than this editor draws (a multi-line command).
    fn history(&mut self, older: bool) -> bool {
        let next = match (self.hist_pos, older) {
            (None, true) if !self.hist.is_empty() => Some(0),
            (Some(i), true) if i + 1 < self.hist.len() => Some(i + 1),
            (Some(0), false) => None,
            (Some(i), false) => Some(i - 1),
            (pos, _) => return pos.is_none_or(|_| true),
        };
        if self.hist_pos.is_none() {
            self.saved = self.line.clone();
        }
        self.hist_pos = next;
        match next {
            Some(i) => {
                let entry = self.hist[i].clone();
                self.set_line(&entry)
            }
            None => {
                self.line = std::mem::take(&mut self.saved);
                self.point = self.line.len();
                true
            }
        }
    }

    /// Handle one key; Some when the editor is done.
    fn handle(&mut self, key: Key, raw: &[u8]) -> Option<Exit> {
        let tab_again = std::mem::take(&mut self.tab_again);
        let len = self.line.len();
        match key {
            Key::Char(c) => self.insert(&[c]),
            Key::Paste(bytes) => {
                let text = String::from_utf8_lossy(&bytes)
                    .replace("\r\n", "\n")
                    .replace('\r', "\n");
                let chars: Vec<char> = text.chars().collect();
                self.insert(&chars);
                if chars.iter().any(|c| c.is_control()) {
                    return Some(Exit::Macro(Vec::new()));
                }
            }
            Key::Ctrl(b) => match b {
                0x01 => self.point = 0,
                0x02 => self.point = self.point.saturating_sub(1),
                0x03 => return Some(Exit::Cancel),
                0x04 if len == 0 => return Some(Exit::Macro(raw.to_vec())),
                0x04 => {
                    if self.point < len {
                        self.line.remove(self.point);
                    }
                }
                0x05 => {
                    if !self.take_ghost() {
                        self.point = len;
                    }
                }
                0x06 => {
                    if !self.take_ghost() && self.point < len {
                        self.point += 1;
                    }
                }
                0x07 | 0x1a | 0x1c => {}
                0x08 | 0x7f => {
                    if self.point > 0 {
                        self.point -= 1;
                        self.line.remove(self.point);
                    }
                }
                b'\t' => {
                    let mut keys = if tab_again {
                        b"\t\t".to_vec()
                    } else {
                        b"\t".to_vec()
                    };
                    keys.extend_from_slice(RESTART);
                    return Some(Exit::Macro(keys));
                }
                b'\r' | b'\n' => return Some(Exit::Accept),
                0x0b => self.kill_range(self.point, len),
                0x0e => {
                    if !self.history(false) {
                        return Some(Exit::Macro(Vec::new()));
                    }
                }
                0x10 => {
                    if !self.history(true) {
                        return Some(Exit::Macro(Vec::new()));
                    }
                }
                0x14 => self.transpose(),
                0x15 => self.kill_range(0, self.point),
                0x17 => {
                    let from = unix_word_start(&self.line, self.point);
                    self.kill_range(from, self.point);
                }
                0x19 => {
                    let k = self.kill.clone();
                    self.insert(&k);
                }
                // Ctrl-L, Ctrl-R, Ctrl-X ... : whatever they are bound to.
                _ => return Some(Exit::Macro(raw.to_vec())),
            },
            Key::Alt(c) => match c {
                b'b' => self.point = word_start(&self.line, self.point),
                b'f' => {
                    if !self.take_ghost_word() {
                        self.point = word_end(&self.line, self.point);
                    }
                }
                b'd' => {
                    let to = word_end(&self.line, self.point);
                    self.kill_range(self.point, to);
                }
                0x7f | 0x08 => {
                    let from = word_start(&self.line, self.point);
                    self.kill_range(from, self.point);
                }
                _ => return Some(Exit::Macro(raw.to_vec())),
            },
            Key::Csi(body) => match body.as_slice() {
                b"A" => {
                    if !self.history(true) {
                        return Some(Exit::Macro(Vec::new()));
                    }
                }
                b"B" => {
                    if !self.history(false) {
                        return Some(Exit::Macro(Vec::new()));
                    }
                }
                b"C" => {
                    if !self.take_ghost() && self.point < len {
                        self.point += 1;
                    }
                }
                b"D" => self.point = self.point.saturating_sub(1),
                b"H" | b"1~" | b"7~" => self.point = 0,
                b"F" | b"4~" | b"8~" => {
                    if !self.take_ghost() {
                        self.point = len;
                    }
                }
                b"3~" => {
                    if self.point < len {
                        self.line.remove(self.point);
                    }
                }
                b"1;5C" | b"1;3C" => {
                    if !self.take_ghost_word() {
                        self.point = word_end(&self.line, self.point);
                    }
                }
                b"1;5D" | b"1;3D" => self.point = word_start(&self.line, self.point),
                _ => {}
            },
            Key::Ss3(c) => match c {
                b'A' => {
                    if !self.history(true) {
                        return Some(Exit::Macro(Vec::new()));
                    }
                }
                b'B' => {
                    if !self.history(false) {
                        return Some(Exit::Macro(Vec::new()));
                    }
                }
                b'C' => {
                    if !self.take_ghost() && self.point < len {
                        self.point += 1;
                    }
                }
                b'D' => self.point = self.point.saturating_sub(1),
                b'H' => self.point = 0,
                b'F' if !self.take_ghost() => self.point = len,
                _ => {}
            },
            Key::Esc | Key::Ignore => {}
        }
        None
    }

    /// Ctrl-T: swap the two characters before the cursor (at the end) or
    /// around it, and move past them.
    fn transpose(&mut self) {
        let len = self.line.len();
        if len < 2 || self.point == 0 {
            return;
        }
        let p = self.point.min(len - 1);
        self.line.swap(p - 1, p);
        self.point = p + 1;
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric()
}

/// Readline's forward-word: past any non-word chars, then past the word.
fn word_end(l: &[char], mut p: usize) -> usize {
    while p < l.len() && !is_word(l[p]) {
        p += 1;
    }
    while p < l.len() && is_word(l[p]) {
        p += 1;
    }
    p
}

/// Readline's backward-word.
fn word_start(l: &[char], mut p: usize) -> usize {
    while p > 0 && !is_word(l[p - 1]) {
        p -= 1;
    }
    while p > 0 && is_word(l[p - 1]) {
        p -= 1;
    }
    p
}

/// Ctrl-W: back over whitespace, then over non-whitespace.
fn unix_word_start(l: &[char], mut p: usize) -> usize {
    while p > 0 && l[p - 1].is_whitespace() {
        p -= 1;
    }
    while p > 0 && !l[p - 1].is_whitespace() {
        p -= 1;
    }
    p
}

// --- Drawing -----------------------------------------------------------------

/// Columns a character takes on screen.
fn width(c: char) -> usize {
    let u = c as u32;
    if c.is_control() {
        return 0;
    }
    const ZERO: &[(u32, u32)] = &[
        (0x0300, 0x036f),
        (0x0483, 0x0489),
        (0x0591, 0x05bd),
        (0x0610, 0x061a),
        (0x064b, 0x065f),
        (0x0e31, 0x0e31),
        (0x0e34, 0x0e3a),
        (0x1ab0, 0x1aff),
        (0x1dc0, 0x1dff),
        (0x200b, 0x200f),
        (0x20d0, 0x20ff),
        (0xfe00, 0xfe0f),
        (0xfe20, 0xfe2f),
        (0xe0100, 0xe01ef),
    ];
    const WIDE: &[(u32, u32)] = &[
        (0x1100, 0x115f),
        (0x231a, 0x231b),
        (0x23e9, 0x23ec),
        (0x25fd, 0x25fe),
        (0x2614, 0x2615),
        (0x26aa, 0x26ab),
        (0x26bd, 0x26be),
        (0x26f5, 0x26f5),
        (0x26fa, 0x26fa),
        (0x2705, 0x2705),
        (0x270a, 0x270b),
        (0x274c, 0x274c),
        (0x2753, 0x2755),
        (0x2795, 0x2797),
        (0x2b1b, 0x2b1c),
        (0x2e80, 0x303e),
        (0x3041, 0x33ff),
        (0x3400, 0x4dbf),
        (0x4e00, 0x9fff),
        (0xa000, 0xa4cf),
        (0xac00, 0xd7a3),
        (0xf900, 0xfaff),
        (0xfe30, 0xfe4f),
        (0xff00, 0xff60),
        (0xffe0, 0xffe6),
        (0x1f300, 0x1f64f),
        (0x1f680, 0x1f6ff),
        (0x1f900, 0x1f9ff),
        (0x20000, 0x3fffd),
    ];
    let within = |t: &[(u32, u32)]| t.iter().any(|&(a, b)| (a..=b).contains(&u));
    if within(ZERO) {
        0
    } else if within(WIDE) {
        2
    } else {
        1
    }
}

/// Where each character starts on screen, as an offset from the start of the
/// prompt's last line (row * cols + col), plus where the text ends. A wide
/// character that does not fit at the end of a row starts the next one.
fn offsets(start: usize, cols: usize, line: &[char]) -> Vec<usize> {
    let mut v = Vec::with_capacity(line.len() + 1);
    let mut off = start;
    for &c in line {
        let w = width(c);
        if w == 2 && off % cols == cols - 1 {
            off += 1;
        }
        v.push(off);
        off += w;
    }
    v.push(off);
    v
}

/// The prompt's last line as bytes to print (without readline's \001/\002
/// markers) and its width on screen.
fn prompt_last_line(prompt: &str, cols: usize) -> (Vec<u8>, usize) {
    let last = prompt.rsplit('\n').next().unwrap_or("");
    let mut out = Vec::with_capacity(last.len());
    let mut off = 0usize;
    let mut hidden = false;
    let mut chars = last.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\x01' => hidden = true,
            '\x02' => hidden = false,
            _ => {
                let mut b = [0u8; 4];
                out.extend_from_slice(c.encode_utf8(&mut b).as_bytes());
            }
        }
        if hidden || c == '\x01' || c == '\x02' {
            continue;
        }
        if c == '\x1b' {
            // Skip escape sequences: they take no room.
            match chars.peek() {
                Some('[') => {
                    out.push(b'[');
                    chars.next();
                    for d in chars.by_ref() {
                        let mut b = [0u8; 4];
                        out.extend_from_slice(d.encode_utf8(&mut b).as_bytes());
                        if ('\x40'..='\x7e').contains(&d) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    let mut prev = '\0';
                    for d in chars.by_ref() {
                        let mut b = [0u8; 4];
                        out.extend_from_slice(d.encode_utf8(&mut b).as_bytes());
                        if d == '\x07' || (prev == '\x1b' && d == '\\') {
                            break;
                        }
                        prev = d;
                    }
                }
                Some(&d) => {
                    let mut b = [0u8; 4];
                    out.extend_from_slice(d.encode_utf8(&mut b).as_bytes());
                    chars.next();
                }
                None => {}
            }
            continue;
        }
        let w = width(c);
        if w == 2 && off % cols == cols - 1 {
            off += 1;
        }
        off += w;
    }
    (out, off)
}

/// What is on the screen, and how to change it.
struct Screen {
    cols: usize,
    dim: String,
    /// Width of the prompt's last line: where the line starts.
    pw: usize,
    /// Cursor offset.
    cur: usize,
    shown: Vec<char>,
    shown_ghost: String,
    out: Vec<u8>,
}

impl Screen {
    fn new(o: &Opts) -> Self {
        Screen {
            cols: o.cols,
            dim: o.dim.clone(),
            pw: 0,
            cur: 0,
            shown: Vec::new(),
            shown_ghost: String::new(),
            out: Vec::new(),
        }
    }

    fn take(&mut self) -> Vec<u8> {
        if self.out.is_empty() {
            return Vec::new();
        }
        // Synchronized update: terminals that know it show the frame at once.
        let mut v = b"\x1b[?2026h".to_vec();
        v.append(&mut self.out);
        v.extend_from_slice(b"\x1b[?2026l");
        v
    }

    /// Print the prompt's last line; the cursor is at its start.
    fn start(&mut self, prompt: &str) {
        let (bytes, pw) = prompt_last_line(prompt, self.cols);
        self.out.extend_from_slice(&bytes);
        self.pw = pw;
        self.cur = pw;
        self.wrap_at(pw);
    }

    /// After printing up to `off`: at the very end of a row the terminal
    /// waits to wrap; make it go to the next row so the cursor is where the
    /// offset says.
    fn wrap_at(&mut self, off: usize) {
        if off > 0 && off.is_multiple_of(self.cols) {
            self.out.extend_from_slice(b"\r\n");
        }
    }

    fn move_to(&mut self, to: usize) {
        let c = self.cols;
        let (fr, fc) = (self.cur / c, self.cur % c);
        let (tr, tc) = (to / c, to % c);
        use std::io::Write as _;
        let o = &mut self.out;
        if tr < fr {
            let _ = write!(o, "\x1b[{}A", fr - tr);
        } else if tr > fr {
            let _ = write!(o, "\x1b[{}B", tr - fr);
        }
        if tc < fc {
            let _ = write!(o, "\x1b[{}D", fc - tc);
        } else if tc > fc {
            let _ = write!(o, "\x1b[{}C", tc - fc);
        }
        self.cur = to;
    }

    /// Bring the screen to `line` + `ghost` with the cursor at `point`,
    /// writing only from the first character that changed.
    fn draw(&mut self, line: &[char], point: usize, ghost: &str) {
        let offs = offsets(self.pw, self.cols, line);
        let end = offs[line.len()];
        let room = self.cols - end % self.cols - 1;
        let mut ghost_w = 0;
        let ghost: String = ghost
            .chars()
            .take_while(|&c| {
                ghost_w += width(c);
                ghost_w <= room
            })
            .collect();
        let k = self
            .shown
            .iter()
            .zip(line)
            .take_while(|(a, b)| a == b)
            .count();
        let changed = k < line.len() || k < self.shown.len();
        if changed || ghost != self.shown_ghost {
            self.move_to(offs[k]);
            if k < line.len() {
                let s: String = line[k..].iter().collect();
                self.out.extend_from_slice(s.as_bytes());
                self.cur = end;
                self.wrap_at(end);
            } else {
                self.move_to(end);
            }
            if !ghost.is_empty() {
                self.out.extend_from_slice(self.dim.as_bytes());
                self.out.extend_from_slice(ghost.as_bytes());
                self.out.extend_from_slice(b"\x1b[0m");
                self.cur = end + ghost.chars().map(width).sum::<usize>();
            }
            self.out.extend_from_slice(b"\x1b[J");
            self.shown = line.to_vec();
            self.shown_ghost = ghost;
        }
        self.move_to(offs[point.min(line.len())]);
    }

    /// Cursor to the start of the prompt's last line.
    fn home(&mut self) {
        self.move_to(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    #[test]
    fn parses_keys() {
        assert_eq!(parse_key(b"a"), Some((Key::Char('a'), 1)));
        assert_eq!(parse_key(b"\x1b"), Some((Key::Esc, 1)));
        assert_eq!(parse_key(b"\x1b["), None);
        assert_eq!(
            parse_key(b"\x1b[1;5Cx"),
            Some((Key::Csi(b"1;5C".to_vec()), 6))
        );
        assert_eq!(parse_key(b"\x1bOA"), Some((Key::Ss3(b'A'), 3)));
        assert_eq!(parse_key(b"\x1bf"), Some((Key::Alt(b'f'), 2)));
        assert_eq!(parse_key("é".as_bytes()), Some((Key::Char('é'), 2)));
        assert_eq!(parse_key(&"é".as_bytes()[..1]), None);
        assert_eq!(parse_key(b"\x1b[200~ab"), None);
        assert_eq!(
            parse_key(b"\x1b[200~a\nb\x1b[201~z"),
            Some((Key::Paste(b"a\nb".to_vec()), 15))
        );
        assert_eq!(parse_key(b"\x7f"), Some((Key::Ctrl(0x7f), 1)));
    }

    #[test]
    fn fc_output_joins_continuation_lines() {
        let h = parse_fc("\t ls\n\t for x in 1\ndo echo $x; done\n\t echo a\n");
        assert_eq!(h, vec!["ls", "for x in 1\ndo echo $x; done", "echo a"]);
    }

    #[test]
    fn prompt_width_skips_markers_and_escapes() {
        let p = "line one\n\x01\x1b[32m\x02~/x\x01\x1b[0m\x02 ❯ ";
        let (bytes, w) = prompt_last_line(p, 80);
        assert_eq!(w, 6);
        assert_eq!(bytes, "\x1b[32m~/x\x1b[0m ❯ ".as_bytes());
        assert_eq!(prompt_last_line("\x1b]0;t\x07$ ", 80).1, 2);
    }

    #[test]
    fn wide_char_moves_to_next_row() {
        assert_eq!(offsets(8, 10, &chars("a界")), vec![8, 10, 12]);
        assert_eq!(offsets(0, 10, &chars("ab")), vec![0, 1, 2]);
    }

    #[test]
    fn words() {
        let l = chars("git  commit -m");
        assert_eq!(word_end(&l, 3), 11);
        assert_eq!(word_start(&l, 11), 5);
        assert_eq!(unix_word_start(&l, 14), 12);
        assert_eq!(unix_word_start(&l, 12), 5);
    }

    #[test]
    fn draw_writes_only_the_change() {
        let o = Opts {
            cols: 80,
            dim: "<d>".into(),
            ..Opts::default()
        };
        let mut s = Screen::new(&o);
        s.start("$ ");
        s.draw(&chars("gi"), 2, "t status");
        assert_eq!(s.out, b"$ gi<d>t status\x1b[0m\x1b[J\x1b[8D");
        s.out.clear();
        s.draw(&chars("git"), 3, " status");
        assert_eq!(s.out, b"t<d> status\x1b[0m\x1b[J\x1b[7D");
        s.out.clear();
        s.draw(&chars("git"), 3, " status");
        assert!(s.out.is_empty());
        s.draw(&chars("git"), 3, "");
        s.home();
        assert_eq!(s.out, b"\x1b[J\x1b[5D");
    }

    #[test]
    fn draw_wraps_rows() {
        let o = Opts {
            cols: 4,
            ..Opts::default()
        };
        let mut s = Screen::new(&o);
        s.start("$ ");
        s.draw(&chars("ab"), 2, "");
        assert_eq!(s.out, b"$ ab\r\n\x1b[J");
        s.out.clear();
        s.draw(&chars("ab"), 0, "");
        assert_eq!(s.out, b"\x1b[1A\x1b[2C");
        s.out.clear();
        s.home();
        assert_eq!(s.out, b"\x1b[2D");
    }

    #[test]
    fn keyseq_and_hex_round_trip() {
        assert_eq!(keyseq(b"\t\x1b[0n"), "\\011\\033\\133\\060\\156");
        assert_eq!(unhex(&hex(b"ls\r")), b"ls\r");
    }

    #[test]
    fn history_keeps_typed_line() {
        let o = Opts::default();
        let mut e = Editor::new(chars("ec"), 2, &o);
        e.hist = vec!["ls".into(), "a\nb".into()];
        assert!(e.history(true));
        assert_eq!(e.line, chars("ls"));
        assert!(!e.history(true));
        assert!(e.history(false));
        assert!(e.history(false));
        assert_eq!(e.line, chars("ec"));
    }
}
