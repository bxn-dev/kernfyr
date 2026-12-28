#!/bin/sh
# Streamed over SSH. Never change the configured branch or force a package upgrade.
export PATH=/sbin:/bin:/usr/sbin:/usr/bin:/usr/local/sbin:/usr/local/bin
export LC_ALL=C
if test -e /tmp/booting || pgrep -qF /var/run/pfSense-upgrade.pid 2>/dev/null; then exit 75; fi

version=$(cat /etc/version) || exit 1
patch=0
if test -s /etc/versionpatch; then patch=$(cat /etc/versionpatch) || exit 1; fi
boot=$(sysctl -n kern.boottime | sed -n 's/^{ sec = \([0-9][0-9]*\),.*/\1/p')
test -n "$boot" || exit 1
printf '%s\n' "$version" "$patch" "$boot"
test "$1" != probe || exit 0
case "$1" in
    scan) test "$(id -u)" = 0 || exit 0 ;;
    install|verify) test "$(id -u)" = 0 || exit 77 ;;
    *) exit 1 ;;
esac
test -x /usr/local/sbin/pfSense-upgrade || exit 1

# CE 2.8.0 also shipped a metapackage with the FreeBSD build appended.
meta_matches() {
    case "$1" in
        "$2"|"$2".[0-9][0-9][0-9][0-9][0-9][0-9][0-9]) return 0 ;;
        *) return 1 ;;
    esac
}

# An SSH connection can already work between upgrade stages.
healthy() {
    test "$patch" = 0 || return 1
    test "$version" = "${version%-RELEASE}-RELEASE" || return 1
    kernel=$(pkg-static query -e '%n ~ pfSense-kernel-*' %n | grep -v -- '-debug') || return 1
    case "$kernel" in pfSense-kernel-*[!A-Za-z0-9_-]*|'') return 1 ;; esac
    meta=pfSense
    if pkg-static info -e pfSense-vmware; then meta=pfSense-vmware; fi
    meta_matches "$(pkg-static query %v "$meta")" "${version%-RELEASE}" || return 1
    for package in pfSense-base "$kernel"; do
        test "$(pkg-static query %v "$package")" = "${version%-RELEASE}" || return 1
    done
    for marker in next_stage new_major; do
        test -z "$(pkg-static annotate -q -S "$kernel" "$marker" 2>/dev/null)" || return 1
    done
    pfctl -si | grep -q '^Status: Enabled' && pfctl -sr | grep -q .
}

if test "$1" = verify; then
    healthy || exit 75
    cmp -s /usr/local/share/pfSense/next_pkg_set_version /usr/local/share/pfSense/running_pkg_set_version || exit 75
    exit 0
fi

plan() {
    healthy || return 1
    test "$(read_xml_tag.sh boolean system/firmware/bedeferreboot)" = false || return 1
    repo=$(realpath /usr/local/etc/pkg/repos/pfSense.conf) || return 1
    case "$repo" in /usr/local/etc/pfSense/pkg/repos/pfSense-repo-*.conf) ;; *) return 1 ;; esac
    branch=${repo#/usr/local/etc/pfSense/pkg/repos/pfSense-repo-}
    branch=${branch%.conf}
    case "$branch" in *[!0-9_.]*|'') return 1 ;; esac
    name=$(cat "${repo%.conf}.name") || return 1
    selected=$(read_xml_tag.sh string system/pkg_repo_conf_path) || return 1
    case "$selected" in
        '') test -f "${repo%.conf}.default" || return 1 ;;
        "$repo"|"$name") ;;
        *) return 1 ;;
    esac
    case "$branch" in
        [0-9][0-9][0-9][0-9]) test -f "${repo%.conf}.release" || return 1 ;;
        *) test "$(printf '%s' "$branch" | tr '_' '.')" = "$candidate" || return 1 ;;
    esac
    remote=$(pkg-static rquery -U %v "$meta") || return 1
    meta_matches "$remote" "$candidate" || return 1
    for package in pfSense-base "$kernel"; do
        test "$(pkg-static rquery -U %v "$package")" = "$candidate" || return 1
    done
    config=$(sha256 -q "$repo") || return 1
    printf '%s\n' "$version" "$boot" "$candidate" "$repo" "$name" "$selected" "$config" "$meta" "$remote" "$kernel" | sha256 -q
}

# Even pfSense-upgrade -c may update pkg and alter package flags. A scan
# only refreshes metadata for the already configured repositories.
test "$(read_xml_tag.sh boolean system/block_external_services)" = false || exit 1
pkg-static update </dev/null >/dev/null || exit 1
candidate=$(pkg-static rquery -U %v pfSense-base) || exit 1
case "$candidate" in *[!A-Za-z0-9._-]*|'') exit 1 ;; esac
if test "$1" = scan; then
    if test "$candidate" = "${version%-RELEASE}"; then
        if healthy && meta_matches "$(pkg-static rquery -U %v "$meta")" "$candidate" &&
            test "$(pkg-static rquery -U %v "$kernel")" = "$candidate"; then
            echo current
        fi
        exit 0
    fi
    printf '%s\n' "$candidate"
    plan 2>/dev/null || exit 0
    exit 0
fi
approval=$(plan) || exit 1
test -n "$approval" && test "$approval" = "$2" || exit 1

# Only after approval and backup: pfSense-upgrade can update pkg and itself
# before prompting. Check its refreshed catalog again under the vendor lock.
umask 077
dir=$(mktemp -d /tmp/kernfyr.XXXXXXXX) || exit 1
trap 'rm -f "$dir/answer" "$dir/log"; rmdir "$dir"' EXIT
mkfifo "$dir/answer" || exit 1
/usr/local/sbin/pfSense-upgrade -U <"$dir/answer" >"$dir/log" 2>&1 &
pid=$!
exec 3>"$dir/answer"
remaining=300
until grep -Fq 'Proceed with upgrade? (y/N)' "$dir/log" 2>/dev/null; do
    kill -0 "$pid" 2>/dev/null && test "$remaining" -gt 0 || exit 2
    sleep 1
    remaining=$((remaining - 1))
done
test "$(plan)" = "$approval" || exit 2
printf 'y\n' >&3 || exit 2
exec 3>&-
wait "$pid" || exit 2
grep -Fq 'System is going to be upgraded.  Rebooting' "$dir/log" || exit 2
