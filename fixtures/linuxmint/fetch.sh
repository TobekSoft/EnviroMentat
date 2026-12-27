#!/bin/sh
# Builds fixtures/linuxmint/tree: Linux Mint 22.3's stock startup files, as a fake root for the tests
# (spec §13). Run it on a Linux Mint 22.3 system, whose apt sources hold both Mint's packages and
# Ubuntu 24.04's; it needs apt-get, dpkg-deb and sha256sum, and no root.
#
#   fixtures/linuxmint/fetch.sh [TARGET [LICENCES]]
#
# TARGET defaults to fixtures/linuxmint/tree, LICENCES (each package's copyright file) to
# licenses/linuxmint-fixtures at the repository's root, where third-party licence texts live
# (left out of the release checks' word list, which they would otherwise trip). Neither may exist.
#
# What it does: downloads the exact package versions below with `apt-get download` (apt checks
# the archives' signatures), checks each file's SHA-256 against the one recorded here, unpacks them
# with `dpkg-deb -x` (nothing is installed or run), and copies only the startup files the app
# reads, with each package's copyright file. Files no package holds are made the way their maker
# makes them (below). To move to newer versions: change a version, put `-` for its sum, run
# this (apt checks the download), and record the sum it prints.
#
# The packages are the ones that hold these files on the desktop the fixtures stand for, as its
# inventory showed (fixtures/inventory.sh: names and package facts only; docs/adding-a-distro.md).
# Mint builds base-files itself; the rest are Ubuntu 24.04's. Left out: a package the desktop's
# owner installed, which a stock Mint 22.3 doesn't have (dotnet-host-10.0).

set -eu

# package=version sha256-of-the-.deb
PACKAGES='
at-spi2-core=2.52.0-1build1 ea2d24a3219ba639f72dadf92b896fe31dd2ffd8659432e0cee2362726b63ff4
base-files=13ubuntu10mint22.3.0 9d1e93b0578c4d57e0b873b78ea0926b9a0f75bada90deb9b24599fefd0135db
bash=5.2.21-2ubuntu4 73de311a21e094e29ac01527d2b52226cc87fde0a5b57032902251b426d92c66
bash-completion=1:2.11-8 dc0942fee04727503abebee14a5c33e95f88338c35274e5e92df0fd0eb3cd037
cinnamon-session-common=6.6.3+zena 93edcb1b5da6fd8e4fb1af4953beecccd4ed476c832db06e33a8476f06728c8c
dbus-user-session=1.14.10-4ubuntu4.2 9e40ea6535445b2f70e66c59a03a49f5dbf98cd56f0d42d04750ca877ad5774e
dbus-x11=1.14.10-4ubuntu4.2 6da2ba8628e8e564fc00f63a080e115cb464401d9b680a946af8cba63e298b9d
flatpak=1.14.6-1ubuntu0.1 b5fc185f0d31a51bd62c6326b062b234803788eeb3c015f55bb03032d66873ee
gpg-agent=2.4.4-2ubuntu17.7 17e16d3898f2da9c666865fe7caae7a954e00bf4e98852314370fe8a9d0e7aef
im-config=0.57-2 e673c409a2024bccb9f0c60a21bcf2f8d41571f811ba11ccf9443b3b77424fc8
libatk-adaptor=2.52.0-1build1 6df99eafd015f299721f9ce0b4db72dc9d629d45afee8a1518191a0e618321e5
libpam-modules=1.5.3-5ubuntu5.7 c8e86ef52e3a743dc67d90f4c6654f7f529deafa6a523fe9076e809785aeea18
libvte-2.91-common=0.76.0-1ubuntu0.1 83b9048ec660d2a6078e4ee7bcad51c116e69645a6e78372736115db4d2bacaa
libxapp1=3.2.4+mint22.3 de8d54be37f9707d58d777d7ae006cae9f0e3cae157c409eacdbd0e06995d6f8
lightdm=1.30.0-0ubuntu14 d812e887047adefa087324195cd0f4b396e6168af92716ecb08b7e568f52ee45
login=1:4.13+dfsg1-4ubuntu3.4 6b746d6b5a1181d3b966edcaa7c7fa7cdeda5049153ba6f41cfeedae973616b0
mint-artwork=1.9.3 ed1e44dc159a282ab56ff61bb373e13ea6017cb4a1875f40cb5ca7ba34ec75ba
sudo=1.9.15p5-3ubuntu5.24.04.5 3cb8544909319fba6da6db92067ff416bb7b61423232f94b941683578a957ad1
systemd=255.4-1ubuntu8.19 40d77b8e62d3d2524ca1c4a9dbcfcd946c11ee730d859207d290b988952bcce7
util-linux=2.39.3-9ubuntu6.7 87935e6e31f3619836c2976dfd3febf4c0f9a4a5b9c63a40adc77934f2ad5086
x11-common=1:7.7+23ubuntu3 b545fa5196dd7467ba3770d6ce575abcd7941071961ea9f7535a319d9d20fd46
xbrlapi=6.6-4ubuntu5 15263aaacd2ecd384bbc68b179404f8415874c00be8a9adf35bb8830d482d3df
'

