#!/usr/bin/env python3
"""Verify adapters invoke `archmonitor check` through a fake native binary."""

from __future__ import annotations

import os
import shutil
import stat
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
INTEGRATIONS = ROOT / "integrations"


def write_fake(bin_dir: Path, log_file: Path) -> Path:
    fake = bin_dir / "archmonitor"
    fake.write_text(
        "#!/bin/sh\n"
        f"printf '%s\\n' \"$@\" > '{log_file}'\n"
        "exit \"${ARCHMONITOR_FAKE_EXIT:-0}\"\n",
        encoding="utf-8",
    )
    fake.chmod(fake.stat().st_mode | stat.S_IEXEC)
    return fake


def read_argv(log_file: Path) -> list[str]:
    return [line for line in log_file.read_text(encoding="utf-8").splitlines() if line]


def run(cmd: list[str], *, cwd: Path, env: dict[str, str]) -> subprocess.CompletedProcess[str]:
    return subprocess.run(cmd, cwd=cwd, env=env, text=True, capture_output=True)


def expect(condition: bool, message: str) -> None:
    if not condition:
        raise AssertionError(message)


def check_npm(env: dict[str, str], log_file: Path) -> str:
    log_file.write_text("", encoding="utf-8")
    result = run(
        ["node", str(INTEGRATIONS / "npm" / "bin" / "archmonitor.js"), "check", "--format", "text"],
        cwd=ROOT,
        env=env,
    )
    expect(result.returncode == 0, f"npm wrapper failed: {result.stderr}")
    argv = read_argv(log_file)
    expect(argv[:1] == ["check"], f"npm wrapper argv was {argv}")
    return "npm wrapper invoked archmonitor check"


def check_shell(env: dict[str, str], log_file: Path) -> str:
    log_file.write_text("", encoding="utf-8")
    script = INTEGRATIONS / "shell" / "ci.sh"
    result = run(["sh", str(script), "--format", "json"], cwd=ROOT, env=env)
    expect(result.returncode == 0, f"shell helper failed: {result.stderr}")
    argv = read_argv(log_file)
    expect(argv[:1] == ["check"], f"shell helper argv was {argv}")
    return "shell helper invoked archmonitor check"


def check_bazel_runner(env: dict[str, str], log_file: Path) -> str:
    log_file.write_text("", encoding="utf-8")
    script = INTEGRATIONS / "bazel" / "run_archmonitor.sh"
    result = run(["sh", str(script)], cwd=ROOT, env=env)
    expect(result.returncode == 0, f"bazel runner failed: {result.stderr}")
    argv = read_argv(log_file)
    expect(argv[:1] == ["check"], f"bazel runner argv was {argv}")
    bzl = (INTEGRATIONS / "bazel" / "archmonitor.bzl").read_text(encoding="utf-8")
    expect("check --format" in bzl, "bazel rule must invoke archmonitor check")
    return "bazel runner invoked archmonitor check"


def check_cmake(env: dict[str, str], log_file: Path, work: Path) -> str:
    if shutil.which("cmake") is None:
        return "cmake skipped: cmake not installed"
    log_file.write_text("", encoding="utf-8")
    build = work / "cmake-build"
    configure_env = env.copy()
    configure_env.pop("ARCHMONITOR_BIN", None)
    configure = run(
        ["cmake", "-S", str(INTEGRATIONS / "cmake" / "fixture"), "-B", str(build)],
        cwd=ROOT,
        env=configure_env,
    )
    if configure.returncode != 0 and "CMAKE_ROOT" in (configure.stderr + configure.stdout):
        configure_env.pop("LD_LIBRARY_PATH", None)
        configure = run(
            ["cmake", "-S", str(INTEGRATIONS / "cmake" / "fixture"), "-B", str(build)],
            cwd=ROOT,
            env=configure_env,
        )
        env = env.copy()
        env.pop("LD_LIBRARY_PATH", None)
    expect(configure.returncode == 0, f"cmake configure failed: {configure.stderr}\n{configure.stdout}")
    build_result = run(
        ["cmake", "--build", str(build), "--target", "archmonitor_check"],
        cwd=ROOT,
        env=env,
    )
    expect(
        build_result.returncode == 0,
        f"cmake target failed: {build_result.stderr}\n{build_result.stdout}",
    )
    argv = read_argv(log_file)
    expect(argv[:1] == ["check"], f"cmake target argv was {argv}")
    return "cmake fixture invoked archmonitor check"


