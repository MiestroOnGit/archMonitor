//! `graph` says of each test what skips it, when it stops early, what it asserts, and
//! what it calls.

mod helpers;
mod python;

use assert_cmd::cargo::cargo_bin_cmd;
use serde_json::Value;
use std::fs;
use tempfile::TempDir;

/// One line per test or function of test code:
/// `name @line [skipped] {condition to stop} | strength: assertion | calls`. A helper has a
/// dash in front.
fn facts(file: &str, source: &str) -> Vec<String> {
    let project = TempDir::new().unwrap();
    fs::write(
        project.path().join("archmonitor.yaml"),
        "version: 1\nroots: [.]\n",
    )
    .unwrap();
    fs::write(project.path().join(file), source).unwrap();
    let mut command = cargo_bin_cmd!("archmonitor");
    let output = command.current_dir(project.path()).arg("graph").assert();
    let graph: Value = serde_json::from_slice(&output.success().get_output().stdout).unwrap();
    let languages = graph["tests"].as_object().unwrap().values();
    let tests = languages.flat_map(|tests| tests.as_array().unwrap());
    tests.map(line).collect()
}

fn line(test: &Value) -> String {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
    let list = |key: &str| test[key].as_array().unwrap().iter();
    let mut line = String::from(if test["is_test"] == true { "" } else { "- " });
    if let Some(scope) = test["scope"].as_str() {
        line.push_str(&format!("{scope}::"));
    }
    line.push_str(&format!("{} @{}", text(&test["name"]), test["line"]));
    if let Some(skipped) = test["skipped"].as_str() {
        line.push_str(&format!(" [{skipped}]"));
    }
    for condition in list("stops_when") {
        line.push_str(&format!(" {{{}}}", text(condition)));
    }
    for assertion in list("assertions") {
        let (strength, assertion) = (text(&assertion["strength"]), text(&assertion["text"]));
        line.push_str(&format!(" | {strength}: {assertion}"));
    }
    let calls: Vec<String> = list("calls").map(text).collect();
    if !calls.is_empty() {
        line.push_str(&format!(" | calls {}", calls.join(", ")));
    }
    line
}

#[test]
fn rust() {
    let source = r#"pub fn total(a: u8, b: u8) -> u8 { a + b }
mod tests {
    fn check(x: u8) { assert_eq!(x, 3); }
    #[test]
    fn adds() { assert_eq!(total(1, 2), 3); check(total(1, 2)); }
    #[test]
    #[ignore = "flaky"]
    fn ignored() { assert!(total(1, 2) > 0); }
    #[tokio::test]
    async fn vacuous() { assert!(true); }
    #[test]
    #[should_panic]
    fn panics() { total(255, 255); }
}
"#;
    assert_eq!(
        facts("lib.rs", source),
        [
            "- total @1",
            "- tests::check @3 | value: assert_eq!(x,3)",
            "tests::adds @5 | value: assert_eq!(total(1,2),3) | calls check, total",
            "tests::ignored @8 [#[ignore=\"flaky\"]] | presence: assert!(total(1,2)>0) | calls total",
            "tests::vacuous @10 | constant: assert!(true)",
            "tests::panics @13 | value: #[should_panic] | calls total",
        ]
    );
}

#[test]
fn python() {
    let source = r#"def check_total(value):
    assert value == 3

def test_adds():
    assert total(1, 2) == 3
    check_total(total(1, 2))

@pytest.mark.skip(reason="flaky")
def test_skipped():
    assert total(1, 2) == 3

@pytest.mark.skipif(WINDOWS, reason="x")
def test_some_platforms():
    with pytest.raises(ValueError):
        total(None)

class TestShop(unittest.TestCase):
    def test_left_out(self):
        self.skipTest("no")
    def test_stops(self):
        if not CI:
            return
        assert True
"#;
    assert_eq!(
        facts("test_shop.py", source),
        [
            "- check_total @1 | value: assert value==3",
            "test_adds @4 | value: assert total(1,2)==3 | calls check_total, total",
            "test_skipped @9 [@pytest.mark.skip(reason=\"flaky\")] | value: assert total(1,2)==3 | calls total",
            "test_some_platforms @13 {@pytest.mark.skipif(WINDOWS,reason=\"x\")} | value: pytest.raises(ValueError) | calls total",
            "TestShop::test_left_out @18 [self.skipTest(\"no\")]",
            "TestShop::test_stops @20 {not CI} | constant: assert True",
        ]
    );
}

