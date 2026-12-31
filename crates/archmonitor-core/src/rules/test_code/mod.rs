//! Rules about test code, and what counts as such.

mod no_production_depends_on_test;
mod paths;
mod weakened_tests;
pub(crate) use weakened_tests::unpaired_calls;

pub(super) use no_production_depends_on_test::NoProductionDependsOnTest;
pub(crate) use paths::{is_test_file_at, InTestCode};
pub(crate) use paths::{is_test_file_of, test_files};
pub(super) use weakened_tests::WeakenedTests;
