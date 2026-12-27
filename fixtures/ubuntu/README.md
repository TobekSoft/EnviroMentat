# Ubuntu 24.04 fixtures

`tree/` is a fake root holding Ubuntu 24.04's stock startup files, for the tests (spec §13): the files the
login shell, PAM and the systemd user manager read on an Ubuntu 24.04 server, and a new account's home
folder made from `/etc/skel`.

## Where the files come from

`fetch.sh` builds `tree/`, and the licence files in `licenses/ubuntu-fixtures/` at the repository's root,
from Ubuntu's own packages, at the exact versions it lists, each checked by its SHA-256. Nothing is installed
or run: the packages are only unpacked. Run it again on an Ubuntu 24.04 based system to rebuild them, or to
move to newer versions (its header says how).

The packages are the ones that hold these files on the server these fixtures stand for, found by a read-only
check there that printed names and package facts, never contents. The server had changed none of them. Every
file was also compared by size with the server's copy.

## What is made up, or made rather than unpacked

- `etc/profile`: base-files' `usr/share/base-files/profile`, which base-files copies into place.
- `etc/environment`: the `PATH` line libpam-modules' install script writes (`fetch.sh` checks the script
  still writes it).
- `etc/locale.conf`, with `etc/default/locale` linking to it as on the server: set by the installer; here a
  made-up `LANG=C.UTF-8`.
- `etc/passwd`: one made-up account, `u`, with bash as its login shell; `home/u/` is that account's home.
- `proc/1/comm`: `systemd`.
- `usr/lib/systemd/user-environment-generators/30-systemd-environment-d-generator`: an empty stand-in for
  systemd's program. The app goes by its name only.

Left out: pam.d's `common-*` files (written by `pam-auth-update`; none of them uses `pam_env`), and the pam.d
files of services the app doesn't model.

Links are kept as Ubuntu ships them, absolute ones included (`usr/lib/environment.d/99-environment.conf`
points to `/etc/environment`). The app resolves them inside the fake root, never on the machine running the
tests.

## Licences

These files are not under the project's licence. Each is under its own package's licence, all of them free
and allowing redistribution with their notices, which are in `licenses/ubuntu-fixtures/` at the repository's
root, one file per package (openssh-server's is openssh-client's, the same source). In short: GPL (base-files, bash, bash-completion, byobu, gawk, snapd),
GPL-3 or Apache-2.0 (cloud-init), LGPL (at-spi2-core, systemd), BSD-style, ISC or GPL (libpam-modules, login,
openssh, sudo, util-linux). They are test data only, read by the tests and never built into the app.