def cargo_archmonitor_bin() -> Path | None:
    target_dir = os.environ.get("CARGO_TARGET_DIR")
    candidates = []
    if target_dir:
        candidates.append(Path(target_dir) / "debug" / "cargo-archmonitor")
        candidates.append(Path(target_dir) / "release" / "cargo-archmonitor")
    candidates.append(ROOT / "target" / "debug" / "cargo-archmonitor")
    candidates.append(ROOT / "target" / "release" / "cargo-archmonitor")
    which = shutil.which("cargo-archmonitor")
    if which:
        candidates.append(Path(which))
    for candidate in candidates:
        if candidate.is_file():
            return candidate
    return None


def check_cargo(env: dict[str, str], log_file: Path, work: Path) -> str:
    binary = cargo_archmonitor_bin()
    if binary is None:
        return "cargo skipped: cargo-archmonitor not built"
    log_file.write_text("", encoding="utf-8")
    result = run([str(binary), "archmonitor"], cwd=work, env=env)
    expect(result.returncode == 0, f"cargo-archmonitor failed: {result.stderr}\n{result.stdout}")
    argv = read_argv(log_file)
    expect(argv[:1] == ["check"], f"cargo-archmonitor argv was {argv}")
    if shutil.which("cargo") is None:
        return "cargo-archmonitor invoked archmonitor check"
    cargo_env = env.copy()
    cargo_env["PATH"] = str(binary.parent) + os.pathsep + cargo_env.get("PATH", "")
    log_file.write_text("", encoding="utf-8")
    project = work / "cargo-proj"
    project.mkdir(exist_ok=True)
    (project / "Cargo.toml").write_text(
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        encoding="utf-8",
    )
    (project / "src").mkdir(exist_ok=True)
    (project / "src" / "lib.rs").write_text("pub fn n() {}\n", encoding="utf-8")
    cargo_result = run(["cargo", "archmonitor"], cwd=project, env=cargo_env)
    expect(
        cargo_result.returncode == 0,
        f"cargo archmonitor failed: {cargo_result.stderr}\n{cargo_result.stdout}",
    )
    argv = read_argv(log_file)
    expect(argv[:1] == ["check"], f"cargo archmonitor argv was {argv}")
    return "cargo archmonitor invoked archmonitor check"


def gradle_command() -> list[str]:
    wrapper = INTEGRATIONS / "gradle" / "gradlew"
    expect(wrapper.is_file(), "gradle wrapper missing: integrations/gradle/gradlew")
    return ["sh", str(wrapper)]


def check_gradle(env: dict[str, str], log_file: Path) -> str:
    gradle = gradle_command()
    log_file.write_text("", encoding="utf-8")
    fixture = INTEGRATIONS / "gradle" / "fixture"
    result = run(
        [*gradle, "archMonitorCheck", "--offline", "--quiet"],
        cwd=fixture,
        env=env,
    )
    if result.returncode != 0:
        result = run(
            [*gradle, "archMonitorCheck", "--quiet"],
            cwd=fixture,
            env=env,
        )
    expect(result.returncode == 0, f"gradle task failed: {result.stderr}\n{result.stdout}")
    argv = read_argv(log_file)
    expect(argv[:1] == ["check"], f"gradle task argv was {argv}")
    return "gradle fixture invoked archmonitor check"


