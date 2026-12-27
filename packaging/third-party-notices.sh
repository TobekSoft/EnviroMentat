#!/usr/bin/env bash
# Prints the licences of the code built into the two programs: which crates, under what, and
# each licence text once, with the crates it came with. Read from Cargo's own copies of the
# crates, so run it after a build. (The page's npm packages are development tools: none of
# their code is shipped.) A few crates come without their licence text: theirs is in
# licenses/crates/<name>.txt. One with neither stops this, and so the package.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

registry=("${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/)
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# One line per crate: "name vVERSION|licence". Ours are left out: they are under LICENSE.
cargo tree --offline --locked -p enviromentat-gui -p enviromentat-cli -e normal \
    --target x86_64-unknown-linux-gnu --prefix none -f '{p}|{l}' |
    sed 's/ (\*)$//' | grep -v '^enviromentat-' | grep '|' | sort -u >"$work/crates"

echo "EnviroMentat is built with the Rust crates below, each under its own licence. The source"
echo "of each is at https://crates.io/crates/<name>/<version>. The Rust standard library is also"
echo "built in, under MIT or Apache-2.0 (https://github.com/rust-lang/rust)."
echo
while IFS='|' read -r crate licence; do
    read -r name version _ <<<"$crate"
    version="${version#v}"
    echo "  $name $version: $licence"
    found=0
    for base in "${registry[@]}"; do
        folder="$base$name-$version"
        [[ -d "$folder" ]] || continue
        while IFS= read -r -d '' text; do
            found=1
            sum="$(sha256sum <"$text" | cut -d' ' -f1)"
            [[ -f "$work/$sum.text" ]] || cp "$text" "$work/$sum.text"
            echo "$name $version" >>"$work/$sum.crates"
        done < <(
            find "$folder" -maxdepth 1 -type f \
                \( -iname 'licen[cs]e*' -o -iname 'copying*' -o -iname 'unlicense*' -o -iname 'notice*' \) \
                -print0 | sort -z
            find licenses/crates -name "$name.txt" -print0
        )
    done
    if [[ $found == 0 ]]; then
        echo "No licence text for $name $version ($licence): add licenses/crates/$name.txt" >&2
        exit 1
    fi
done <"$work/crates"

for crates in "$work"/*.crates; do
    echo
    echo "------------------------------------------------------------------------------"
    sort -u "$crates" | paste -sd, | sed 's/,/, /g' | fold -s -w 78
    echo
    cat "${crates%.crates}.text"
done
