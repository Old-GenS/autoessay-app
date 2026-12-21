import argparse
import getpass
import re
import sys
from datetime import datetime
from pathlib import Path

from .key import find_key, save_key
from .openrouter import OpenRouter, OpenRouterError
from .write import write_essay

WRITER = "deepseek/deepseek-v4.1-flash"
EDITOR = "xiaomi/mimo-v2.6-pro"


def check() -> int:
    """Prove the connection works, one step at a time."""
    found = find_key()
    if not found:
        print("1. Key: NOT FOUND. Run: autoessay keys add")
        return 1
    key, source = found
    print(f"1. Key: found in {source}")

    client = OpenRouter(key)
    try:
        info = client.key_info()
        left = info.get("limit_remaining")
        print(f"2. Key accepted by OpenRouter ({'no key limit' if left is None else f'${left:.2f} left on this key'})")
        for step, (job, model) in enumerate([("Writer", WRITER), ("Editor", EDITOR)], start=3):
            answer = client.ask(model, "In one short sentence, say why city trees matter.")
            cost = "" if answer.cost is None else f" (${answer.cost:.6f})"
            print(f"{step}. {job} {answer.model} answered{cost}: {answer.text.strip()}")
    except OpenRouterError as error:
        print(f"FAILED: {error}")
        return 1
    print("Everything works.")
    return 0


def add_key() -> int:
    """Same as `hive keys add`: paste, test with OpenRouter, save if it works."""
    prompt = "Paste the OpenRouter API key (it stays hidden), then press Return: "
    key = (getpass.getpass(prompt) if sys.stdin.isatty() else sys.stdin.read()).strip()
    if not key:
        print("No key given.")
        return 1
    try:
        OpenRouter(key).key_info()
        print(f"The key works. Saved it to {save_key(key)}")
    except (OpenRouterError, ValueError) as error:
        print(f"{error}\nNothing was saved.")
        return 1
    return check()


def write(topic: str, words: int) -> int:
    found = find_key()
    if not found:
        print("No key yet. Run: autoessay keys add")
        return 1
    name = re.sub(r"[^a-z0-9]+", "-", topic.lower()).strip("-")[:50]
    folder = Path("essays") / f"{datetime.now():%Y-%m-%d-%H%M%S}-{name}"
    client = OpenRouter(found[0])
    try:
        essay, reviews = write_essay(client, WRITER, EDITOR, topic, words, folder)
    except OpenRouterError as error:
        print(f"FAILED: {error}\nAnything finished so far is in {folder} (${client.spent:.4f} spent)")
        return 1
    print(f"Done: {essay} ({sum(r.words for r in reviews)} words, ${client.spent:.4f})")
    claims = sum(len(r.unsupported) for r in reviews)
    weak = sum(bool(r.problems) for r in reviews)
    if weak:
        print(f"{weak} of {len(reviews)} sections still have problems, {claims} unsupported claims.")
    print(f"Review: {folder / 'review.md'}")
    return 0


def main() -> None:
    parser = argparse.ArgumentParser(prog="autoessay")
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("check", help="make real calls to prove OpenRouter works")
    keys = commands.add_parser("keys", help="manage your OpenRouter key")
    keys.add_subparsers(dest="action", required=True).add_parser("add", help="paste, test and save")
    essay = commands.add_parser("write", help="write an essay on a topic")
    essay.add_argument("topic")
    essay.add_argument("--words", type=int, default=1000)
    args = parser.parse_args()
    if args.command == "write":
        sys.exit(write(args.topic, args.words))
    sys.exit(add_key() if args.command == "keys" else check())
