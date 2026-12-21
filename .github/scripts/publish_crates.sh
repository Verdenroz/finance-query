#!/bin/bash
# Publish the workspace's library crates to crates.io in dependency order.
#
# A version already on the index is skipped, so the script can be re-run after
# an interruption and can follow a publish done by hand. crates.io allows five
# new crates at once and one more every ten minutes; a rate-limited publish
# waits for the time the registry names and tries again.
#
# CI publishes with trusted publishing, which cannot create a crate. A crate new
# to crates.io gets its first publish here, by hand, before the tag: export a
# short-lived token scoped to publish-new on finance-query-* as
# CARGO_REGISTRY_TOKEN, run `make publish-crates`, then add the GitHub trusted
# publisher (publish.yml, environment release), require trusted publishing for
# the crate and revoke the token.
#
# Usage: publish_crates.sh [--dry-run] [--except NAME]... [NAME]...
#   NAME           publish only these crates (default: every publishable one)
#   --except NAME  leave this crate out
#   --dry-run      print the plan and package the pending crates, upload nothing

set -euo pipefail

dry_run=false
only=()
except=()
while [ $# -gt 0 ]; do
    case "$1" in
        --dry-run) dry_run=true ;;
        --except) except+=("$2"); shift ;;
        -h|--help) sed -n '2,19p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        -*) echo "unknown option: $1" >&2; exit 2 ;;
        *) only+=("$1") ;;
    esac
    shift
done

# Prints "name version" per publishable workspace crate, dependencies first.
# Dev-dependencies are ignored: cargo strips the path-only ones on publish, and
# they point back at the facade.
ordered_crates() {
    cargo metadata --no-deps --format-version 1 | python3 -c '
import json, sys

packages = {
    p["name"]: p
    for p in json.load(sys.stdin)["packages"]
    if p["publish"] is None or p["publish"]
}
done, order = set(), []

def visit(name):
    if name in done:
        return
    done.add(name)
    for dep in packages[name]["dependencies"]:
        if dep["name"] in packages and dep["kind"] != "dev":
            visit(dep["name"])
    order.append(name)

for name in sorted(packages):
    visit(name)
for name in order:
    print(name, packages[name]["version"])
'
}

index_path() {
    local name=$1
    case ${#name} in
        1) echo "1/$name" ;;
        2) echo "2/$name" ;;
        3) echo "3/${name:0:1}/$name" ;;
        *) echo "${name:0:2}/${name:2:2}/$name" ;;
    esac
}

# Not grep -q: it exits on the first match, and under pipefail curl's broken pipe
# then reads as "not published".
is_published() {
    local name=$1 version=$2
    curl --fail --silent --show-error --location \
        "https://index.crates.io/$(index_path "$name")" 2>/dev/null \
        | grep -F "\"vers\":\"$version\"" >/dev/null
}

selected() {
    local name=$1 item
    for item in "${except[@]}"; do
        [ "$item" = "$name" ] && return 1
    done
    [ ${#only[@]} -eq 0 ] && return 0
    for item in "${only[@]}"; do
        [ "$item" = "$name" ] && return 0
    done
    return 1
}

# Sleeps until the time in a crates.io rate-limit message, ten minutes when the
# message carries none.
wait_for_rate_limit() {
    local log=$1 until now wait=600
    until=$(sed -n 's/.*try again after \(.*GMT\).*/\1/p' "$log" | head -1)
    if [ -n "$until" ] && until=$(date -d "$until" +%s 2>/dev/null); then
        now=$(date +%s)
        wait=$((until - now + 5))
        [ "$wait" -lt 5 ] && wait=5
    fi
    echo "rate limited; waiting ${wait}s"
    sleep "$wait"
}

# cargo stops waiting for the index after a minute, and the next crate pins this
# version with `=`, so its verify build fails until the version is visible.
wait_until_indexed() {
    local name=$1 version=$2 tries=60
    until is_published "$name" "$version"; do
        tries=$((tries - 1))
        if [ "$tries" -eq 0 ]; then
            echo "$name $version is not on the index after 10 minutes" >&2
            return 1
        fi
        sleep 10
    done
}

publish_one() {
    local name=$1 version=$2 log status
    log=$(mktemp)
    while true; do
        status=0
        cargo publish -p "$name" 2>&1 | tee "$log" || status=$?
        if [ "$status" -eq 0 ] || grep -qE 'already (exists|uploaded)' "$log"; then
            break
        fi
        if grep -qiE 'status 429|try again after' "$log"; then
            wait_for_rate_limit "$log"
            continue
        fi
        rm -f "$log"
        return "$status"
    done
    rm -f "$log"
    wait_until_indexed "$name" "$version"
}

pending=()
while read -r name version; do
    selected "$name" || continue
    if is_published "$name" "$version"; then
        echo "skip     $name $version (already on crates.io)"
    else
        echo "publish  $name $version"
        pending+=("$name $version")
    fi
done < <(ordered_crates)

if [ ${#pending[@]} -eq 0 ]; then
    echo "nothing to publish"
    exit 0
fi

if $dry_run; then
    args=()
    for crate in "${pending[@]}"; do
        args+=(-p "${crate% *}")
    done
    cargo publish --dry-run --no-verify "${args[@]}"
    exit 0
fi

for crate in "${pending[@]}"; do
    publish_one "${crate% *}" "${crate#* }"
done
