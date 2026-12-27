#!/usr/bin/env bash
# Builds the .deb for Ubuntu 24.04, Linux Mint 22 and the like (amd64), into artifacts/ (spec §4, M11):
#   /usr/bin/enviromentat                         the command, which the window also copies to a server
#   /usr/bin/enviromentat-gui                     the window; it looks for the command beside itself
#   /usr/share/applications/enviromentat.desktop  the menu entry
#   /usr/share/icons/hicolor/<size>/apps/         its icon, 16 to 512 px, and a one-colour one
#   /usr/share/doc/enviromentat/                  the licences
# dpkg's triggers refresh the menu and the icons, so there are no install scripts. The version is
# Cargo.toml's: raise it for each build that is installed, since apt skips a version it already has.
#   Install: sudo apt install ./artifacts/enviromentat_<version>_amd64.deb   Remove: sudo apt remove enviromentat
# Needs dpkg-dev, and what building the window needs (libwebkit2gtk-4.1-dev, Node, `npm ci`).
set -euo pipefail

APP=enviromentat
ARCH=amd64
SIZES=(16 22 24 32 48 64 96 128 256 512)
SRC="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SRC"

VERSION="$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"$/\1/p' Cargo.toml)"
[[ -n "$VERSION" ]] || { echo "No version under [workspace.package] in Cargo.toml" >&2; exit 1; }
DEB="$SRC/artifacts/${APP}_${VERSION}_${ARCH}.deb"

STAGING="$(mktemp -d "${TMPDIR:-/tmp}/$APP-deb.XXXXXX")"
trap 'rm -rf "$STAGING"' EXIT
ROOT="$STAGING/root"

# rustc writes source paths into a program, for its panic messages: these stand in for the
# folders of whoever builds it. The flags change what Cargo builds, so it gets a folder of its own.
echo "Building..."
cargo_home="${CARGO_HOME:-$HOME/.cargo}"
export CARGO_TARGET_DIR="$SRC/target/package"
CARGO_ENCODED_RUSTFLAGS="$(printf '%s\x1f%s' \
    "--remap-path-prefix=$cargo_home=/cargo" "--remap-path-prefix=$SRC=/enviromentat")" \
    cargo build --release --locked --quiet -p enviromentat-cli -p enviromentat-gui

for program in "$APP" "$APP-gui"; do
    install -Dm755 "$CARGO_TARGET_DIR/release/$program" "$ROOT/usr/bin/$program"
    strip --strip-all "$ROOT/usr/bin/$program"
    # The check, on what is really going out: no path from this computer.
    if grep -aqF -e "$HOME/" -e "$SRC/" "$ROOT/usr/bin/$program"; then
        echo "$program holds a path from this computer, so no package was made. To see which:" >&2
        echo "  strings $CARGO_TARGET_DIR/release/$program | grep -F $HOME/" >&2
        exit 1
    fi
done

for size in "${SIZES[@]}"; do
    install -Dm644 "crates/gui/icons/$APP-$size.png" \
        "$ROOT/usr/share/icons/hicolor/${size}x${size}/apps/$APP.png"
done
install -Dm644 "crates/gui/icons/$APP-symbolic.svg" \
    "$ROOT/usr/share/icons/hicolor/symbolic/apps/$APP-symbolic.svg"
install -Dm644 "packaging/$APP.desktop" "$ROOT/usr/share/applications/$APP.desktop"

mkdir -p "$ROOT/usr/share/doc/$APP"
{
    echo "EnviroMentat is under the MIT licence below. The code built into it is under its own"
    echo "licences: see third-party-notices.gz."
    echo
    cat LICENSE
} >"$ROOT/usr/share/doc/$APP/copyright"
packaging/third-party-notices.sh | gzip -9n >"$ROOT/usr/share/doc/$APP/third-party-notices.gz"
find "$ROOT" -type d -exec chmod 755 {} +
find "$ROOT/usr/share" -type f -exec chmod 644 {} +

# The libraries the programs are linked to, as packages with the versions they need. dpkg-shlibdeps
# wants a source package's folder, so it gets an empty one.
mkdir -p "$STAGING/source/debian"
printf 'Source: %s\n\nPackage: %s\nArchitecture: any\n' "$APP" "$APP" >"$STAGING/source/debian/control"
LIBRARIES="$(cd "$STAGING/source" && dpkg-shlibdeps -O "$ROOT/usr/bin/$APP" "$ROOT/usr/bin/$APP-gui" |
    sed -n 's/^shlibs:Depends=//p')"
[[ -n "$LIBRARIES" ]] || { echo "dpkg-shlibdeps found no libraries" >&2; exit 1; }

# ssh-askpass-gnome is the window that asks for a server's password (spec §7.4): recommended, so
# apt installs it unless told not to, and this computer's own settings show without it. The same
# goes for xdg-utils, which opens the browser for About's two buttons.
mkdir -p "$ROOT/DEBIAN"
cat >"$ROOT/DEBIAN/control" <<TEXT
Package: $APP
Version: $VERSION
Architecture: $ARCH
Maintainer: Tobeksoft <61861115+TobekSoft@users.noreply.github.com>
Installed-Size: $(du -sk --exclude=DEBIAN "$ROOT" | cut -f1)
Depends: $LIBRARIES, openssh-client
Recommends: ssh-askpass-gnome | ssh-askpass, xdg-utils
Section: utils
Priority: optional
Description: Environment variable viewer
 Shows your environment variables, on this computer or on a server over
 SSH, and which file and line gave each one its value. It can add folders
 to your own PATH; everything else is view-only.
TEXT

mkdir -p "$SRC/artifacts"
dpkg-deb --root-owner-group -Zxz --build "$ROOT" "$DEB" >/dev/null
echo "Done: $DEB"
