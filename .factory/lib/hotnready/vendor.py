"""Copies the factory into a project, so it is versioned and shared with that project."""

import shutil
from pathlib import Path

FOLDER = ".factory"

LAUNCHER = '''#!/usr/bin/env python3
"""Runs the copy of hotnready committed with this repository."""

import sys
from pathlib import Path

if sys.version_info < (3, 11):
    sys.exit("hotnready needs Python 3.11 or newer; this is " + sys.version.split()[0])
sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent / "lib"))

from hotnready.cli import main  # noqa: E402

sys.exit(main())
'''


def vendor(repo: Path) -> Path:
    """Add or update the copy in repo. Returns the launcher's path."""
    source = Path(__file__).resolve().parent
    launcher = repo / FOLDER / "hotnready"
    package = repo / FOLDER / "lib" / "hotnready"
    if package.resolve() == source:
        raise ValueError("this is already the copy in that repository; "
                         "run vendor from the original to update it")
    if (repo / FOLDER).exists() and not launcher.is_file():
        raise ValueError(f"{repo / FOLDER} exists and isn't a copy of the factory")
    if package.exists():
        shutil.rmtree(package)
    package.mkdir(parents=True)
    for file in source.glob("*.py"):
        shutil.copyfile(file, package / file.name)
    launcher.write_text(LAUNCHER)
    launcher.chmod(0o755)
    return launcher
