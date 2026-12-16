use super::Style::{Unix, Windows};

#[test]
fn unix_paths_are_javas() {
    assert_eq!(Unix.path("a//b/"), "a/b");
    assert_eq!(Unix.path("./a/../b"), "./a/../b");
    assert_eq!(Unix.path("a\\b"), "a\\b");
    assert_eq!(Unix.normalized("/x/./a/../../b/"), "/b");
    assert_eq!(Unix.normalized("/../a"), "/a");
    assert_eq!(Unix.normalized("../a/../../b"), "../../b");
    assert!(Unix.is_absolute("/a") && !Unix.is_absolute("a") && !Unix.is_absolute("C:\\a"));
    assert_eq!(Unix.in_folder("/x/y", "a.c"), "/x/y/a.c");
    assert_eq!(Unix.in_folder("/", "a.c"), "/a.c");
    assert_eq!(Unix.in_folder("", "a.c"), "a.c");
    assert_eq!(Unix.in_folder("/x", "/a.c"), "/a.c");
    assert_eq!(Unix.parent("/x/a.c").as_deref(), Some("/x"));
    assert_eq!(Unix.parent("/a.c").as_deref(), Some("/"));
    assert_eq!(Unix.parent("a.c"), None);
    assert_eq!(Unix.parent("/"), None);
    assert_eq!(Unix.file_name("/x/a.c"), "a.c");
    assert_eq!(Unix.absolute_in("/w", "src/../a.c"), "/w/src/../a.c");
    assert_eq!(Unix.relative("/x/build/snes", "/x/src/a.c"), "../../src/a.c");
    assert_eq!(Unix.relative("/x", "/x/a.c"), "a.c");
    assert_eq!(Unix.relative("/x/Build", "/x/build/a.c"), "../build/a.c");
    assert_eq!(Unix.compare("B.c", "a.c"), std::cmp::Ordering::Less);
    assert_eq!(Unix.key("/w", "./src/../A.h"), "/w/A.h");
    assert!(Unix.starts_with("/w", "inc/./stdint.h", "/w/inc") && Unix.starts_with("/w", "/w/inc/x/../y.h", "inc/"));
    assert!(!Unix.starts_with("/w", "/w/include/y.h", "/w/inc") && !Unix.starts_with("/w", "/w/Inc/y.h", "/w/inc"));
}

#[test]
fn windows_paths_are_javas() {
    // both separators, one backslash between names, none at the end; the drive as written
    assert_eq!(Windows.path("C:/kit//lib/"), "C:\\kit\\lib");
    assert_eq!(Windows.path("c:\\kit\\lib\\include/sdevkit/snes.h"), "c:\\kit\\lib\\include\\sdevkit\\snes.h");
    assert_eq!(Windows.path("C:/"), "C:\\");
    assert_eq!(Windows.path("C:a/b"), "C:a\\b");
    assert_eq!(Windows.path("/a/b"), "\\a\\b");
    assert_eq!(Windows.path("//server/share/a"), "\\\\server\\share\\a");
    assert_eq!(Windows.path("src/a.c"), "src\\a.c");
    assert!(Windows.is_absolute("C:\\a") && Windows.is_absolute("C:/") && Windows.is_absolute("\\\\s\\x\\a"));
    assert!(!Windows.is_absolute("\\a") && !Windows.is_absolute("C:a") && !Windows.is_absolute("a"));
    assert!(!Windows.is_absolute("/a"));

    assert_eq!(Windows.normalized("C:\\x\\.\\a\\..\\..\\b\\"), "C:\\b");
    assert_eq!(Windows.normalized("C:\\..\\a"), "C:\\a");
    assert_eq!(Windows.normalized("\\..\\a"), "\\a");
    assert_eq!(Windows.normalized("C:..\\a"), "C:..\\a");
    assert_eq!(Windows.normalized("..\\a\\..\\..\\b"), "..\\..\\b");
    assert_eq!(Windows.normalized("C:/kit/examples/hello/../../lib"), "C:\\kit\\lib");

    assert_eq!(Windows.in_folder("C:\\x\\y", "a.c"), "C:\\x\\y\\a.c");
    assert_eq!(Windows.in_folder("C:\\x", "sub/a.s"), "C:\\x\\sub\\a.s");
    assert_eq!(Windows.in_folder("C:\\", "a.c"), "C:\\a.c");
    assert_eq!(Windows.in_folder("C:", "a.c"), "C:a.c");
    assert_eq!(Windows.in_folder("", "a.c"), "a.c");
    assert_eq!(Windows.in_folder("C:\\x", "D:\\a.c"), "D:\\a.c");
    assert_eq!(Windows.in_folder("C:\\x", "\\a.c"), "C:\\a.c");
    assert_eq!(Windows.in_folder("C:\\x", "c:a.c"), "C:\\x\\a.c");
    assert_eq!(Windows.in_folder("C:\\x", "D:a.c"), "D:a.c");
    assert_eq!(Windows.in_folder("\\\\s\\x\\y", "a.c"), "\\\\s\\x\\y\\a.c");
    assert_eq!(Windows.in_folder("\\\\s\\x\\", "\\a.c"), "\\\\s\\x\\a.c");

    assert_eq!(Windows.parent("C:\\x\\a.c").as_deref(), Some("C:\\x"));
    assert_eq!(Windows.parent("C:\\a.c").as_deref(), Some("C:\\"));
    assert_eq!(Windows.parent("C:a.c").as_deref(), Some("C:"));
    assert_eq!(Windows.parent("\\a.c").as_deref(), Some("\\"));
    assert_eq!(Windows.parent("C:/x/a.c").as_deref(), Some("C:\\x"));
    assert_eq!(Windows.parent("a.c"), None);
    assert_eq!(Windows.parent("C:\\"), None);
    assert_eq!(Windows.file_name("C:\\x/a.c"), "a.c");
    assert_eq!(Windows.file_name("x\\hello.sfc"), "hello.sfc");

    assert_eq!(Windows.absolute_in("C:\\w", "src\\a.c"), "C:\\w\\src\\a.c");
    assert_eq!(Windows.absolute_in("C:\\w", "\\src\\a.c"), "C:\\src\\a.c");
    assert_eq!(Windows.absolute_in("C:\\w", "D:/a.c"), "D:\\a.c");

    assert_eq!(Windows.relative("C:\\x\\build\\snes", "C:\\x\\src\\a.c"), "..\\..\\src\\a.c");
    assert_eq!(Windows.relative("C:\\x", "C:\\x\\a.c"), "a.c");
    assert_eq!(Windows.relative("c:\\X\\Build", "C:\\x\\build\\a.c"), "a.c");
    assert_eq!(Windows.relative("C:\\x\\build", "D:\\lib\\a.c"), "D:\\lib\\a.c");

    assert_eq!(Windows.compare("B.c", "a.c"), std::cmp::Ordering::Greater);
    assert_eq!(Windows.compare("a.c", "A.c"), std::cmp::Ordering::Equal);
    assert_eq!(Windows.key("C:\\w", ".\\src\\..\\a.h"), Windows.key("c:\\W", "A.H"));
    assert!(Windows.starts_with("C:\\w", "inc/stdint.h", "c:\\W\\Inc") && !Windows.starts_with("C:\\w", "D:\\w\\inc\\a.h", "inc"));
}
