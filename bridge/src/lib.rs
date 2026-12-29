//! Synchronous C ABI for the single-threaded Blood CLI. All slices are borrowed
//! only during the call. No Rust allocation or unwinding crosses the ABI.
use rom::{cache::BuildReportCache, terminal::LiveTerminal};
use std::{
    cell::RefCell,
    fmt::Write as _,
    io::{self, Write as _},
    path::Path,
};
use yansi::Paint as _;

fn boundary(operation: impl FnOnce() -> io::Result<()> + std::panic::UnwindSafe) -> i32 {
    match std::panic::catch_unwind(operation) {
        Ok(Ok(())) => 0,
        Ok(Err(e)) if e.kind() == io::ErrorKind::BrokenPipe => 141,
        Ok(Err(e)) => {
            let _ = writeln!(io::stderr(), "bx: {e}");
            1
        }
        Err(_) => 1,
    }
}

// SAFETY: Blood passes a readable, immutable slice for this call's duration.
unsafe fn bytes<'a>(ptr: *const u8, len: usize) -> io::Result<&'a [u8]> {
    if len == 0 {
        return Ok(&[]);
    }
    if ptr.is_null() || len > isize::MAX as usize {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // SAFETY: the caller guarantees the allocation and lifetime, checked above for null/size.
    Ok(unsafe { std::slice::from_raw_parts(ptr, len) })
}

fn diff(old: &Path, new: &Path, full: bool, color: bool) -> io::Result<String> {
    let store = dix::Store::open();
    let snapshot = |path| {
        store
            .query_snapshot_document(path)
            .map_err(|e| io::Error::other(e.to_string()))
    };
    let old = snapshot(old)?;
    let new = snapshot(new)?;
    let report = dix::diff_store_snapshots(&old.snapshot, &new.snapshot);
    if color {
        yansi::enable()
    } else {
        yansi::disable()
    }
    let mut out = format!(
        "{} {}\n{} {}\n",
        "<<<".bold(),
        old.path.as_str(),
        ">>>".bold(),
        new.path.as_str()
    );
    let hidden = dix::write_diff_report(
        &mut out,
        &report,
        dix::RenderOptions {
            full,
            ..Default::default()
        },
    )
    .map_err(io::Error::other)?;
    if hidden > 0 {
        writeln!(
            out,
            "\n{}: {} hidden {}",
            "NOTE".bold(),
            hidden.yellow(),
            "(--diff=full to show)".dim()
        )
        .map_err(io::Error::other)?;
    }
    Ok(out)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn bx_diff(
    old: *const u8,
    old_len: usize,
    new: *const u8,
    new_len: usize,
    full: bool,
    color: bool,
) -> i32 {
    boundary(|| {
        // SAFETY: each pair is a borrowed Blood [u8] argument.
        let (old, new) = unsafe { (bytes(old, old_len)?, bytes(new, new_len)?) };
        let report = diff(
            Path::new(str::from_utf8(old).map_err(io::Error::other)?),
            Path::new(str::from_utf8(new).map_err(io::Error::other)?),
            full,
            color,
        )?;
        let mut stdout = io::stdout().lock();
        stdout.write_all(report.as_bytes())?;
        stdout.flush()
    })
}

struct Monitor {
    stream: rom::StreamEngine,
    terminal: LiveTerminal<io::Stderr>,
    render: rom::RenderConfig,
    cache: BuildReportCache,
}

impl Monitor {
    fn new(color: bool) -> io::Result<Self> {
        let cache = BuildReportCache::new(
            BuildReportCache::default_cache_path().map_err(io::Error::other)?,
        );
        let mut config = rom::Config::default();
        config.render.ansi = color;
        let mut stream = rom::StreamEngine::new(config.engine);
        stream
            .engine_mut()
            .set_resolver(rom::FilesystemResolver::default());
        stream.engine_mut().load_history(&cache);
        let mut terminal = LiveTerminal::new(io::stderr());
        if !rom::terminal::is_live() || std::env::var_os("TERM").is_some_and(|s| s == "dumb") {
            terminal.retire()?;
        }
        Ok(Self {
            stream,
            terminal,
            render: config.render,
            cache,
        })
    }

    fn write_logs(&mut self, items: Vec<rom::Output>) -> io::Result<()> {
        for item in items {
            match item {
                rom::Output::Passthrough(bytes) => self.terminal.write_all(&bytes)?,
                rom::Output::Log(line) => writeln!(
                    self.terminal,
                    "{}",
                    rom::display::format_log(&line, &self.render)
                )?,
            }
        }
        Ok(())
    }

    fn update(&mut self, chunk: &[u8]) -> io::Result<()> {
        let now = rom::state::current_time();
        if !chunk.is_empty() {
            let result = self.stream.push_at(chunk, now).map_err(io::Error::other)?;
            self.write_logs(result.output)?;
        }
        self.stream.engine_mut().poll_lookups(now);
        self.frame(now, false)
    }

    fn frame(&mut self, now: f64, last: bool) -> io::Result<()> {
        let state = self.stream.engine().state();
        // A redirected PTY may lack a controlling terminal for size queries.
        if self
            .terminal
            .render(state, &self.render, now, last)
            .is_err()
        {
            self.terminal.retire()?;
        }
        if last && self.terminal.is_retired() {
            self.terminal.append_final(state, &self.render, now)?;
        }
        Ok(())
    }

    fn finish(&mut self, success: bool) -> io::Result<()> {
        let now = rom::state::current_time();
        let result = self.stream.finish_at(now).map_err(io::Error::other)?;
        self.write_logs(result.output)?;
        if success {
            self.stream.engine_mut().mark_planned_available();
        }
        self.frame(now, true)?;
        self.terminal.finish()?;
        self.stream
            .engine()
            .save_history(&self.cache)
            .map_err(io::Error::other)
    }
}

// One build per CLI thread. Taking the slot on finish also drops it on errors.
thread_local! { static ACTIVE: RefCell<Option<Monitor>> = const { RefCell::new(None) }; }

#[unsafe(no_mangle)]
extern "C" fn bx_rom_start(color: bool) -> i32 {
    boundary(|| {
        ACTIVE.with_borrow_mut(|slot| {
            if slot.is_some() {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
            *slot = Some(Monitor::new(color)?);
            Ok(())
        })
    })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn bx_rom_feed(ptr: *const u8, len: usize) -> i32 {
    boundary(|| {
        ACTIVE.with_borrow_mut(|slot| {
            let monitor = slot.as_mut().ok_or(io::ErrorKind::NotConnected)?;
            // SAFETY: the borrowed input is read synchronously; ROM owns any partial line.
            monitor.update(unsafe { bytes(ptr, len)? })
        })
    })
}

#[unsafe(no_mangle)]
extern "C" fn bx_rom_finish(success: bool) -> i32 {
    boundary(|| {
        ACTIVE
            .take()
            .ok_or(io::ErrorKind::NotConnected)?
            .finish(success)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_slice_is_rejected_before_access() {
        // SAFETY: null inputs are explicitly checked before dereferencing.
        unsafe {
            assert!(bytes(std::ptr::null(), 0).is_ok_and(<[u8]>::is_empty));
            assert!(bytes(std::ptr::null(), 1).is_err());
        }
    }

    #[test]
    #[ignore = "requires two store paths, exercised by the Nix integration job"]
    fn diff_real_store_paths() {
        let old = std::env::var_os("BX_TEST_OLD").expect("first store path");
        let new = std::env::var_os("BX_TEST_NEW").expect("second store path");
        for full in [false, true] {
            let report =
                diff(Path::new(&old), Path::new(&new), full, false).expect("query local store");
            assert!(report.starts_with("<<< /nix/store/"));
            assert!(report.contains("\n>>> /nix/store/"));
            assert!(!report.contains('\x1b'));
        }
    }
}
