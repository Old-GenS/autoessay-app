"""The OpenRouter key, stored the way agent-hive does it.

One private file, ~/.config/autoessay/env, holds OPENROUTER_API_KEY=... The
command line and the app window both use it. Lookup order: the environment,
the saved file, then a .env file in the project folder.
"""

import os
import re
from pathlib import Path

ENV_NAME = "OPENROUTER_API_KEY"
DOTENV = Path(__file__).resolve().parents[2] / ".env"
LINE = re.compile(rf"\s*(?:export\s+)?{ENV_NAME}\s*=(.*)")


def keys_file() -> Path:
    config = os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config"
    return Path(config) / "autoessay" / "env"


def _read(file: Path) -> str:
    if file.is_file():
        for line in file.read_text(encoding="utf-8-sig").splitlines():
            if match := LINE.match(line):
                return match[1].strip().strip("\"'“”‘’")
    return ""


def find_key() -> tuple[str, str] | None:
    """Return (key, where it came from), or None when there is no key."""
    if key := os.environ.get(ENV_NAME, "").strip():
        return key, f"the {ENV_NAME} environment variable"
    for file in (keys_file(), DOTENV):
        if key := _read(file):
            return key, str(file)
    return None


def save_key(key: str) -> Path:
    """Save the key, keeping any other lines. Only this user can read the file."""
    if not re.fullmatch(r"[A-Za-z0-9_-]{1,400}", key):
        raise ValueError("That doesn't look like a key: it has spaces or odd characters in it.")
    file = keys_file()
    file.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
    lines = file.read_text(encoding="utf-8").splitlines() if file.exists() else []
    lines = [line for line in lines if not LINE.match(line)] + [f"{ENV_NAME}={key}"]
    temp = file.with_name(f".env.tmp-{os.getpid()}")
    with os.fdopen(os.open(temp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600), "w") as out:
        out.write("\n".join(lines) + "\n")
    temp.replace(file)
    return file
