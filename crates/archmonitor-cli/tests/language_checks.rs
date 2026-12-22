#[path = "language_checks/c_family.rs"]
mod c_family;
#[path = "language_checks/coverage.rs"]
mod coverage;
#[path = "language_checks/csharp.rs"]
mod csharp;
#[path = "language_checks/ecma.rs"]
mod ecma;
#[path = "language_checks/examples.rs"]
mod examples;
#[path = "language_checks/harness.rs"]
mod harness;
#[path = "language_checks/java.rs"]
mod java;
#[path = "language_checks/python.rs"]
mod python;
#[path = "language_checks/rust.rs"]
mod rust;
#[path = "language_checks/stub.rs"]
mod stub;

use coverage::{all_cases, assert_matrix};
use harness::run_cases;

#[test]
fn every_language_covers_every_builtin_rule() {
    assert_matrix(&all_cases());
}

#[test]
fn java_checks_match_source() {
    run_cases(&java::cases());
}

#[test]
fn csharp_checks_match_source() {
    run_cases(&csharp::cases());
}

#[test]
fn typescript_checks_match_source() {
    run_cases(&ecma::typescript_cases());
}

#[test]
fn javascript_checks_match_source() {
    run_cases(&ecma::javascript_cases());
}

#[test]
fn python_checks_match_source() {
    run_cases(&python::cases());
}

#[test]
fn c_checks_match_source() {
    run_cases(&c_family::c_cases());
}

#[test]
fn cpp_checks_match_source() {
    run_cases(&c_family::cpp_cases());
}

#[test]
fn rust_checks_match_source() {
    run_cases(&rust::cases());
}

#[test]
fn go_checks_match_source() {
    run_cases(&examples::cases("go"));
}

#[test]
fn kotlin_checks_match_source() {
    run_cases(&examples::cases("kotlin"));
}

#[test]
fn stub_checks_match_source() {
    run_cases(&stub::cases());
}
