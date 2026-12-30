#!/usr/bin/env bash
# Follows docs/building.md on a fresh Linux as a rider would: takes the commands of one section out of the page, runs them
# one after the other, and asks both programs for their version at the end. .github/workflows/guide.yml calls it.
#
#   docker run --rm --volume "$PWD:/takeapull:ro" fedora bash /takeapull/scripts/follow-guide.sh Fedora
#   scripts/follow-guide.sh Fedora --show      only prints the commands
#
# The page is the only place where the commands are. What a container cannot do as the page says is done like this, and
# the output names it each time:
# - Git takes the last commit of this checkout for the repository on GitHub. The command with the address stays as it is.
#   The checkout needs its whole history: cargo does not take a shallow one.
# - The installer of Rust gets "-y" where the rider presses Enter, because it wants a terminal for that.
# - The app says its version instead of opening a window.
# - "systemctl" is left out: no services run in a container.
# - Before the first command come the things that an installed system has and an image has not: sudo, a user who may use
#   it, and lists of packages.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
page=$root/docs/building.md
address=https://github.com/takeapull/takeapull
section=${1:-}
[[ $section && ${2:---show} == --show ]] || { echo "usage: $0 Ubuntu|Debian|Fedora|Arch [--show]" >&2; exit 2; }

# Reads the section about $1 into `found`, each command on one line, and into `says`, the text between them. Bash alone does
# it: a small image may not even have grep.
read_section() {
    local line inside='' code='' command=''
    found=() says=''
    while IFS= read -r line; do
        if [[ $code && $line == '```' ]]; then
            code=''
        elif [[ $code && $line == *\\ ]]; then
            command+=${line%\\}
        elif [[ $code ]]; then
            # the lines of one command are indented after the first
            [[ $command ]] && line=${line#"${line%%[! ]*}"}
            found+=("$command$line")
            command=''
        elif [[ $line == '## '* ]]; then
            [[ $line == *"$1"* ]] && inside=1 || inside=''
        elif [[ $inside && $line == '```sh' ]]; then
            code=1
        elif [[ $inside ]]; then
            says+=$line
        fi
    done <"$page"
}

read_section "$section"
commands=(${found[@]+"${found[@]}"})
# A section may end with: go on with the line that begins with `this` in the section for That.
# shellcheck disable=SC2016 # the backquotes are those of the page
go_on='go on with the line that begins with `([^`]+)` in the section for ([A-Za-z]+)'
if [[ $says =~ $go_on ]]; then
    from=${BASH_REMATCH[1]}
    read_section "${BASH_REMATCH[2]}"
    goes=''
    for command in "${found[@]}"; do
        [[ $command == "$from"* ]] && goes=1
        [[ $goes ]] && commands+=("$command")
    done
fi
if [[ ${commands[*]} != *"cargo install "*"$address "* ]]; then
    echo "The section \"$section\" of $page does not build the app from $address." >&2
    exit 1
fi
if [[ ${2:-} ]]; then
    printf '%s\n' "${commands[@]}"
    exit
fi

if [[ ! -e /.dockerenv && ! -e /run/.containerenv ]]; then
    echo "This installs packages, and a user who needs no password. Run it in a container: see the top of $0." >&2
    exit 1
fi

if [[ $(id -u) == 0 ]]; then
    echo "::group::What an installed system has"
    if command -v apt-get >/dev/null; then
        # nobody is there to say where on earth this container is
        echo 'debconf debconf/frontend select Noninteractive' | debconf-set-selections
        apt-get update
        apt-get install -y sudo
    elif command -v dnf >/dev/null; then
        dnf install -y sudo
    else
        pacman -Syu --noconfirm --needed sudo
    fi
    useradd --create-home rider
    echo 'rider ALL=(ALL) NOPASSWD: ALL' >/etc/sudoers.d/rider
    cp -R "$root/.git" /home/rider/source.git
    chown -R rider /home/rider/source.git
    cat >/home/rider/.gitconfig <<END
[url "file:///home/rider/source.git"]
	insteadOf = $address
END
    chown rider /home/rider/.gitconfig
    cd /home/rider
    echo "::endgroup::"
    exec sudo -u rider -H bash "$root/scripts/follow-guide.sh" "$section"
fi

# What a rider types when a system asks before it installs: Enter, and "y" for dnf, where Enter means no.
answers=$HOME/answers
answer=''
[[ $section == Fedora ]] && answer=y
for _ in {1..20}; do echo "$answer"; done >"$answers"

for command in "${commands[@]}"; do
    case $command in
    ("curl "*" | sh")
        echo "On the page: $command"
        command+=" -s -- -y"
        ;;
    (takeapull-gui | *"/takeapull-gui")
        echo "On the page: $command"
        command+=" --version"
        ;;
    ("sudo systemctl "*)
        echo "Left out: $command"
        continue
        ;;
    esac
    echo "::group::\$ $command"
    begins=$SECONDS
    # in this shell: the page sets a path in it
    eval "$command" <"$answers"
    echo "::endgroup::"
    echo "$((SECONDS - begins)) s"
done

commit=$(git --git-dir "$HOME/source.git" rev-parse --short=9 HEAD)
for program in takeapull takeapull-gui; do
    says=$("$HOME/.cargo/bin/$program" --version)
    echo "$says"
    [[ $says == *"+$commit" ]] || { echo "This is not the commit $commit." >&2; exit 1; }
done
