#!/bin/sh
# Prints whose crates are in the app and in the command-line tool, and every licence text that they bring, each text once.
# Fails on a crate whose licence text is neither in its package nor known here, so that nobody is left out.
# Usage: scripts/crate-licenses.sh [target], such as aarch64-apple-darwin; without it, for this computer.
set -eu
cd "$(dirname "$0")/.."

host=$(rustc -vV | sed -n 's/^host: //p')
target=${1:-$host}
rule='--------------------------------------------------------------------------------'

# name version|licence
crates=$(cargo tree --locked -p takeapull-gui -p takeapull-cli -e normal --target "$target" --prefix none -f '{p}|{l}' \
    | grep -v -e '^takeapull-' -e '^$' | sed 's/ (\*)$//; s/ (proc-macro)//; s/ v/ /' | sort -u)
# macros run on this computer, so their crates are those of the host
folders=$(cargo metadata --locked --format-version 1 --filter-platform "$target" --filter-platform "$host" \
    | tr ',' '\n' | sed -n 's|.*"manifest_path":"\(.*\)/Cargo.toml".*|\1|p')

cat <<END
The Rust packages in Take a Pull

Each is at https://crates.io/crates/<name>, with its source. Where a licence says "or", you may choose. Slint and its parts
(slint, i-slint-*) are used here under the GPL. The app also contains the standard library of Rust, by the Rust Project
Contributors, https://github.com/rust-lang/rust, MIT OR Apache-2.0.

$(echo "$crates" | sed 's/|/: /')

END

# A crate may leave out a text that has nobody's name in it. The same text from elsewhere will do.
known() {
    case $1 in
    (Apache-2.0) echo "$PWD/LICENSE-APACHE" ;;
    # clipboard-win on Windows, whose author has put it into this one
    (BSL-1.0) echo "$folders" | sed -n 's|^\(.*/error-code-[^/]*\)$|\1/LICENSE|p' ;;
    esac
}

# checksum, file and crate of every licence text, so that equal texts are neighbours
texts=$(echo "$crates" | while IFS='|' read -r crate license; do
    folder=$(echo "$folders" | grep "/$(echo "$crate" | tr ' ' '-')\$") || {
        echo "no source of $crate" >&2
        exit 1
    }
    files=$(find "$folder" "$folder/LICENSES" -maxdepth 1 -type f \( -iname 'licen[cs]e*' -o -iname 'copying*' \
        -o -iname 'copyright*' -o -iname 'notice*' -o -iname 'unlicense*' -o -iname 'gpl-*' \) \
        ! -name 'LicenseRef-Slint-*' 2>/dev/null | sort) || true
    case $license in
    (*MIT*) ;;
    (*) files=${files:-$(known "$license")} ;;
    esac
    if [ -n "$files" ]; then
        echo "$files" | while read -r file; do
            echo "$(cksum <"$file" | tr ' ' '-')|$file|$crate"
        done
    else
        case $license in
        (*MIT*) echo "none|$folder|$crate" ;;
        (*) echo "$crate brings no text of its licence: $license" >&2 && exit 1 ;;
        esac
    fi
done)

echo "$texts" | grep -v '^none' | sort -u | awk -F '|' -v rule="$rule" '
    function text() {
        if (file == "") return
        print rule "\n" names "\n" rule "\n"
        while ((getline line <file) > 0) { sub(/\r$/, "", line); print line }
        close(file)
        print ""
    }
    $1 != sum { text(); sum = $1; file = $2; names = $3; next }
    !index(names ",", $3 ",") { names = names ", " $3 }
    END { text() }'

echo "$rule"
echo "These packages may be used under the MIT licence and bring no copy of it. Their authors, as named in them:"
echo
echo "$texts" | grep '^none' | while IFS='|' read -r _ folder crate; do
    # a list over one or several lines, without the addresses
    authors=$(tr '\n' ' ' <"$folder/Cargo.toml" | sed -n 's/.*[^a-z]authors = \[ *\([^]]*\)\].*/\1/p' \
        | sed 's/ *<[^>]*>//g; s/, *$//; s/"//g; s/  */ /g')
    echo "$crate: ${authors:-the contributors of ${crate% *}}"
done
echo "$rule"
echo
sed '/^Copyright/,/^$/d' LICENSE-MIT
