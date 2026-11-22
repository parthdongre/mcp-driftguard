"""Record the source revision and SHA-256 of unsigned preview package files."""

import argparse
import hashlib
import json
from pathlib import Path
import platform
import subprocess


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("bundle", type=Path)
    args = parser.parse_args()
    output = args.bundle / "preview-manifest.json"
    artifacts = sorted(path for path in args.bundle.rglob("*")
                       if path.is_file() and not path.is_symlink() and path != output)
    if not artifacts:
        parser.error("No preview bundle files found.")
    files = {}
    for path in artifacts:
        with path.open("rb") as contents:
            digest = hashlib.file_digest(contents, "sha256").hexdigest()
        files[path.relative_to(args.bundle).as_posix()] = {
            "bytes": path.stat().st_size, "sha256": digest,
        }
    manifest = {
        "schema_version": 1,
        "source_commit": subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip(),
        "platform": platform.system(),
        "architecture": platform.machine(),
        "files": files,
    }
    output.write_text(json.dumps(manifest, indent=2) + "\n")


if __name__ == "__main__":
    main()