# package path-in-package [path-in-tree]: the files taken, each kept where the system has it
# unless a second path is given.
FILES='
at-spi2-core   etc/environment.d/90qt-a11y.conf
at-spi2-core   etc/X11/Xsession.d/90qt-a11y
base-files     usr/share/base-files/profile               etc/profile
base-files     etc/profile.d/01-locale-fix.sh
base-files     usr/lib/os-release
base-files     etc/os-release
bash           etc/bash.bashrc
bash           etc/skel/.bashrc
bash           etc/skel/.profile
bash           etc/skel/.bash_logout
bash           etc/skel/.bashrc                           home/u/.bashrc
bash           etc/skel/.profile                          home/u/.profile
bash           etc/skel/.bash_logout                      home/u/.bash_logout
bash-completion etc/profile.d/bash_completion.sh
bash-completion usr/share/bash-completion/bash_completion
cinnamon-session-common etc/X11/Xsession.d/55cinnamon-session_gnomerc
dbus-user-session etc/X11/Xsession.d/20dbus_xdg-runtime
dbus-x11       etc/X11/Xsession.d/75dbus_dbus-launch
dbus-x11       etc/X11/Xsession.d/95dbus_update-activation-env
flatpak        etc/profile.d/flatpak.sh
flatpak        usr/lib/systemd/user-environment-generators/60-flatpak
flatpak        etc/X11/Xsession.d/20flatpak
gpg-agent      etc/X11/Xsession.d/90gpg-agent
im-config      etc/profile.d/im-config_wayland.sh
im-config      etc/X11/Xsession.d/70im-config_launch
libatk-adaptor etc/environment.d/90atk-adaptor.conf
libatk-adaptor etc/X11/Xsession.d/90atk-adaptor
libpam-modules etc/security/pam_env.conf
libvte-2.91-common etc/profile.d/vte-2.91.sh
libvte-2.91-common etc/profile.d/vte.csh
libxapp1       etc/X11/Xsession.d/80xapp-gtk3-module
lightdm        etc/pam.d/lightdm
lightdm        etc/pam.d/lightdm-autologin
lightdm        etc/pam.d/lightdm-greeter
login          etc/pam.d/login
mint-artwork   etc/X11/Xsession.d/99mint
sudo           etc/pam.d/sudo
sudo           etc/pam.d/sudo-i
systemd        usr/lib/environment.d/99-environment.conf
util-linux     etc/pam.d/su
util-linux     etc/pam.d/su-l
x11-common     etc/X11/Xsession.d/20x11-common_process-args
x11-common     etc/X11/Xsession.d/30x11-common_xresources
x11-common     etc/X11/Xsession.d/35x11-common_xhost-local
x11-common     etc/X11/Xsession.d/40x11-common_xsessionrc
x11-common     etc/X11/Xsession.d/50x11-common_determine-startup
x11-common     etc/X11/Xsession.d/60x11-common_xdg_path
x11-common     etc/X11/Xsession.d/90x11-common_ssh-agent
x11-common     etc/X11/Xsession.d/99x11-common_start
x11-common     etc/X11/Xsession.options
xbrlapi        etc/X11/Xsession.d/90xbrlapi
'

# The line libpam-modules' install script writes to /etc/environment when it has no PATH.
ENVIRONMENT_LINE='PATH="/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin:/usr/games:/usr/local/games:/snap/bin"'

