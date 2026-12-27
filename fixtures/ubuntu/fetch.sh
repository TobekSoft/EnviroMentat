#!/bin/sh
# Builds fixtures/ubuntu/tree: Ubuntu 24.04's stock startup files, as a fake root for the tests
# (spec §13). Run it on an Ubuntu 24.04 based system (Ubuntu itself, or Linux Mint 22) whose apt
# sources include Ubuntu's archive; it needs apt-get, dpkg-deb and sha256sum, and no root.
#
#   fixtures/ubuntu/fetch.sh [TARGET [LICENCES]]
#
# TARGET defaults to fixtures/ubuntu/tree, LICENCES (each package's copyright file) to
# licenses/ubuntu-fixtures at the repository's root, where third-party licence texts live
# (left out of the release checks' word list, which they would otherwise trip). Neither may exist.
#
# What it does: downloads the exact package versions below with `apt-get download` (apt checks
# Ubuntu's signatures), checks each file's SHA-256 against the one recorded here, unpacks them
# with `dpkg-deb -x` (nothing is installed or run), and copies only the startup files the app
# reads, with each package's copyright file. Files no package holds are made the way their maker
# makes them (below). To move to newer versions: change a version, put `-` for its sum, run
# this (apt checks the download), and record the sum it prints.
#
# The packages are the ones that hold these files on the server the fixtures stand for, as a
# read-only check there showed (names and package facts only; spec §13).

set -eu

# package=version sha256-of-the-.deb
PACKAGES='
at-spi2-core=2.52.0-1build1 ea2d24a3219ba639f72dadf92b896fe31dd2ffd8659432e0cee2362726b63ff4
base-files=13ubuntu10.5 87e8c41e62f61625fb78a982d0bc0a70f40ef8375bc313b154914d1b3759c823
bash=5.2.21-2ubuntu4 73de311a21e094e29ac01527d2b52226cc87fde0a5b57032902251b426d92c66
bash-completion=1:2.11-8 dc0942fee04727503abebee14a5c33e95f88338c35274e5e92df0fd0eb3cd037
byobu=6.11-0ubuntu1.1 d2b1c4f482c42b7d4804b485b8a28cd12fe12bd4f84dca3b7ab1e3aca3a13a64
cloud-init=26.2-0ubuntu1~24.04.3 a005243cd13f1b55e85e4c4574887dd790ef35693178815d5f14110c926eddab
gawk=1:5.2.1-2ubuntu0.1 baaf6853bea746485bff4ae0e506599b3c5093ebe6ec9b9584e4272f94f75b93
libpam-modules=1.5.3-5ubuntu5.7 c8e86ef52e3a743dc67d90f4c6654f7f529deafa6a523fe9076e809785aeea18
login=1:4.13+dfsg1-4ubuntu3.2 393cb0ed5c12e5a6c0f8e1f0c035fbc5781c19321f43c7d10733c917fb17e01b
openssh-client=1:9.6p1-3ubuntu13.20 5fb4429e9eff60a5b4ddb68ccf0c46ee67066b445794ede5fe181e64c4a8b795
openssh-server=1:9.6p1-3ubuntu13.20 5d0d5eb672ddc27601e2da4e8465c5736dc73375a21bc1cd1834fcb08fb155bf
snapd=2.78+ubuntu24.04 f5a04e223b570adf22f57fac6040259974e360987afaa5e132dcdd8702d987ab
sudo=1.9.15p5-3ubuntu5.24.04.4 deaf622cdfa623d3efca7b797e38ceae461769b2ec427e8ecd8e6c0fcb745f3c
systemd=255.4-1ubuntu8.19 40d77b8e62d3d2524ca1c4a9dbcfcd946c11ee730d859207d290b988952bcce7
util-linux=2.39.3-9ubuntu6.7 87935e6e31f3619836c2976dfd3febf4c0f9a4a5b9c63a40adc77934f2ad5086
'

# package path-in-package [path-in-tree]: the files taken, each kept where the system has it
# unless a second path is given.
FILES='
at-spi2-core   etc/environment.d/90qt-a11y.conf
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
byobu          etc/profile.d/Z97-byobu.sh
byobu          usr/bin/byobu-launch
cloud-init     etc/profile.d/Z99-cloud-locale-test.sh
cloud-init     etc/profile.d/Z99-cloudinit-warnings.sh
gawk           etc/profile.d/gawk.sh
gawk           etc/profile.d/gawk.csh
libpam-modules etc/security/pam_env.conf
login          etc/pam.d/login
openssh-server etc/pam.d/sshd
snapd          etc/profile.d/apps-bin-path.sh
snapd          usr/lib/environment.d/990-snapd.conf
sudo           etc/pam.d/sudo
sudo           etc/pam.d/sudo-i
systemd        usr/lib/environment.d/99-environment.conf
util-linux     etc/pam.d/su
util-linux     etc/pam.d/su-l
'

# The line libpam-modules' install script writes to /etc/environment when it has no PATH.
ENVIRONMENT_LINE='PATH="/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin:/usr/games:/usr/local/games:/snap/bin"'

here=$(cd "$(dirname "$0")" && pwd)
target=${1:-$here/tree}
licences=${2:-$here/../../licenses/ubuntu-fixtures}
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