def check_java_helpers(work: Path) -> list[str]:
    notes: list[str] = []
    javac = shutil.which("javac")
    java = shutil.which("java")
    expect(javac is not None and java is not None, "javac/java required for helper unit checks")

    gradle_classes = work / "gradle-classes"
    gradle_classes.mkdir()
    compile_gradle = run(
        [
            javac,
            "-d",
            str(gradle_classes),
            str(INTEGRATIONS / "gradle" / "src" / "main" / "java" / "dev" / "archmonitor" / "ArchMonitorBinary.java"),
            str(INTEGRATIONS / "gradle" / "ArchMonitorBinaryTest.java"),
        ],
        cwd=ROOT,
        env=os.environ.copy(),
    )
    expect(compile_gradle.returncode == 0, f"gradle helper compile failed: {compile_gradle.stderr}")
    gradle_test_env = os.environ.copy()
    gradle_test_env["CLASSPATH"] = str(gradle_classes)
    gradle_run = run(["java", "ArchMonitorBinaryTest"], cwd=gradle_classes, env=gradle_test_env)
    expect(gradle_run.returncode == 0, f"gradle helper test failed: {gradle_run.stderr}\n{gradle_run.stdout}")
    notes.append("gradle ArchMonitorBinary unit check passed")

    maven_classes = work / "maven-classes"
    maven_classes.mkdir()
    compile_maven = run(
        [
            javac,
            "-d",
            str(maven_classes),
            str(INTEGRATIONS / "maven" / "src" / "main" / "java" / "dev" / "archmonitor" / "maven" / "ArchMonitorCommand.java"),
            str(INTEGRATIONS / "maven" / "ArchMonitorCommandTest.java"),
        ],
        cwd=ROOT,
        env=os.environ.copy(),
    )
    expect(compile_maven.returncode == 0, f"maven helper compile failed: {compile_maven.stderr}")
    maven_test_env = os.environ.copy()
    maven_test_env["CLASSPATH"] = str(maven_classes)
    maven_run = run(["java", "ArchMonitorCommandTest"], cwd=maven_classes, env=maven_test_env)
    expect(maven_run.returncode == 0, f"maven helper test failed: {maven_run.stderr}\n{maven_run.stdout}")
    notes.append("maven ArchMonitorCommand unit check passed")

    pom = (INTEGRATIONS / "maven" / "pom.xml").read_text(encoding="utf-8")
    fixture = (INTEGRATIONS / "maven" / "fixture" / "pom.xml").read_text(encoding="utf-8")
    # Maven writes the plugin descriptor from these annotations when it builds.
    mojo = (
        INTEGRATIONS / "maven" / "src" / "main" / "java" / "dev" / "archmonitor" / "maven" / "CheckMojo.java"
    ).read_text(encoding="utf-8")
    expect("archmonitor-maven-plugin" in pom, "maven plugin artifact id")
    expect("<goal>check</goal>" in fixture, "fixture binds check goal")
    expect('@Mojo(name = "check", defaultPhase = LifecyclePhase.VERIFY' in mojo, "check is bound to verify")
    notes.append("maven sources bind check to verify")
    return notes


def main() -> int:
    results: list[str] = []
    with tempfile.TemporaryDirectory(prefix="archmonitor-wrappers-") as tmp:
        work = Path(tmp)
        bin_dir = work / "bin"
        bin_dir.mkdir()
        log_file = work / "argv.log"
        fake = write_fake(bin_dir, log_file)
        env = os.environ.copy()
        env["PATH"] = str(bin_dir) + os.pathsep + env.get("PATH", "")
        env["ARCHMONITOR_BIN"] = str(fake)
        env["ARCHMONITOR_FAKE_EXIT"] = "0"

        results.append(check_npm(env, log_file))
        results.append(check_shell(env, log_file))
        results.append(check_bazel_runner(env, log_file))
        results.append(check_cmake(env, log_file, work))
        results.append(check_gradle(env, log_file))
        results.append(check_cargo(env, log_file, work))
        results.extend(check_java_helpers(work))

    for line in results:
        print(line)
    print("wrapper_check PASS")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except AssertionError as err:
        print(f"wrapper_check FAIL: {err}", file=sys.stderr)
        raise SystemExit(1)