here=$(cd "$(dirname "$0")" && pwd)
target=${1:-$here/tree}
licences=${2:-$here/../../licenses/linuxmint-fixtures}
fail() { echo "fetch.sh: $*" >&2; exit 1; }

for dir in "$target" "$licences"; do
    if [ -e "$dir" ]; then fail "$dir exists; move it away first (nothing is overwritten)"; fi
done
for tool in apt-get dpkg-deb sha256sum; do
    command -v "$tool" >/dev/null || fail "needs $tool"
done

work=$(mktemp -d "${TMPDIR:-/tmp}/enviromentat-fetch.XXXXXX")
trap 'rm -rf "$work"' EXIT
mkdir "$work/debs" "$work/unpacked"

echo "Downloading and checking the packages"
echo "$PACKAGES" | while read -r spec sum; do
    [ -n "$spec" ] || continue
    name=${spec%%=*}
    (cd "$work/debs" && apt-get download -q "$spec" >/dev/null) \
        || fail "apt-get couldn't download $spec (gone from the archive? see the header)"
    deb=$(ls "$work/debs/${name}_"*.deb)
    actual=$(sha256sum "$deb" | cut -d' ' -f1)
    if [ "$sum" = "-" ]; then
        echo "  $spec $actual   (no sum recorded yet)"
    elif [ "$sum" != "$actual" ]; then
        fail "$spec: SHA-256 $actual, expected $sum"
    fi
    dpkg-deb -x "$deb" "$work/unpacked/$name"
    if [ "$name" = libpam-modules ]; then
        dpkg-deb -e "$deb" "$work/unpacked/$name.control"
    fi
done

echo "Copying the startup files"
mkdir -p "$target"
echo "$FILES" | while read -r name from to; do
    [ -n "$name" ] || continue
    to=${to:-$from}
    src="$work/unpacked/$name/$from"
    [ -e "$src" ] || [ -L "$src" ] || fail "$name has no $from"
    mkdir -p "$target/$(dirname "$to")"
    # -P keeps links as links (os-release, 99-environment.conf), as the system has them.
    cp -P "$src" "$target/$to"
done

echo "Copying the copyright files"
mkdir -p "$licences"
echo "$PACKAGES" | while read -r spec sum; do
    [ -n "$spec" ] || continue
    name=${spec%%=*}
    # A package whose doc folder links to another's (openssh-server to openssh-client, the
    # same source) has its copyright file there: that package is fetched for it alone.
    from=$name
    doc="$work/unpacked/$name/usr/share/doc/$name"
    [ -L "$doc" ] && from=$(readlink "$doc")
    file="$work/unpacked/$from/usr/share/doc/$from/copyright"
    [ -f "$file" ] || fail "$name has no copyright file (looked in usr/share/doc/$from)"
    cp "$file" "$licences/$from"
done

echo "Making the files no package holds"
# /etc/environment: check the install script still writes this line, then write it.
grep -qF "$ENVIRONMENT_LINE" "$work/unpacked/libpam-modules.control/postinst" \
    || fail "libpam-modules' postinst no longer writes the expected PATH line"
printf '%s\n' "$ENVIRONMENT_LINE" > "$target/etc/environment"
# /etc/locale.conf: set by the installer; a made-up locale, linked from /etc/default/locale.
printf 'LANG=C.UTF-8\n' > "$target/etc/locale.conf"
mkdir -p "$target/etc/default"
ln -s ../locale.conf "$target/etc/default/locale"
# systemd's environment.d generator, an empty stand-in: the app goes by its name (it is the
# environment.d reader, so it isn't noted as a program that runs), and a 14 KB binary needn't be kept.
mkdir -p "$target/usr/lib/systemd/user-environment-generators"
: > "$target/usr/lib/systemd/user-environment-generators/30-systemd-environment-d-generator"
chmod +x "$target/usr/lib/systemd/user-environment-generators/30-systemd-environment-d-generator"
# The account the tests look as, and the init system.
printf 'u:x:1000:1000:u:/home/u:/bin/bash\n' > "$target/etc/passwd"
mkdir -p "$target/proc/1"
printf 'systemd\n' > "$target/proc/1/comm"

echo "Done: $target"
