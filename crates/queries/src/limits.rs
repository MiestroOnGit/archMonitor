use super::{is, QueryError};
use rusqlite::limits::Limit;
use rusqlite::{Connection, ErrorCode};
use std::time::{Duration, Instant};

/// How many steps SQLite makes between two looks at the clock.
const STEPS: i32 = 1_000;

/// The time limit works between the steps of a query, and one call of `LIKE` or `instr` is
/// one step. Short texts keep each call short.
const LONGEST_TEXT: i32 = 1_000_000;
const LONGEST_PATTERN: i32 = 1_000;

/// What one query may use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub time: Duration,
    /// Counts for all databases of the process together, tables included.
    pub megabytes: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            time: Duration::from_secs(30),
            megabytes: 2_000,
        }
    }
}

impl Limits {
    pub(super) fn apply(self, connection: &Connection) -> Result<(), QueryError> {
        // Without this a large sort goes to a file in the temporary directory.
        connection.pragma_update(None, "temp_store", "MEMORY")?;
        let bytes = i64::from(self.megabytes) * 1024 * 1024;
        connection.pragma_update_and_check(None, "hard_heap_limit", bytes, |_| Ok(()))?;
        connection.set_limit(Limit::SQLITE_LIMIT_LENGTH, LONGEST_TEXT)?;
        connection.set_limit(Limit::SQLITE_LIMIT_LIKE_PATTERN_LENGTH, LONGEST_PATTERN)?;
        Ok(())
    }

    /// Start the clock for a query.
    pub(super) fn start(self, connection: &mut Connection) -> Result<(), QueryError> {
        let end = Instant::now() + self.time;
        connection.progress_handler(STEPS, Some(move || Instant::now() > end))?;
        Ok(())
    }

    pub(super) fn explain(self, error: rusqlite::Error) -> QueryError {
        if is(&error, ErrorCode::OperationInterrupted) {
            QueryError::Time(self.time)
        } else if is(&error, ErrorCode::OutOfMemory) {
            QueryError::Memory(self.megabytes)
        } else {
            QueryError::Sql(error)
        }
    }
}
