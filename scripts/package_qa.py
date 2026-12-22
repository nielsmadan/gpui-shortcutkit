from __future__ import annotations

import os
import subprocess
import tarfile
import tomllib
from pathlib import Path

REPO = Path(__file__).resolve().parents[1]
CRATES = ("shortcutkit-core", "gpui-shortcutkit")


def check_archive(archive: Path, name: str, version: str) -> None:
    prefix = f"{name}-{version}/"
    with tarfile.open(archive) as package:
        names = set(package.getnames())
        for required in ("Cargo.toml", "Cargo.toml.orig", "README.md", "LICENSE", "src/lib.rs"):
            assert prefix + required in names, f"{name}: {required} missing from the package"
        license_member = package.extractfile(prefix + "LICENSE")
        manifest_member = package.extractfile(prefix + "Cargo.toml")
        assert license_member is not None and manifest_member is not None
        assert license_member.read() == (REPO / "LICENSE").read_bytes(), f"{name}: LICENSE differs"
        manifest = tomllib.loads(manifest_member.read().decode())
    leaked = [n for n in names if "/.cache/" in n or "/target/" in n or n.endswith(".DS_Store")]
    assert not leaked, f"{name}: unexpected files packaged: {leaked}"
    if name == "gpui-shortcutkit":
        core = manifest["dependencies"]["shortcutkit-core"]
        assert core == {"version": version} or (core.get("version") == version and "path" not in core), (
            f"gpui-shortcutkit must depend on the released shortcutkit-core {version}, got {core}"
        )
    print(f"{archive.name}: ok")


def main() -> None:
    version = tomllib.loads((REPO / "Cargo.toml").read_text())["workspace"]["package"]["version"]
    target = REPO / ".cache" / "package-qa-target"
    subprocess.run(
        ["cargo", "package", *(f"--package={name}" for name in CRATES), "--allow-dirty", "--locked", "--target-dir", str(target)],
        cwd=REPO,
        env=os.environ,
        check=True,
        timeout=1800,
    )
    for name in CRATES:
        check_archive(target / "package" / f"{name}-{version}.crate", name, version)


if __name__ == "__main__":
    main()
