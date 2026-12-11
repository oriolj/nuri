#!/usr/bin/env bash
# nuri: write a copy of a niri config without spawn-at-startup lines, for `make nested` (a nested
# compositor would otherwise start a second noctalia, polkit agent...). Included files get stripped
# copies too, and the include lines point at them; one level deep, deeper includes are refused.
#
#   scripts/nested-config.sh <config.kdl> <output dir>   -> prints the path of the copy to run
set -euo pipefail

src=$1
out=$2
mkdir -p "$out"

strip() { grep -v -E '^[[:space:]]*spawn(-sh)?-at-startup' "$1" || true; }

# The path in an include line: ~ expanded, relative to the including file's directory.
include_path() {
    local p=${1#*\"}
    p=${p%%\"*}
    p=${p/#\~/$HOME}
    [[ $p = /* ]] || p="$(dirname "$src")/$p"
    printf '%s\n' "$p"
}

n=0
while IFS= read -r line; do
    if [[ $line =~ ^[[:space:]]*include[[:space:]] ]]; then
        inc=$(include_path "$line")
        if grep -qE '^[[:space:]]*include[[:space:]]' "$inc"; then
            echo "nested-config: $inc has its own include lines; only one level is supported" >&2
            exit 1
        fi
        n=$((n + 1))
        strip "$inc" > "$out/include-$n.kdl"
        printf 'include "%s"\n' "$out/include-$n.kdl"
    else
        printf '%s\n' "$line"
    fi
done < <(strip "$src") > "$out/config.kdl"

printf '%s\n' "$out/config.kdl"
