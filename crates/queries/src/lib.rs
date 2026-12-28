//! Rules in SQL about the facts of a project, on SQLite in memory.
//!
//! The facts come from code that nobody has reviewed yet, so a rule must not trust their
//! size. Every query has a limit on time and on memory. Reaching one is an error, never an
//! empty answer.

mod limits;

pub use limits::Limits;
use rusqlite::fallible_iterator::FallibleIterator;
use rusqlite::types::{Assign, Value};
use rusqlite::{params_from_iter, Connection, ErrorCode, ToSql};
use std::time::Duration;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum QueryError {
    #[error("the query took longer than {} s", .0.as_secs())]
    Time(Duration),
    #[error("the query needed more than {0} MB of memory")]
    Memory(u32),
    #[error(transparent)]
    Sql(#[from] rusqlite::Error),
}

/// One value of a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell<'a> {
    Text(&'a str),
    Number(i64),
    Flag(bool),
    Missing,
}

/// One value that a query returned. A flag comes back as 0 or 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Text(String),
    Number(i64),
    Missing,
}

/// Facts as tables, and the queries about them.
pub struct Database {
    connection: Connection,
    limits: Limits,
}

impl Database {
    pub fn new(limits: Limits) -> Result<Self, QueryError> {
        let connection = Connection::open_in_memory()?;
        limits.apply(&connection)?;
        Ok(Self { connection, limits })
    }

    /// Add a table with a column for each name.
    pub fn add_table<'a, const N: usize>(
        &mut self,
        name: &str,
        columns: [&str; N],
        rows: impl IntoIterator<Item = [Cell<'a>; N]>,
    ) -> Result<(), QueryError> {
        let limits = self.limits;
        let add = || {
            let transaction = self.connection.transaction()?;
            let marks = vec!["?"; N].join(", ");
            let columns = columns.join(", ");
            transaction.execute_batch(&format!("CREATE TABLE {name} ({columns})"))?;
            let mut insert =
                transaction.prepare(&format!("INSERT INTO {name} VALUES ({marks})"))?;
            for row in rows {
                insert.execute(params_from_iter(row))?;
            }
            drop(insert);
            transaction.commit()
        };
        add().map_err(|error| limits.explain(error))
    }

    /// Run the statements of a rule, and return the rows of the `SELECT` at its end.
    pub fn run(&mut self, script: &str) -> Result<Vec<Vec<Answer>>, QueryError> {
        self.limits.start(&mut self.connection)?;
        self.rows(script)
            .map_err(|error| self.limits.explain(error))
    }

    fn rows(&self, script: &str) -> rusqlite::Result<Vec<Vec<Answer>>> {
        let mut found = Vec::new();
        let mut statements = rusqlite::Batch::new(&self.connection, script);
        while let Some(mut statement) = statements.next()? {
            let width = statement.column_count();
            let mut rows = statement.raw_query();
            while let Some(row) = rows.next()? {
                let cells = (0..width).map(|at| Ok(Answer::from(row.get::<_, Value>(at)?)));
                found.push(cells.collect::<rusqlite::Result<_>>()?);
            }
        }
        Ok(found)
    }
}

impl ToSql for Cell<'_> {
    fn to_sql(&self, to: Assign<'_>) -> rusqlite::Result<()> {
        match self {
            Cell::Text(text) => to.assign_transient_text(text),
            Cell::Number(number) => to.assign_int(*number),
            Cell::Flag(flag) => to.assign_int((*flag).into()),
            Cell::Missing => to.assign_null(),
        }
    }
}

impl From<Value> for Answer {
    fn from(value: Value) -> Self {
        match value {
            Value::Text(text) => Self::Text(text),
            Value::Integer(number) => Self::Number(number),
            Value::Real(number) => Self::Text(number.to_string()),
            Value::Null | Value::Blob(_) => Self::Missing,
        }
    }
}

fn is(error: &rusqlite::Error, code: ErrorCode) -> bool {
    error.sqlite_error_code() == Some(code)
}
