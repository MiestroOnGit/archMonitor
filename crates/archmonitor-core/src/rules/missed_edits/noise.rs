//! Files that a program writes, or that change with every release.

use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use std::path::Path;
use std::sync::OnceLock;

const NOISE: &[&str] = &[
    // Lock files.
    "**/{package-lock.json,npm-shrinkwrap.json,pnpm-lock.yaml,bun.lockb,go.sum,go.work.sum}",
    "**/{packages.lock.json,gradle.lockfile,*.lock}",
    // Lists of changes.
    "**/{changelog,changes,history,news,release-notes,release_notes,releasenotes}",
    "**/{changelog,changes,history,news,release-notes,release_notes,releasenotes}*.{md,mdx,rst,txt,adoc}",
    "**/{.changeset,changelog,changelogs,changelog.d}/**",
    // Expected results of tests.
    "**/{snapshot,snapshots,__snapshots__}/**",
    "**/*.{snap,snap.new}",
    "**/*.{approved,verified,received}.*",
    // Generated and copied code.
    "**/{dist,build,out,gen,generated,__generated__}/**",
    "**/{vendor,vendored,node_modules,third_party,thirdparty}/**",
    "**/*.{min.js,min.css,js.map,css.map,pb.go,pb.cc,pb.h,g.cs,designer.cs}",
    "**/*_pb2{,_grpc}.{py,pyi}",
    "**/*[._-]generated.*",
    "**/zz_generated*",
    "**/{mock,mocks}/**",
    "**/mock_*.go",
];

pub(super) fn is_noise(file: &Path) -> bool {
    static GLOBS: OnceLock<GlobSet> = OnceLock::new();
    GLOBS.get_or_init(compile).is_match(file)
}

fn compile() -> GlobSet {
    let mut globs = GlobSetBuilder::new();
    for glob in NOISE {
        let mut glob = GlobBuilder::new(glob);
        let glob = glob.case_insensitive(true).literal_separator(true).build();
        globs.add(glob.expect("a glob of this list compiles"));
    }
    globs.build().expect("the globs of this list compile")
}

#[cfg(test)]
mod tests {
    use super::is_noise;
    use std::path::Path;

    #[test]
    fn leaves_out_what_a_program_or_a_release_writes() {
        for file in [
            "Cargo.lock",
            "web/package-lock.json",
            "CHANGELOG.md",
            "docs/release-notes-1.2.md",
            "NEWS",
            ".changeset/brave-cats.md",
            "ui/__snapshots__/list.tsx",
            "cli/snapshots/help.snap",
            "Shop.Tests/Report.approved.txt",
            "web/dist/app.js",
            "api/store.pb.go",
            "api/store_pb2_grpc.py",
            "Shop/Form.Designer.cs",
            "api/zz_generated.deepcopy.go",
            "store/mock_store.go",
            "third_party/zlib/zlib.h",
        ] {
            assert!(is_noise(Path::new(file)), "{file} says nothing");
        }
        for file in [
            "src/history.rs",
            "src/changes.py",
            "src/builder.ts",
            "docs/outline.md",
            "src/lock.rs",
            "store/store.go",
        ] {
            assert!(!is_noise(Path::new(file)), "{file} counts");
        }
    }
}
