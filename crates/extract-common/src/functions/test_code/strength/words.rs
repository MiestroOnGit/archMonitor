//! The names and parts of assertions, in the libraries of all languages.

/// Assertions that pass for `true`, whatever stands behind it.
pub(super) const HOLDS: &[&str] = &[
    "ASSERT_TRUE",
    "BOOST_CHECK",
    "BOOST_REQUIRE",
    "CHECK",
    "EXPECT_TRUE",
    "IsTrue",
    "REQUIRE",
    "True",
    "assert",
    "assertTrue",
    "assert_",
    "debug_assert",
    "ok",
];

/// Assertions that compare only their arguments. A helper of the project such as
/// `assert_parses("arabic.pdf")` runs code with them, so it is not one of these.
pub(super) const COMPARES_ARGUMENTS: &[&str] = &[
    "AreEqual",
    "AreNotEqual",
    "AreSame",
    "BOOST_CHECK_EQUAL",
    "BOOST_REQUIRE_EQUAL",
    "Equal",
    "EqualValues",
    "False",
    "IsFalse",
    "NotEqual",
    "NotNull",
    "Same",
    "assertEqual",
    "assertEquals",
    "assertFalse",
    "assertNotEquals",
    "assertNotNull",
    "assertSame",
    "assertThat",
    "assert_eq",
    "assert_ne",
    "deepEqual",
    "deepStrictEqual",
    "debug_assert_eq",
    "equal",
    "expect",
    "expectThat",
    "strictEqual",
];

/// Starts of the comparing macros of C and C++.
pub(super) const COMPARES_MACROS: &[&str] = &["ASSERT_", "CHECK_", "EXPECT_", "REQUIRE_"];

/// Assertions that something is at least as large as the value behind it.
pub(super) const AT_LEAST: &[&str] = &[
    "EXPECT_GE",
    "GreaterOrEqual",
    "assertGreaterEqual",
    "isGreaterThanOrEqualTo",
    "toBeGreaterThanOrEqual",
];

/// Ends of an expression that counts something, so that it is never negative.
pub(super) const COUNTS: &[&str] = &[
    ".Count", ".Len()", ".Length", ".count()", ".len()", ".length", ".size", ".size()",
];

/// Parts of a condition that only looks for the kind of a value.
pub(super) const KIND: &[&str] = &[
    "hasattr(",
    "instanceof ",
    "isArray(",
    "isinstance(",
    "typeof ",
];

/// Parts of an assertion that only looks for the presence of a value.
pub(super) const PRESENCE: &[&str] = &[
    "!=NULL",
    "!=nil",
    "!=null",
    "==nil",
    "NoError(",
    "NotBeNull(",
    "NotEmpty(",
    "NotNil(",
    "NotNull(",
    "assertIsNotNone(",
    "is not None",
    "isInstanceOf(",
    "isNotEmpty(",
    "isNotNull(",
    "isPresent(",
    "is_err()",
    "is_ok()",
    "is_some()",
    "not.toBeNull()",
    "not.toBeUndefined()",
    "oesNotThrow(",
    "shouldNotBeNull",
    "to.be.ok",
    "to.exist",
    "toBeDefined()",
    "toBeGreaterThan(0)",
    "toBeInstanceOf(",
    "toBeTruthy()",
    "toHaveBeenCalled()",
    "toThrow()",
];

/// Calls behind such a part that do compare a value, as in
/// `assertThatThrownBy(…).isInstanceOf(…).hasMessage(…)`.
pub(super) const COMPARES: &[&str] = &[
    ".contains",
    ".endsWith(",
    ".equal(",
    ".equals(",
    ".hasMessage",
    ".hasSize(",
    ".isEqualTo(",
    ".isSameAs(",
    ".isZero(",
    ".matches(",
    ".satisfies(",
    ".startsWith(",
    ".toContain",
    ".toEqual(",
    ".toMatch",
    ".toStrictEqual(",
    "CalledWith(",
];

/// Arguments that any value fits.
pub(super) const WILDCARDS: &[&str] = &[
    "ANY",
    "It.IsAny<",
    "any(",
    "anyString(",
    "expect.any(",
    "expect.anything(",
    "mock.ANY",
];
