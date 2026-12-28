#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Joe Pearson
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.

"""Prepare the release of a package: version, changelog, commit and tag.

Nothing is pushed or published; `cargo publish` only runs dry.
"""

import argparse
import re
import subprocess
import sys
from datetime import date
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
COMPARE_URL = "https://github.com/AeronauticalMaps/libefb/compare"

CHANGELOGS = {
    "aixm": "aixm/CHANGELOG.md",
    "arinc424": "arinc424/CHANGELOG.md",
    "efb": "CHANGELOG.md",
}

# The crates released as one with each package, under the same version.
CRATES = {
    "aixm": ["aixm"],
    "arinc424": ["arinc424-derive", "arinc424"],
    "efb": ["efb"],
}


def run(*command):
    subprocess.run(command, cwd=ROOT, check=True)


def git_output(*args):
    result = subprocess.run(
        ["git", *args], cwd=ROOT, check=True, stdout=subprocess.PIPE, text=True
    )
    return result.stdout.strip()


def version_number(value):
    if not re.fullmatch(r"\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?", value):
        raise argparse.ArgumentTypeError(f"{value!r} is not a version like 0.2.0")
    return value


def tag_name(package, version):
    return f"v{version}" if package == "efb" else f"{package}-v{version}"


def set_package_version(manifest, version):
    # The first version at the start of a line is the one in [package].
    return re.sub(
        r'^version = ".*"', f'version = "{version}"', manifest, count=1, flags=re.M
    )


def set_dependency_version(manifest, package, version):
    return re.sub(
        rf'^({re.escape(package)} = \{{.*\bversion = ")[^"]*',
        rf"\g<1>{version}",
        manifest,
        flags=re.M,
    )


def release_changelog(changelog, package, version):
    previous = re.search(r"^## \[(\d[^\]]*)\]", changelog, flags=re.M)[1]
    tags = f"{tag_name(package, previous)}...{tag_name(package, version)}"
    link = f"[{version}]: {COMPARE_URL}/{tags}\n"

    changelog = changelog.replace(
        "## [unreleased]", f"## [{version}] - {date.today().isoformat()}", 1
    )
    changelog = re.sub(r"^\[unreleased\]: .*\n", "", changelog, flags=re.M)
    return re.sub(
        rf"^(?=\[{re.escape(previous)}\]: )", link, changelog, count=1, flags=re.M
    )


def release(package, version):
    tag = tag_name(package, version)
    crates = CRATES[package]
    manifests = {
        crate: ROOT / crate / "Cargo.toml"
        for released in CRATES.values()
        for crate in released
    }
    changelog = ROOT / CHANGELOGS[package]
    files = [*manifests.values(), ROOT / "Cargo.lock", changelog]
    publish_args = [arg for crate in crates for arg in ("-p", crate)]

    if git_output("tag", "--list", tag):
        sys.exit(f"error: tag {tag} already exists")
    if dirty := git_output("status", "--porcelain", "--", *files):
        sys.exit(f"error: commit or restore these files first:\n{dirty}")
    if "## [unreleased]" not in changelog.read_text():
        sys.exit(f"error: {CHANGELOGS[package]} has no [unreleased] section")

    for name, path in manifests.items():
        manifest = path.read_text()
        if name in crates:
            manifest = set_package_version(manifest, version)
        for crate in crates:
            manifest = set_dependency_version(manifest, crate, version)
        path.write_text(manifest)
    run("cargo", "update", "--workspace", "--offline")

    changelog.write_text(release_changelog(changelog.read_text(), package, version))

    message = f"Release `{package}` {version}"
    run("git", "commit", "--signoff", "-m", message, "--", *files)

    try:
        run("cargo", "publish", "--dry-run", *publish_args)
    except subprocess.CalledProcessError:
        sys.exit(
            f"error: dry-run failed, {tag} is not tagged; "
            "undo the commit with: git reset --keep HEAD~1"
        )

    run("git", "tag", tag)
    print(f"Tagged {tag}. Push the commit and the tag, then run:")
    print(f"  cargo publish {' '.join(publish_args)}")


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("package", choices=CHANGELOGS, help="package to release")
    parser.add_argument(
        "version", type=version_number, help="version to release, e.g. 0.2.0"
    )
    args = parser.parse_args()

    try:
        release(args.package, args.version)
    except subprocess.CalledProcessError as error:
        sys.exit(f"error: {error}")


if __name__ == "__main__":
    main()
