use anyhow::{Context, Result};
use std::io::{ErrorKind, Write};

/// Write to standard output. `print!` panics when the reader has gone away, as
/// in `archmonitor check | head -1`, and that is not an error here.
pub(crate) fn write_out(text: &str) -> Result<()> {
    let mut out = std::io::stdout().lock();
    let written = out.write_all(text.as_bytes()).and_then(|()| out.flush());
    match written {
        Err(error) if error.kind() == ErrorKind::BrokenPipe => Ok(()),
        written => written.context("failed to write to standard output"),
    }
}
