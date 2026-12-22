import re
import sys
from pathlib import Path

if len(sys.argv) != 2 or re.fullmatch(r"(0|[1-9][0-9]*)(\.(0|[1-9][0-9]*)){2}", sys.argv[1]) is None:
    raise SystemExit("usage: prepare_release.py MAJOR.MINOR.PATCH")
version = sys.argv[1]
path = Path("Cargo.toml")
content = path.read_text()
replacements = (
    (r'(^\[workspace\.package\]\n(?:[^\[\n].*\n)*?)version = "[^"]+"$', rf'\g<1>version = "{version}"'),
    (r'^(shortcutkit-core = \{[^}\n]*version = )"[^"]+"', rf'\g<1>"{version}"'),
)
for pattern, replacement in replacements:
    content, count = re.subn(pattern, replacement, content, flags=re.MULTILINE)
    if count != 1:
        raise SystemExit(f"Expected one match for {pattern!r} in {path}.")
path.write_text(content)
