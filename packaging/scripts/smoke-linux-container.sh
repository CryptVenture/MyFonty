#!/usr/bin/env bash
# Runs INSIDE a clean container (debian/ubuntu/fedora): installs the produced packages and checks them.
# usage: smoke-linux-container.sh /w      (the repository, read-only; packages in /w/dist-release; $VERSION set)
set -euo pipefail
trap 'echo "SMOKE FAIL (line $LINENO): $BASH_COMMAND" >&2' ERR
w="${1:-/w}"; v="${VERSION:?VERSION not set}"
arch=$(uname -m); case "$arch" in x86_64) deb=amd64 ;; aarch64) deb=arm64 ;; esac
cd "$w/dist-release"
if command -v apt-get >/dev/null; then
  export DEBIAN_FRONTEND=noninteractive
  # The stock ubuntu/debian images tell dpkg to skip man pages and docs; a real machine installs them.
  rm -f /etc/dpkg/dpkg.cfg.d/excludes /etc/dpkg/dpkg.cfg.d/docker
  apt-get update -qq
  apt-get install -y -qq --no-install-recommends ./myfonty_"${v}"-1_"$deb".deb ./myfonty-desktop_"${v}"_"$deb".deb \
    desktop-file-utils appstream shared-mime-info file >/dev/null
  pkgs="myfonty myfonty-desktop"
else
  # The stock fedora image sets tsflags=nodocs, which makes rpm skip every %doc file (the man pages, licences);
  # a real machine installs them.
  dnf install -y -q --setopt=tsflags= ./myfonty-"${v}"-1."$arch".rpm ./myfonty-desktop-"${v}"-1."$arch".rpm desktop-file-utils appstream shared-mime-info file >/dev/null
  pkgs=""
fi

echo "== CLI =="
[[ "$(myfonty --version)" == *"$v"* ]]
bash "$w/packaging/scripts/smoke-cli.sh" "$(command -v myfonty)" "$v"
# Fail with a message that names the missing piece (set -e alone exits silently).
need() { local what="$1"; shift; if ! "$@"; then echo "SMOKE FAIL: $what" >&2; exit 1; fi; }
have_any() { compgen -G "$1" >/dev/null || compgen -G "$2" >/dev/null; }
need "man page /usr/share/man/man1/myfonty.1[.gz|.zst]" have_any "/usr/share/man/man1/myfonty.1" "/usr/share/man/man1/myfonty.1.*"
if command -v man >/dev/null; then need "man -w myfonty finds the page" man -w myfonty >/dev/null 2>&1; fi
need "bash completion" test -f /usr/share/bash-completion/completions/myfonty
need "third-party licences in /usr/share/doc/myfonty or /usr/share/licenses/myfonty" \
  have_any "/usr/share/doc/myfonty/THIRD-PARTY*" "/usr/share/licenses/myfonty/THIRD-PARTY*"

echo "== Desktop package =="
test -x /usr/bin/myfonty-desktop
f=/usr/share/applications/myfonty-desktop.desktop
desktop-file-validate "$f"
grep -q '^MimeType=.*application/x-myfonty-project' "$f"
grep -q '^Categories=Graphics;Publishing;' "$f"
# Fail on errors (E:); warnings differ between AppStream versions (0.16 on Debian 12, 1.x on Fedora).
if ! appstreamcli validate --no-net /usr/share/metainfo/dev.myfonty.app.metainfo.xml > /tmp/appstream.txt 2>&1; then
  cat /tmp/appstream.txt; if grep -q "^E:" /tmp/appstream.txt; then exit 1; fi
fi
cat /tmp/appstream.txt
test -f /usr/share/mime/packages/dev.myfonty.app.xml
update-mime-database /usr/share/mime >/dev/null 2>&1 || true
find /usr/share/icons/hicolor -name myfonty-desktop.png | sort
test -f /usr/share/doc/myfonty-desktop/THIRD-PARTY-LICENSES.txt
# every shared library of the GUI binary must resolve on this distribution
if ldd /usr/bin/myfonty-desktop | grep "not found"; then echo "missing libraries" >&2; exit 1; fi
echo "Linux package smoke OK ($pkgs)"