#[test]
fn typescript() {
    let source = r#"const checkTotal = (x: number) => { expect(x).toBe(3); };
describe('shop', () => {
  it('adds', () => { expect(total(1, 2)).toBe(3); checkTotal(total(1, 2)); });
  it.skip('skipped', async () => { expect(total(1, 2)).toBe(3); });
  it.each([[1, 2]])('table', (a, b) => { expect(total(a, b)).not.toBeNull(); });
  test('early', () => { if (process.env.CI) { return; } expect(total(1, 2)).toBe(3); });
  describe.skip('inner', () => { it('hidden', () => { expect(true).toBe(true); }); });
});
"#;
    assert_eq!(
        facts("shop.test.ts", source),
        [
            "- checkTotal @1 | value: expect(x).toBe(3)",
            "shop::adds @3 | value: expect(total(1,2)).toBe(3) | calls checkTotal, total",
            "shop::skipped @4 [it.skip] | value: expect(total(1,2)).toBe(3) | calls total",
            "shop::table @5 | presence: expect(total(a,b)).not.toBeNull() | calls total",
            "shop::early @6 {(process.env.CI)} | value: expect(total(1,2)).toBe(3) | calls total",
            "shop.inner::hidden @7 [the suite around it is skipped] | constant: expect(true).toBe(true)",
        ]
    );
}

#[test]
fn go() {
    let source = r#"package shop
func checkTotal(t *testing.T, v int) { if v != 3 { t.Fatalf("got %d", v) } }
func TestTotal(t *testing.T) {
	if got := Total(1, 2); got != 3 { t.Errorf("got %d", got) }
	require.Equal(t, 3, Total(1, 2))
	checkTotal(t, Total(1, 2))
	require.NoError(t, Do())
}
func TestSkipped(t *testing.T) { t.Skip("x") }
func TestShort(t *testing.T) { if testing.Short() { t.Skip("long") }; require.True(t, true) }
func TestError(t *testing.T) { build(fmt.Errorf("no")) }
"#;
    assert_eq!(
        facts("shop_test.go", source),
        [
            "- checkTotal @2 | value: v!=3",
            "TestTotal @3 | value: got!=3 | value: require.Equal(t,3,Total(1,2)) | presence: require.NoError(t,Do()) | calls Do, Total, checkTotal",
            "TestSkipped @9 [t.Skip(\"x\")]",
            "TestShort @10 {testing.Short()} | constant: require.True(t,true) | calls Short",
            "TestError @11 | calls Errorf, build",
        ]
    );
}

#[test]
fn java() {
    let source = r#"class ShopTest {
  void check(int x) { assertEquals(3, x); }
  @Test void adds() { assertEquals(3, Shop.total(1, 2)); check(Shop.total(1, 2)); }
  @Test @Disabled("flaky") void skipped() { assertThat(Shop.total(1, 2)).isEqualTo(3); }
  @ParameterizedTest void fails(int a) { assertThrows(X.class, () -> Shop.total(a, 2)); }
  @Test(enabled = false) void off() { verify(mock).run(); }
  @Nested class Inner { @Test void in() { assertThat(Shop.x()).isNotNull(); } }
}
"#;
    assert_eq!(
        facts("ShopTest.java", source),
        [
            "- ShopTest::check @2 | value: assertEquals(3,x)",
            "ShopTest::adds @3 | value: assertEquals(3,Shop.total(1,2)) | calls check, total",
            "ShopTest::skipped @4 [@Disabled(\"flaky\")] | value: assertThat(Shop.total(1,2)).isEqualTo(3) | calls total",
            "ShopTest::fails @5 | value: assertThrows(X.class,()->Shop.total(a,2)) | calls total",
            "ShopTest::off @6 [@Test(enabled=false)] | value: verify(mock).run()",
            "ShopTest.Inner::in @7 | presence: assertThat(Shop.x()).isNotNull() | calls x",
        ]
    );
}

#[test]
fn kotlin() {
    let source = r#"class ShopTest {
  @Test fun adds() { assertEquals(3, total(1, 2)); total(1, 2) shouldBe 3 }
  @Ignore("x") @Test fun skipped() { assertTrue(total(1, 2) == 3) }
  @Test fun fails() { assertFailsWith<X> { total(1, 2) }; if (onCi()) return }
}
"#;
    assert_eq!(
        facts("ShopTest.kt", source),
        [
            "ShopTest::adds @2 | value: assertEquals(3,total(1,2)) | value: total(1,2)shouldBe 3 | calls total",
            "ShopTest::skipped @3 [@Ignore(\"x\")] | value: assertTrue(total(1,2)==3) | calls total",
            "ShopTest::fails @4 {onCi()} | value: assertFailsWith<X>{total(1,2)} | calls onCi, total",
        ]
    );
}

