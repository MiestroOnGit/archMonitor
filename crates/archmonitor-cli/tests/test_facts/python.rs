use super::facts;

#[test]
fn python_can_skip_a_whole_file_or_class() {
    let test = "def test_adds():\n    assert total(1, 2) == 3\n";
    let is_skipped = |source: &str| {
        let lines = facts("test_shop.py", source);
        assert_eq!(lines.len(), 1, "{source}: {lines:#?}");
        lines[0].contains("[the suite around it is skipped]")
    };
    for skip in [
        "pytestmark = pytest.mark.skip",
        "pytestmark = [pytest.mark.slow, pytest.mark.skip(reason=\"later\")]",
        "pytestmark = pytest.mark.xfail(strict=False)",
        "__test__ = False",
    ] {
        assert!(is_skipped(&format!("{skip}\n{test}")), "{skip}");
        let class = format!(
            "class TestShop:\n    {skip}\n    {}",
            test.replace('\n', "\n    ")
        );
        assert!(is_skipped(&class), "{class}");
    }
    for plain in [
        "pytestmark = pytest.mark.slow",
        "pytestmark = pytest.mark.skipif(WINDOWS, reason=\"x\")",
        "__test__ = True",
        "skipped = pytest.mark.skip",
    ] {
        assert!(!is_skipped(&format!("{plain}\n{test}")), "{plain}");
    }
}

/// Python runs the last one.
#[test]
fn a_later_test_with_the_same_name_replaces_the_first() {
    let source =
        "def test_adds():\n    assert total(1) == 3\ndef test_adds():\n    assert total(1)\n";
    assert_eq!(
        facts("test_shop.py", source),
        ["test_adds @3 | value: assert total(1) | calls total"]
    );
}
