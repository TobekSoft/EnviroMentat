#!/bin/sh
# EnviroMentat: a read-only inventory of a machine's startup files, for adding a distro
# (docs/adding-a-distro.md, spec §3 and §13).
#
# It prints names, sizes, links, package names and versions, and whether a file differs from
# its package's copy; never a file's contents, with one exception: the lines in /etc/pam.d that
# mention pam_env (system configuration, no values). It needs no root and changes nothing; files
# it can't read show as "?" in dpkg -V's flags. Debian-family systems only (dpkg, apt).
#
# Run it as the machine's owner, into a file, and read that file yourself before you show it to
# anyone or to any tool, an AI agent included:
#
#   sh fixtures/inventory.sh > inventory.out                    # this machine
#   ssh <host> sh -s < fixtures/inventory.sh > inventory.out    # another one

echo "== system"
grep -E '^(ID|ID_LIKE|VERSION_ID|VERSION_CODENAME|UBUNTU_CODENAME)=' /etc/os-release
printf 'init: '; cat /proc/1/comm
printf 'login shell: '; getent passwd "$(id -un)" | cut -d: -f7
systemctl --version 2>/dev/null | head -n 1
bash --version 2>/dev/null | head -n 1
if [ -e /etc/X11/default-display-manager ]; then
    printf 'display manager: '; cat /etc/X11/default-display-manager
else
    echo "display manager: none"
fi

echo
echo "== system startup files (ls -l: sizes, and where links point)"
files=""
for f in /etc/profile /etc/bash.bashrc /etc/environment /etc/default/locale \
         /etc/security/pam_env.conf /etc/profile.d/* /etc/skel/.[!.]* \
         /etc/environment.d/* /run/environment.d/* /usr/local/lib/environment.d/* \
         /usr/lib/environment.d/* /etc/systemd/user-environment-generators/* \
         /usr/local/lib/systemd/user-environment-generators/* \
         /usr/lib/systemd/user-environment-generators/*; do
    # A pattern that matches nothing stays as written: skip it.
    [ -e "$f" ] || [ -L "$f" ] || continue
    ls -ld "$f"
    files="$files $f"
done

echo
echo "== /etc/pam.d: files, and the lines that use pam_env"
ls -l /etc/pam.d
grep -n 'pam_env' /etc/pam.d/* 2>/dev/null

echo
echo "== your own startup files (whether each exists; names only)"
for f in .bash_profile .bash_login .profile .bashrc .bash_completion .pam_environment; do
    if [ -e "$HOME/$f" ]; then echo "~/$f: exists"; else echo "~/$f: none"; fi
done
if [ -d "$HOME/.config/environment.d" ]; then
    echo "~/.config/environment.d:"; ls -1 "$HOME/.config/environment.d"
else
    echo "~/.config/environment.d: none"
fi

echo
echo "== the package each system file comes from"
pkgs=""
for f in $files /etc/pam.d/*; do
    owner=$(dpkg -S "$f" 2>/dev/null | grep -v "^diversion" | head -n 1 | cut -d: -f1)
    if [ -n "$owner" ]; then
        echo "$f: $owner"
        pkgs="$pkgs $owner"
    else
        echo "$f: not from a package"
    fi
done
pkgs=$(printf '%s\n' $pkgs | tr ',' '\n' | sed 's/^ *//' | sort -u)

echo
echo "== those packages: installed version, and the archive it came from"
for p in $pkgs; do
    printf '%s=%s\n' "$p" "$(dpkg-query -W -f='${Version}' "$p" 2>/dev/null)"
    # apt-cache policy marks the installed version with ***; the lines under it say where
    # that version is published.
    apt-cache policy "$p" 2>/dev/null | awk '
        /\*\*\*/ { on = 1; next }
        on && /^ +[0-9]+ / { print "  from: " $2 " " $3; next }
        on { exit }'
done

echo
echo "== changed from the package's copy (dpkg -V: 5 = contents differ, c = config file)"
# Only those packages, and only the lines for the files listed above.
dpkg -V $pkgs 2>/dev/null | while read -r line; do
    path=${line##* }
    for f in $files /etc/pam.d/*; do
        [ "$path" = "$f" ] && { echo "$line"; break; }
    done
done
echo "(end; nothing above this line means no listed file differs)"