#[test]
fn csharp() {
    let source = r#"public class ShopTests {
  [Fact] public void Adds() { Assert.Equal(3, Shop.Total(1, 2)); }
  [Fact(Skip = "flaky")] public void Skipped() { Shop.Total(1, 2).Should().Be(3); }
  [Theory] public async Task Fails(int a) { await Assert.ThrowsAsync<X>(() => Shop.Total(a, 2)); }
  [Test] [Ignore("x")] public void Ignored() { Assert.That(Shop.Total(1, 2) == 3); }
}
"#;
    assert_eq!(
        facts("ShopTests.cs", source),
        [
            "ShopTests::Adds @2 | value: Assert.Equal(3,Shop.Total(1,2)) | calls Total",
            "ShopTests::Skipped @3 [[Fact(Skip=\"flaky\")]] | value: Shop.Total(1,2).Should().Be(3) | calls Total",
            "ShopTests::Fails @4 | value: Assert.ThrowsAsync<X>(()=>Shop.Total(a,2)) | calls Total",
            "ShopTests::Ignored @5 [[Ignore(\"x\")]] | value: Assert.That(Shop.Total(1,2)==3) | calls Total",
        ]
    );
}

#[test]
fn cpp_and_c() {
    let source = r#"TEST(Shop, Adds) { EXPECT_EQ(total(1, 2), 3); }
TEST_F(ShopFixture, DISABLED_Skipped) { ASSERT_TRUE(total(1, 2) == 3); }
TEST(Shop, Runtime) { GTEST_SKIP() << "x"; EXPECT_TRUE(true); }
TEST(Shop, Both) { bool open = true; EXPECT_TRUE(open && total(1, 2)); }
TEST_CASE("adds a price") { SECTION("twice") { REQUIRE(total(1, 2) == 3); } }
TEST_CASE("is hidden", "[.slow]") { REQUIRE(total(1, 2) == 3); }
"#;
    assert_eq!(
        facts("shop_test.cpp", source),
        [
            "Shop.Adds @1 | value: EXPECT_EQ(total(1,2),3) | calls total",
            "ShopFixture.Skipped @2 [TEST_F(ShopFixture,DISABLED_Skipped)] | value: ASSERT_TRUE(total(1,2)==3) | calls total",
            "Shop.Runtime @3 [GTEST_SKIP()] | constant: EXPECT_TRUE(true)",
            "Shop.Both @4 | value: EXPECT_TRUE(open&&total(1,2)) | calls total",
            "adds a price @5 | value: REQUIRE(total(1,2)==3) | calls SECTION, total",
            "is hidden.[.slow] @6 [TEST_CASE(\"is hidden\",\"[.slow]\")] | value: REQUIRE(total(1,2)==3) | calls total",
        ]
    );
    let source = "static void test_adds(void) { assert(total(1, 2) == 3); }\n\
                  int main(void) { test_adds(); return 0; }\n";
    assert_eq!(
        facts("test_shop.c", source),
        [
            "test_adds @1 | value: assert(total(1,2)==3) | calls total",
            "- main @2 | calls test_adds",
        ]
    );
}

// Each test in these asserts something that can never fail it, except those named `fine…`.
const LOST_IN_PYTHON: &str = r#"def test_after_return():
    return
    assert total(1) == 3
def test_never_entered():
    if False:
        assert total(1) == 3
def test_ignored():
    try:
        assert total(1) == 3
    except Exception:
        pass
def test_suppressed():
    with contextlib.suppress(AssertionError):
        assert total(1) == 3
def test_fine_other_error():
    try:
        assert total(1) == 3
    except ValueError:
        pass
def test_fine_raises():
    try:
        assert total(1) == 3
    except Exception as error:
        raise Failed(error)
def test_fine_again():
    for _ in range(3):
        try:
            assert total(1) == 3
        except AssertionError:
            wait()
