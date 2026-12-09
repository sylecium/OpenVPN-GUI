#!/usr/bin/env python3
"""Rewrite latest.json so the updater downloads public release files.

tauri-action@v1 records GitHub API asset URLs. The desktop updater does not
send the header those URLs require, so installation fails. Public
/releases/download/ URLs serve the same signed files.
"""

import json
import os
import subprocess
import sys
import tempfile


def main() -> int:
    repo = os.environ["GITHUB_REPOSITORY"]
    tag = os.environ["GITHUB_REF_NAME"]
    # `releases/tags/<tag>` returns 404 for a draft, `gh release view` finds it.
    raw = subprocess.check_output(
        ["gh", "release", "view", tag, "--repo", repo, "--json", "assets"]
    )
    names_by_url: dict[str, str] = {}
    for asset in json.loads(raw)["assets"]:
        names_by_url[asset["apiUrl"]] = asset["name"]
        names_by_url[asset["url"]] = asset["name"]

    with tempfile.TemporaryDirectory() as tmp:
        subprocess.check_call(
            ["gh", "release", "download", tag, "--repo", repo, "--pattern", "latest.json", "--clobber", "--dir", tmp]
        )
        path = os.path.join(tmp, "latest.json")
        with open(path, encoding="utf-8") as handle:
            manifest = json.load(handle)

        changed = False
        for info in manifest["platforms"].values():
            name = names_by_url.get(info["url"])
            if not name or name == "latest.json":
                print(f"no package for updater url {info['url']}", file=sys.stderr)
                return 1
            public = f"https://github.com/{repo}/releases/download/{tag}/{name}"
            if info["url"] != public:
                info["url"] = public
                changed = True

        if not changed:
            print("updater manifest already uses public download URLs")
            return 0

        with open(path, "w", encoding="utf-8") as handle:
            json.dump(manifest, handle, indent=2)
            handle.write("\n")

        subprocess.check_call(
            ["gh", "release", "delete-asset", tag, "latest.json", "--repo", repo, "--yes"]
        )
        subprocess.check_call(["gh", "release", "upload", tag, path, "--repo", repo])
        print("updater manifest now points at public release downloads")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
