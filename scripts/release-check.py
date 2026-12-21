#!/usr/bin/env python3
"""Verify an exact Git commit before tagging, without starting a test database."""
import argparse
import json
from pathlib import Path
import subprocess
import sys

import preflight
import release_native

ROOT = Path(__file__).resolve().parents[1]
POLICY = "full-preflight-and-native-build-v1"


def git(*args):
    return subprocess.check_output(["git", "-C", str(ROOT), *args], text=True).strip()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--commit", default="HEAD")
    parser.add_argument("--require", action="store_true", help="Require a successful gate for this exact commit")
    parser.add_argument("--scope", action="append", choices=preflight.SCOPES,
                        help="Verify only the selected deployment scopes")
    parser.add_argument("--product", action="append", choices=release_native.PRODUCTS,
                        help="Build and retain only the selected release products")
    parser.add_argument("--binaries", choices=release_native.PRODUCTS,
                        help="With --require, print the checked artifact directory")
    args = parser.parse_args()
    if args.binaries and not args.require:
        parser.error("--binaries requires --require")
    products = sorted(set(args.product or []))
    commit = git("rev-parse", "--verify", args.commit + "^{commit}")
    common = Path(git("rev-parse", "--path-format=absolute", "--git-common-dir"))
    proof = common / "yoloforge-release-check.json"
    scopes = tuple(scope for scope in preflight.SCOPES if scope in (args.scope or preflight.SCOPES))
    if products and "native" not in scopes:
        parser.error("--product requires the native verification scope")
    if args.require:
        evidence = json.loads(proof.read_text()) if proof.is_file() else {}
        if (evidence.get("commit") != commit or evidence.get("policy") != POLICY
                or evidence.get("complete") is not True
                or not set(scopes).issubset(evidence.get("scopes", preflight.SCOPES))):
            raise SystemExit("Release gate has not passed for " + commit)
        if not set(products).issubset(evidence.get("products", [])):
            raise SystemExit("Release gate has not built the selected products")
        if not products and evidence.get("products"):
            raise SystemExit("Select the products verified by this release gate")
        artifacts = evidence.get("artifacts", {})
        directories = {product: release_native.verify(artifacts.get(product, {}), commit, product)
                       for product in products}
        if args.binaries:
            if args.binaries not in products:
                parser.error("--binaries must name a selected --product")
            print(directories[args.binaries])
            return
        print("Release gate verified:", commit)
        return
    proof.unlink(missing_ok=True)
    env = preflight.check_environment()
    env.pop("YOLOFORGE_RELEASE_PACKAGES", None)
    artifacts = {}

    def build_products(source, build_env):
        for product in products:
            artifacts[product] = release_native.build(source, common, commit, product, build_env)

    options = {"release_build": "native" in scopes}
    if products:
        env["YOLOFORGE_RELEASE_PACKAGES"] = " ".join(sorted({
            package for product in products for package in release_native.PRODUCTS[product]}))
        options = {"release_action": build_products}
    status = preflight.check_commit(commit, scopes, None, env, **options)
    if status:
        sys.exit(status)
    # A previous proof never authorizes a different commit.
    evidence = {"commit": commit, "policy": POLICY, "complete": True, "scopes": scopes}
    if products:
        evidence.update(products=products, artifacts=artifacts)
    proof.write_text(json.dumps(evidence, indent=2) + "\n")
    print("RELEASE GATE PASSED:", commit, flush=True)


if __name__ == "__main__":
    main()
