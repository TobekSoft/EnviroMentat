# Linux Mint 22.3 fixtures

`tree/` is a fake root holding Linux Mint 22.3's stock startup files, for the tests (spec §13): the files the
login shell, PAM and the systemd user manager read on a Mint 22.3 desktop, the scripts its desktop login
runs after them (`etc/X11/Xsession.d/`, with `Xsession.options`), and a new account's home folder made
from `/etc/skel`.

## Where the files come from

`fetch.sh` builds `tree/`, and the licence files in `licenses/linuxmint-fixtures/` at the repository's root,
from the distro's own packages, at the exact versions it lists, each checked by its SHA-256. Nothing is
installed or run: the packages are only unpacked. Run it again on a Mint 22.3 system to rebuild them, or to
move to newer versions (its header says how).

Mint 22.3 is built on Ubuntu 24.04, and most of these packages are Ubuntu's own, at the same versions as in
`fixtures/ubuntu/` (their sums match). Mint builds `base-files` itself: its `/etc/os-release` says Linux Mint.
The packages are the ones that hold these files on the desktop these fixtures stand for, found with
`fixtures/inventory.sh`, which prints names and package facts, never contents. The desktop had changed none
of them. Every file was also compared by size with the desktop's copy, and all matched.

## What is made up, or made rather than unpacked

- `etc/profile`: base-files' `usr/share/base-files/profile`, which base-files copies into place.
- `etc/environment`: the `PATH` line libpam-modules' install script writes (`fetch.sh` checks the script
  still writes it). It includes `/snap/bin`, as on Ubuntu, though Mint doesn't install snapd by default.
- `etc/locale.conf`, with `etc/default/locale` linking to it as on the desktop: set by the installer; here a
  made-up `LANG=C.UTF-8`.
- `etc/passwd`: one made-up account, `u`, with bash as its login shell; `home/u/` is that account's home.
- `proc/1/comm`: `systemd`.
- `usr/lib/systemd/user-environment-generators/30-systemd-environment-d-generator`: an empty stand-in for
  systemd's program. The app goes by its name only. Flatpak's generator beside it, `60-flatpak`, is the real
  one: a short script.

Left out: pam.d's `common-*` files (written by `pam-auth-update`; none of them uses `pam_env`), the pam.d
files of services the app doesn't model (cron, cups and others), and packages the desktop's owner installed
that a stock Mint doesn't have. LightDM's pam.d files are in, though the display
manager's part of the desktop session waits for milestone M6 (spec §12, §14).

Links are kept as the packages ship them, absolute ones included (`usr/lib/environment.d/99-environment.conf`
points to `/etc/environment`). The app resolves them inside the fake root, never on the machine running the
tests.

## Licences

These files are not under the project's licence. Each is under its own package's licence, all of them free
and allowing redistribution with their notices, which are in `licenses/linuxmint-fixtures/` at the
repository's root, one file per package. In short: GPL (base-files, bash, bash-completion,
cinnamon-session-common, gpg-agent, im-config, lightdm, mint-artwork), LGPL (at-spi2-core, flatpak,
libatk-adaptor, libvte-2.91-common, libxapp1, systemd, xbrlapi), GPL or AFL (dbus-user-session, dbus-x11), MIT
(x11-common), BSD-style, ISC or GPL (libpam-modules, login, sudo, util-linux). They are test data only, read by the tests and never built into
the app.
