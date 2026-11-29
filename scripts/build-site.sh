#!/bin/sh
# Builds the web site into target/site: the book at its root and the Rust API reference under api/.
set -eu
cd "$(dirname "$0")/.."

log=$(mktemp)
trap 'rm -f "$log"' EXIT
mdbook build >"$log" 2>&1 || { cat "$log"; exit 1; }
cat "$log"
# mdBook only reports a missing include or a bad link; make either fail the build.
if grep -qE '(ERROR|WARN)' "$log"; then
    echo "build-site: the book has errors" >&2
    exit 1
fi
if grep -rl '{{#include' target/book --include='*.html'; then
    echo "build-site: an include was not resolved" >&2
    exit 1
fi
# Every excerpt the book asks for must exist, or it would be silently empty.
grep -rhoE '\{\{#include [^}]+:[a-z_0-9]+\}\}' book/src | sort -u | while read -r _ target; do
    target=${target%\}\}}
    file=${target%:*}
    anchor=${target##*:}
    path=$(echo "$file" | sed 's#^\(\.\./\)*##')
    [ -f "$path" ] || path="book/src/$path"
    grep -qE "ANCHOR: $anchor\$" "$path" || { echo "build-site: no excerpt $anchor in $path" >&2; exit 1; }
done

cargo doc --workspace --no-deps --quiet
rm -rf target/site
mkdir -p target/site
cp -r target/book/. target/site/
cp -r target/doc target/site/api
echo "built target/site"
