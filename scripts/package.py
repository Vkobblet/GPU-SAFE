"""Package an already-built executable and compute checksums for every asset."""

import argparse
import hashlib
from pathlib import Path
import shutil
import tarfile
import tomllib
import zipfile


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("platform", choices=["windows-x64", "linux-x64"])
    parser.add_argument("binary", type=Path)
    parser.add_argument("notices", type=Path)
    parser.add_argument("out", type=Path)
    args = parser.parse_args()
    root = Path(__file__).resolve().parent.parent
    version = tomllib.loads((root / "Cargo.toml").read_text())["package"]["version"]
    label = f"SafeGPU-Desk-{version}-{args.platform}"
    documentation = (
        "README.md",
        "LICENSE",
        "CHANGELOG.md",
        "DEVELOPMENT_STATE.md",
        "docs/ARCHITECTURE.md",
        ".github/workflows/ci.yml",
    )
    files = [(name, root / name) for name in documentation]
    files.append(("THIRD-PARTY-NOTICES.html", args.notices))
    # The epaint font assets have licenses distinct from the wrapper crate.
    files.extend((f"font-licenses/{path.name}", path)
                 for path in sorted((root / "docs" / "font-licenses").glob("*.txt")))
    if not args.notices.is_file() or args.notices.stat().st_size == 0:
        parser.error("third-party notices are required")
    args.out.mkdir(parents=True, exist_ok=True)
    windows = args.platform == "windows-x64"
    if windows:
        executable = args.out / f"{label}.exe"
        archive = args.out / f"{label}.zip"
        shutil.copyfile(args.binary, executable)
        with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as package:
            package.write(executable, f"{label}/SafeGPU-Desk.exe")
            for name, path in files:
                package.write(path, f"{label}/{name}")
        assets = [executable, archive]
    else:
        archive = args.out / f"{label}.tar.gz"
        with tarfile.open(archive, "w:gz") as package:
            package.add(args.binary, arcname=f"{label}/safegpu-desk")
            for name, path in files:
                package.add(path, arcname=f"{label}/{name}")
        assets = [archive]

    checksums = []
    for asset in assets:
        with asset.open("rb") as stream:
            digest = hashlib.file_digest(stream, "sha256").hexdigest()
        checksums.append(f"{digest}  {asset.name}\n")
    (args.out / f"{label}.sha256").write_text("".join(checksums), encoding="utf-8", newline="\n")


if __name__ == "__main__":
    main()