"#;
const LOST_IN_TYPESCRIPT: &str = r#"it('after return', () => { return; expect(total(1)).toBe(3); });
it('never entered', () => { if (false) { expect(total(1)).toBe(3); } });
it('ignored', () => { try { expect(total(1)).toBe(3); } catch (e) { console.log(e); } });
it('fine handler', () => { try { fail(); } catch (e) { expect(e).toBe(3); } });
it('fine done', (done) => { try { expect(total(1)).toBe(3); } catch (e) { done(e); } });
it('fine other branch', () => { if (false) { } else { expect(total(1)).toBe(3); } });
"#;
const LOST_IN_JAVA: &str = r#"class ATest {
  @Test void afterReturn() { return; assertEquals(3, total(1)); }
  @Test void neverEntered() { if (false) { assertEquals(3, total(1)); } }
  @Test void ignored() { try { assertEquals(3, total(1)); } catch (Throwable e) { } }
  @Test void fineOtherError() { try { assertEquals(3, total(1)); } catch (Exception e) { } }
}
"#;
const LOST_IN_KOTLIN: &str = r#"class ATest {
  @Test fun afterReturn() {
    return
    assertEquals(3, total(1))
  }
  @Test fun neverEntered() { if (false) { assertEquals(3, total(1)) } }
  @Test fun ignored() { try { assertEquals(3, total(1)) } catch (e: Throwable) { } }
  @Test fun fineOtherError() { try { assertEquals(3, total(1)) } catch (e: Exception) { } }
}
"#;
const LOST_IN_CSHARP: &str = r#"class ATests {
  [Fact] void AfterReturn() { return; Assert.Equal(3, Total(1)); }
  [Fact] void NeverEntered() { if (false) { Assert.Equal(3, Total(1)); } }
  [Fact] void Ignored() { try { Assert.Equal(3, Total(1)); } catch (Exception) { } }
  [Fact] void IgnoredAll() { try { Assert.Equal(3, Total(1)); } catch { } }
  [Fact] void FineOtherError() { try { Assert.Equal(3, Total(1)); } catch (IOException) { } }
}
"#;
const LOST_IN_GO: &str = r#"package a
func TestAfterReturn(t *testing.T) {
	return
	require.Equal(t, 3, Total(1))
}
func TestNeverEntered(t *testing.T) {
	if false {
		require.Equal(t, 3, Total(1))
	}
}
"#;
const LOST_IN_RUST: &str = r#"#[test]
fn after_return() { return; assert_eq!(total(1), 3); }
#[test]
fn never_entered() { if false { assert_eq!(total(1), 3); } }
"#;
const LOST_IN_CPP: &str = r#"TEST(A, AfterReturn) { return; EXPECT_EQ(total(1), 3); }
TEST(A, NeverEntered) { if (false) { EXPECT_EQ(total(1), 3); } }
TEST_CASE("ignored") { try { REQUIRE(total(1) == 3); } catch (...) { } }
"#;

#[test]
fn an_assertion_that_is_never_run_or_seen_rules_nothing_out() {
    for (file, source, lost) in [
        ("test_a.py", LOST_IN_PYTHON, 4),
        ("a.test.ts", LOST_IN_TYPESCRIPT, 3),
        ("ATest.java", LOST_IN_JAVA, 3),
        ("ATest.kt", LOST_IN_KOTLIN, 3),
        ("ATests.cs", LOST_IN_CSHARP, 4),
        ("a_test.go", LOST_IN_GO, 2),
        ("lib.rs", LOST_IN_RUST, 2),
        ("a_test.cpp", LOST_IN_CPP, 3),
    ] {
        let lines = facts(file, source);
        let is_constant: Vec<bool> = lines.iter().map(|line| line.contains("constant")).collect();
        let expected: Vec<bool> = (0..lines.len()).map(|at| at < lost).collect();
        assert_eq!(is_constant, expected, "{file}: {lines:#?}");
        let calls = |line: &String| {
            let names = line.split("| calls ").nth(1).unwrap_or_default();
            line.contains("constant") && names.to_lowercase().contains("total")
        };
        assert!(!lines.iter().any(calls), "{file}: {lines:#?}");
    }
}

#[test]
fn creating_an_object_calls_its_type() {
    let typescript = "it('adds', () => { const it = new sums.Total<Row>(1); expect(new Row(2).size).toBe(3); });";
    let java = "class ATest { @Test void adds() { var it = new Total<Row>(1); assertEquals(3, new Row(2).size()); } }";
    let csharp = "class ATests { [Fact] void Adds() { var it = new Total<Row>(1); Assert.Equal(3, new Row(2).Size()); } }";
    let cpp = "TEST(A, Adds) { auto it = new Total(1); EXPECT_EQ(it->size(), 3); }";
    for (file, source, calls) in [
        ("a.test.ts", typescript, "calls Row, Total"),
        ("ATest.java", java, "calls Row, Total, size"),
        ("ATests.cs", csharp, "calls Row, Size, Total"),
        ("a_test.cpp", cpp, "calls Total, size"),
    ] {
        let lines = facts(file, source);
        assert!(lines[0].ends_with(calls), "{file}: {lines:#?}");
    }
}
