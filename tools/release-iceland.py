#!/usr/bin/env python3
"""Build the Iceland recovery as a numbered release: R2, R3, R4, ...

The build itself is `tools/build-iceland-17.0.2.300.py`; this hands it the
names a release carries instead of the plain base version it names itself with:
the base version recorded for the branch's upstream, and the patch suffix the
release is counted with. The base version moves only when the branch takes in a
new upstream release; the suffix goes up by one with every published build.
"""

import argparse
import importlib.util
import os
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
BUILD = ROOT / "tools/build-iceland-17.0.2.300.py"
SOURCES = ROOT / "tools/iceland-17.0.2.300-sources.json"
TARGET = "aarch64-linux-android"


def next_suffix(tags):
    """The suffix after the highest R among `tags`, which are release tags such
    as `v0.6.1_iceland-R2`. None published yet means R2: R1 was the hand-made
    image this branch started from."""
    highest = 1
    for tag in tags:
        match = re.search(r"_iceland-R([0-9]+)$", tag.strip())
        if match:
            highest = max(highest, int(match.group(1)))
    return f"R{highest + 1}"


def names(base, suffix):
    """What the build calls itself, and the file it is written to.

    The build version is a semver pre-release, so that the update checker
    orders it after the release before it and before the next upstream one:
    `0.6.1-iceland.2` between `0.6.1-iceland.1` and `0.6.2-iceland.1`.
    """
    match = re.fullmatch(r"[Rr]([1-9][0-9]*)", suffix.strip())
    if match is None:
        raise ValueError(f"suffix {suffix!r} is not R followed by a build number, such as R2")
    build = f"{base}-iceland.{match.group(1)}"
    display = f"{base}_iceland-{suffix.strip().upper()}"
    return build, display, f"skyward-v{display}-OP6547L1-OPD2513_17.0.2.300-CN01.img"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--stock", required=True, type=Path)
    parser.add_argument("--ndk", default=os.environ.get("ANDROID_NDK_ROOT"), type=Path)
    parser.add_argument("--out", default=ROOT / "out/iceland-17.0.2.300", type=Path)
    parser.add_argument("--suffix", default="", help="the patch suffix, such as R2; left out, the next one after the tags")
    parser.add_argument("--tags", default="", help="release tags to count from, one per line; left out, this checkout's own")
    args = parser.parse_args()

    if args.ndk is None:
        parser.error("set --ndk or ANDROID_NDK_ROOT")
    base = json.loads(SOURCES.read_text(encoding="utf-8"))["upstream"]["version"].lstrip("v")
    tags = args.tags.splitlines()
    if not tags:
        listed = subprocess.run(["git", "tag", "-l"], cwd=ROOT, capture_output=True, text=True, check=True)
        tags = listed.stdout.splitlines()
    suffix = args.suffix or next_suffix(tags)
    try:
        build_version, display_version, image = names(base, suffix)
    except ValueError as error:
        parser.error(str(error))

    spec = importlib.util.spec_from_file_location("iceland_build", BUILD)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    # The build script names itself from these three, which a release sets here.
    module.BUILD_VERSION = build_version
    module.DISPLAY_VERSION = display_version
    module.IMAGE = image

    output = args.out.resolve()
    output.mkdir(parents=True, exist_ok=True)
    with (output / "build.log").open("w", encoding="utf-8") as log:
        try:
            module.build(args.stock.resolve(), args.ndk.resolve(), output, log)
        except (OSError, ValueError, subprocess.CalledProcessError) as error:
            message = f"Build failed: {error}"
            print(message, file=sys.stderr)
            log.write(message + "\n")
            return 1
        print(f"Release {suffix}: Skyward {build_version} as {display_version}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
