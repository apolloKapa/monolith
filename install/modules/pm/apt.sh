#!/usr/bin/env bash
# apt backend (Debian 13 and newer: stable, testing, unstable; Ubuntu 26.04). The rest of the installer
# speaks Arch package names; apt-map.txt turns them into Debian's. What Debian doesn't package comes the
# way its own project offers it: Rust and C tools built from their source (crates.io, GitHub) into
# /usr/local, LibreWolf, Brave and Mission Center from Flathub. No repository is added, no backports are
# switched on, and nothing is installed that takes another package out: apt is asked what it would do
# first. Older releases aren't for this: install.sh's pm_detect says so.

APT_MAP_FILE="$PM_MODULES_DIR/apt-map.txt"

PM_BOOTSTRAP_TOOLS=(fzf jq curl git pciutils unzip fontconfig python)   # (python: the full-screen installer, tui.py)
PM_EXTRA_PKGS=(dbus polkit)
PM_SDDM_EXTRA_PKGS=()

declare -gA APT_MAP=()
while read -r _name _rest; do
    [ -n "$_name" ] && APT_MAP["$_name"]="$_rest"
done < <(sed -e 's/#.*//' "$APT_MAP_FILE" | awk 'NF>1{n=$1; $1=""; sub(/^ /,""); print n, $0}')
unset _name _rest

# this release's name, for what's said
apt_distro() { local n; n="$(sed -n 's/^PRETTY_NAME=//p' "$OS_RELEASE" 2>/dev/null | tr -d "\"'")"; echo "${n:-Debian}"; }

# --- what the repositories have, and what's installed --------------------------------------------
# has a repository a package of this name? Every name in the map asked for at once, the first time
# (apt-cache takes as long for one as for all); another one on its own. "(none)" is a name that only
# other packages provide or ask for. With no package lists here at all yet: taken as there
declare -gA APT_AVAIL=()
APT_AVAIL_READ=false
apt_policy_read() {
    local n c
    while read -r n c; do APT_AVAIL["$n"]=$c; done < <(LC_ALL=C apt-cache policy "$@" 2>/dev/null \
        | awk '/^[^ ].*:$/ { n = $1; sub(/:$/, "", n) } /^  Candidate:/ { print n, ($2 == "(none)" ? 0 : 1) }')
}
apt_lists_here() { compgen -G '/var/lib/apt/lists/*_Packages*' >/dev/null; }
apt_available() {
    if [ "$APT_AVAIL_READ" != true ]; then
        apt_lists_here || return 0
        APT_AVAIL_READ=true
        local all
        mapfile -t all < <(printf '%s\n' "${APT_MAP[@]}" | tr ' |' '\n\n' | grep -vE '^$|^-$|^none$|:' | sort -u)
        apt_policy_read "${all[@]}"
    fi
    if [[ ! -v APT_AVAIL["$1"] ]]; then APT_AVAIL["$1"]=0; apt_policy_read "$1"; fi
    [ "${APT_AVAIL[$1]}" = 1 ]
}
# (asked again: after `apt-get update`)
apt_avail_forget() { APT_AVAIL=(); APT_AVAIL_READ=false; }

# (fully installed: not one that's only unpacked, or taken out with its settings left)
apt_deb_installed() { dpkg-query -W -f='${db:Status-Status}\n' "$1" 2>/dev/null | grep -qx installed; }

# one word of a spec: a package, or "a|b" (any of them installed)
apt_word_installed() {
    local alt
    local IFS='|'
    for alt in $1; do apt_deb_installed "$alt" && return 0; done
    return 1
}

# (Debian 13's Wayland, libdrm, pixman and xkbcommon are older than what mango and Umbriel, and the
# wlroots under them, can be built with; its Bedrock, niri, sway and DriftWM work)
APT_DEB13=false
[ "$(sed -n 's/^VERSION_ID=//p' "$OS_RELEASE" 2>/dev/null | tr -d "\"'")" = 13 ] && APT_DEB13=true
# (on Ubuntu 26.04 only Bedrock and the desktops it packages are tried: the built ones aren't offered)
APT_UBUNTU=false
[ "$(sed -n 's/^ID=//p' "$OS_RELEASE" 2>/dev/null | tr -d "\"'")" = ubuntu ] && APT_UBUNTU=true

# Arch name -> what Debian calls it ("" nothing to install; "src:x", "flatpak:id", "none";
# "unknown:x" when the map doesn't know it)
apt_spec() {
    local name="$1" v first
    if [[ ! -v APT_MAP["$name"] ]]; then printf 'unknown:%s' "$name"; return; fi
    v="${APT_MAP[$name]}"
    if [[ "$v" == *"||"* ]]; then
        first="${v%% *}"
        if apt_word_installed "$first" || apt_available "${first%%|*}"; then v="${v%%||*}"; v="${v% }"; else v="${v##*||}"; fi
    fi
    [ "$v" = "-" ] && v=""
    if [ "$APT_DEB13" = true ]; then case "$v" in src:mango | src:umbriel) apt_src_installed "${v#src:}" || v=none ;; esac; fi
    if [ "$APT_UBUNTU" = true ]; then case "$v" in src:mango | src:umbriel | src:niri | src:driftwm) apt_src_installed "${v#src:}" || v=none ;; esac; fi
    printf '%s' "$v"
}

# a built tool: on the PATH, or in /usr/local/bin where Monolith puts it
apt_src_installed() { command -v "$1" &>/dev/null || [ -x "/usr/local/bin/$1" ]; }

apt_flatpak_installed() { command -v flatpak &>/dev/null && flatpak info "$1" &>/dev/null; }

pm_has_pkg() { local s; s="$(apt_spec "$1")"; [[ "$s" != unknown:* && "$s" != none ]]; }

pm_is_installed() {
    local spec w
    spec="$(apt_spec "$1")"
    case "$spec" in
        unknown:* | none) return 1 ;;
        "") return 0 ;;
        src:*) apt_src_installed "${spec#src:}"; return ;;
        flatpak:*) apt_flatpak_installed "${spec#flatpak:}"; return ;;
    esac
    for w in $spec; do apt_word_installed "$w" || return 1; done
    return 0
}

# 1: the list of what's installed can't be read (dpkg doesn't even find itself), so everything is asked for
pm_missing_pkgs() {
    local p
    if ! apt_deb_installed dpkg; then echo "dpkg's list of installed packages can't be read" >&2; printf '%s\n' "$@"; return 1; fi
    apt_available dpkg || true
    for p in "$@"; do pm_is_installed "$p" || echo "$p"; done
}

apt_pick() {
    local w="$1" alt alts
    [[ "$w" == *"|"* ]] || { echo "$w"; return; }
    IFS='|' read -ra alts <<< "$w"
    for alt in "${alts[@]}"; do apt_available "$alt" && { echo "$alt"; return; }; done
    echo "${w%%|*}"
}

# what these package names come to: Debian packages (APT_DEBS), tools to build (APT_SRCS), Flathub
# apps (APT_FLATPAKS); what it can't have at all (APT_NONE)
apt_split() {
    APT_DEBS=(); APT_SRCS=(); APT_FLATPAKS=(); APT_NONE=()
    local p spec w
    for p in "$@"; do
        spec="$(apt_spec "$p")"
        case "$spec" in
            "" | unknown:*) ;;
            none) APT_NONE+=("$p") ;;
            src:*) APT_SRCS+=("${spec#src:}") ;;
            flatpak:*) APT_FLATPAKS+=("${spec#flatpak:}") ;;
            *)
                for w in $spec; do
                    apt_word_installed "$w" && continue
                    w="$(apt_pick "$w")"
                    [[ " ${APT_DEBS[*]} " == *" $w "* ]] || APT_DEBS+=("$w")
                done
                ;;
        esac
    done
}

# --- apt itself -----------------------------------------------------------------------------------
# (to stderr: what apt itself says is often sent nowhere (>/dev/null), and the reason went with it: a
# tool "failed to install" without a word)
apt_warn() { echo -e "\e[33m[ WARN ]\e[0m $*" >&2; }

# is another program (Software's updater, unattended-upgrades, apt in another terminal) at the
# packages now? By the kernel's list of locks: the lock files themselves are root's
apt_busy() {
    local f n
    for f in /var/lib/dpkg/lock-frontend /var/lib/dpkg/lock; do
        n="$(stat -c %i "$f" 2>/dev/null)" || continue
        grep -qE "^[0-9]+: [^>]*:$n [0-9]" /proc/locks 2>/dev/null && return 0
    done
    return 1
}
# waited for, five minutes at most. 1: still at it
apt_wait() {
    local n=0
    while apt_busy; do
        [ $n -gt 0 ] || echo "  Another program is installing packages (often the system's own updates): waiting for it to finish..."
        n=$((n + 1)); [ $n -le 150 ] || return 1
        sleep 2
    done
    return 0
}

# apt-get as root, no questions: a settings file you changed stays yours, nothing only recommended is
# brought in, no package is taken out, and another program at the packages is waited for. (needrestart
# would restart your services by itself when nobody answers it)
APT_OPTS=(-y -o DPkg::Lock::Timeout=300 -o Dpkg::Options::=--force-confdef -o Dpkg::Options::=--force-confold
    -o APT::Install-Recommends=false -o Dpkg::Use-Pty=false)
apt_run() {
    apt_wait || true
    sudo env DEBIAN_FRONTEND=noninteractive APT_LISTCHANGES_FRONTEND=none NEEDRESTART_SUSPEND=1 \
        apt-get "${APT_OPTS[@]}" --no-remove "$@"
}

# the package lists fetched anew. Their lock isn't one apt waits for by itself. 1: they couldn't be
apt_update() {
    local n log rc
    log="$(mktemp)" || return 1
    for n in 1 2 3 4 5 6 7 8 9 10 11 12; do
        sudo env LC_ALL=C apt-get update >"$log" 2>&1; rc=$?
        [ $rc -ne 0 ] && grep -q 'Could not get lock' "$log" || break
        [ $n -gt 1 ] || echo "  Another program is reading the package lists: waiting for it..."
        sleep 5
    done
    grep -E '^(E|W):' "$log" | sed 's/^/  /' | head -n 8
    rm -f "$log"
    apt_avail_forget
    return $rc
}

# this release's backports, when they're switched on here and something installed came from them
# (Debian 13's Hyprland does, with a newer Wayland, Mesa and xkbcommon). apt takes nothing else from
# there by itself, so a library's build files came from the release, didn't fit the newer library, and
# nothing that needs building (satty, Bedrock) could be
apt_backports() {
    local code
    code="$(sed -n 's/^VERSION_CODENAME=//p' "$OS_RELEASE" 2>/dev/null | tr -d "\"'")"
    [ -n "$code" ] || return 1
    dpkg-query -W -f='${db:Status-Status} ${Version}\n' 2>/dev/null | grep -q '^installed .*~bpo' || return 1
    LC_ALL=C apt-cache policy 2>/dev/null | grep -q "[ ,]a=[a-z]*-backports,n=$code-backports" || return 1
    echo "$code-backports"
}
# (-t THAT: only for an install that doesn't work out without it)
APT_FROM=()

# would these go in without taking anything out? (a try that changes nothing.) APT_WHY: why not
APT_WHY=""
apt_try() {
    local out rc gone
    out="$(LC_ALL=C apt-get -s "${APT_OPTS[@]}" "${APT_FROM[@]}" install "$@" 2>&1)"; rc=$?
    gone="$(sed -n 's/^Remv \([^ ]*\).*/\1/p' <<< "$out" | sort -u | tr '\n' ' ')"
    APT_WHY=""
    if [ -n "$gone" ]; then APT_WHY="it would take out: ${gone% }"; return 1; fi
    [ $rc -eq 0 ] && return 0
    APT_WHY="$(sed -n -e 's/^E: //p' -e 's/^ \([^ ].* : .*\)/\1/p' <<< "$out" | head -n 2 | tr '\n' ' ')"
    return 1
}

# all of them in one go. A name that isn't there, or one that would take another package out, stops
# apt as a whole: those are left out first, each with its reason, so the rest still goes in. 1: not all
apt_install() {
    local p rc=0 keep=() safe=() from fits=true
    local APT_FROM=()
    for p in "$@"; do
        apt_deb_installed "$p" && continue
        if apt_available "$p"; then keep+=("$p"); else apt_warn "$p isn't in $(apt_distro)'s repositories here"; rc=1; fi
    done
    [ ${#keep[@]} -gt 0 ] || return $rc
    apt_try "${keep[@]}" || fits=false
    if [ $fits = false ] && from="$(apt_backports)"; then
        APT_FROM=(-t "$from")
        if apt_try "${keep[@]}"; then fits=true; else APT_FROM=(); fi
    fi
    if [ $fits = false ]; then
        for p in "${keep[@]}"; do
            if apt_try "${safe[@]}" "$p"; then safe+=("$p"); else apt_warn "$p isn't installed: $APT_WHY"; rc=1; fi
        done
        keep=("${safe[@]}")
        [ ${#keep[@]} -gt 0 ] || return 1
    fi
    apt_run "${APT_FROM[@]}" install "${keep[@]}" && return $rc
    # (a download that broke off, a package whose own setup failed: each on its own)
    [ ${#keep[@]} -gt 1 ] || return 1
    for p in "${keep[@]}"; do
        apt_deb_installed "$p" && continue
        apt_run "${APT_FROM[@]}" install "$p" || { apt_warn "couldn't install $p"; rc=1; }
    done
    return $rc
}

# --- is this system ready for it? ------------------------------------------------------------------
apt_stop() { printf '\n\e[31m[ ERROR ]\e[0m %s\n' "$1" >&2; exit 1; }

# sudo there, and yours to use? A Debian installed with a password for root has it for nobody, often
# without the program itself. How to change that is said: it's root's to do
apt_sudo_ready() {
    local me a=""
    [ "$(id -u)" -ne 0 ] || return 0
    me="$(id -un)"
    command -v sudo >/dev/null 2>&1 || apt_stop "Monolith installs its packages with sudo, which isn't here (Debian leaves it out when root gets a password). Set it up once, as root:
  su -
  apt install sudo
  /usr/sbin/usermod -aG sudo $me
  exit
Then log out and in again, and run this again."
    [[ " $(id -nG) " =~ \ (sudo|admin|wheel|root)\  ]] && return 0
    sudo -n true 2>/dev/null && return 0
    if getent group sudo | cut -d: -f4 | tr ',' '\n' | grep -qxF -- "$me"; then
        apt_stop "You were given sudo ($me is in the group sudo), but not yet in this session: log out and in again, then run this again."
    fi
    printf '\n\e[33m[ WARN ]\e[0m %s\n' "$me isn't in the group sudo, so sudo will probably refuse. To be allowed, once, as root:
  su -
  /usr/sbin/usermod -aG sudo $me
  exit
Then log out and in again, and run this again."
    { : < /dev/tty; } 2>/dev/null || apt_stop "Nothing was changed."
    printf 'You have sudo another way (a rule of your own)? Go on anyway? [y/N] '
    read -r a < /dev/tty || exit 1
    case "$a" in [Yy]*) return 0 ;; esac
    echo "Nothing was changed."
    exit 0
}

# packages left half installed (a power cut, a closed terminal), or some that miss what they need:
# apt does nothing before that's put right, and what it would do to do so is yours to see
apt_whole() {
    local out
    apt_wait || apt_stop "Another program has been installing packages for five minutes. Let it finish (or restart the PC), then run this again."
    if compgen -G '/var/lib/dpkg/updates/[0-9]*' >/dev/null || [ -n "$(dpkg --audit 2>/dev/null)" ]; then
        dpkg --audit 2>/dev/null | head -n 12 >&2
        apt_stop "An earlier install of packages was interrupted, and apt installs nothing until it's finished. Finish it, look at what it says, then run this again:
  sudo dpkg --configure -a"
    fi
    out="$(LC_ALL=C apt-get -s -o APT::Install-Recommends=false install 2>&1)" && return 0
    grep -q 'Unmet dependencies' <<< "$out" || return 0
    sed -n '/unmet dependencies/,$p' <<< "$out" | head -n 8 >&2
    apt_stop "Some installed packages miss what they need, and apt installs nothing until that's put right. This shows what it would do and asks first; then run this again:
  sudo apt --fix-broken install"
}

pm_prepare_repos() {
    local p missing=()
    apt_sudo_ready
    apt_whole
    # (the lists: fetched when there are none, or when the menus' own tools have to be installed; else
    # once your choices are made, pm_prepare_desktop)
    mapfile -t missing < <(bootstrap_missing)
    if ! apt_lists_here || [ ${#missing[@]} -gt 0 ]; then
        echo "  Fetching the package lists (apt update)..."
        apt_update || true
    fi
    apt_available dpkg || true
    # (installed from a disc and never told about Debian's servers: the disc has none of the desktop)
    # (two a desktop from the disc doesn't have itself: installed counts as known)
    if apt_lists_here; then for p in cliphist grim; do apt_available "$p" && return 0; done; fi
    apt_stop "apt here doesn't know the packages Monolith needs: Debian's own repository isn't among its sources (a Debian installed from its disc, without a network mirror), or it couldn't be reached. Check /etc/apt/sources.list (or sources.list.d): a line like this has to be in it, then run 'sudo apt update' and this again:
  deb http://deb.debian.org/debian $(sed -n 's/^VERSION_CODENAME=//p' "$OS_RELEASE") main"
}
# (at the start of the install)
pm_prepare_desktop() {
    apt_update || apt_warn "The package lists couldn't be brought up to date (why is above): going on with the ones here"
    apt_firmware_hint
}
# the graphics card's own firmware, which Debian keeps apart from the rest (non-free-firmware) and its
# installer puts in: without it an AMD or a newer Intel card draws slowly or not at all. Only said
APT_FIRMWARE_DIR="${MONOLITH_FIRMWARE_DIR:-/lib/firmware}"
apt_firmware_hint() {
    local id dir pkg
    # (Ubuntu's comes with its kernel)
    grep -qs '^ID=ubuntu' "$OS_RELEASE" && return 0
    while read -r id; do
        case "$id" in
            1002) dir=amdgpu pkg=firmware-amd-graphics ;;
            8086) dir=i915 pkg=firmware-intel-graphics ;;
            10de) [ -d /proc/driver/nvidia ] && continue; dir=nvidia pkg=firmware-nvidia-graphics ;;
            *) continue ;;
        esac
        compgen -G "$APT_FIRMWARE_DIR/$dir/*" >/dev/null && continue
        install_warn "$(T "Your graphics card's firmware ({}) isn't installed, so it may draw slowly or not at all. It's in Debian's non-free-firmware part: add that word after main in apt's sources (/etc/apt/sources.list, or debian.sources in sources.list.d), then: {}" "$pkg" "sudo apt update && sudo apt install $pkg")"
    done < <(lspci -n 2>/dev/null | sed -n 's/^[^ ]* 03[0-9a-f]*: \([0-9a-f]*\):.*/\1/p' | sort -u)
}

pm_bootstrap_install() {
    local p
    for p in "$@"; do pm_has_pkg "$p" || apt_warn "$p isn't in the package map (apt-map.txt): not installed"; done
    apt_split "$@"
    apt_install "${APT_DEBS[@]}"
}

# no AUR helper here
pm_bootstrap_helper() { return 0; }

# everything brought up to date, short of what would take a package out (`apt full-upgrade`'s job: yours)
pm_full_upgrade() {
    echo -e "\n\e[36m[ INFO ]\e[0m $(t "installer.deps.syncing" "cmd=apt upgrade")"
    apt_run --with-new-pkgs upgrade || true
}

# --- installing -----------------------------------------------------------------------------------
# everything apt installs in one go, then what's built and what comes from Flathub.
# PM_BATCH_LEFT: what's still missing
PM_BATCH_LEFT=()
pm_install_batch() {
    apt_split "$@"
    local srcs=("${APT_SRCS[@]}") flatpaks=("${APT_FLATPAKS[@]}") s
    if [ ${#APT_DEBS[@]} -gt 0 ]; then
        echo -e "\e[36m[ INFO ]\e[0m Installing ${#APT_DEBS[@]} packages with apt\n"
        apt_install "${APT_DEBS[@]}" || true
    fi
    for s in "${APT_NONE[@]}"; do apt_warn "$s isn't available for $(apt_distro)"; done
    for s in "${srcs[@]}"; do apt_src_installed "$s" || apt_build_src "$s" "${SAFE_JOBS:-2}" || true; done
    for s in "${flatpaks[@]}"; do apt_flatpak "$s" || true; done
    # (what there's no package for was said above, once: not tried again and called a failure)
    local left=() p
    for p in $(pm_missing_pkgs "$@"); do [ "$(apt_spec "$p")" = none ] || left+=("$p"); done
    PM_BATCH_LEFT=("${left[@]}")
}

pm_install_pkg() {
    local spec
    # (Rust: one that's there and too old isn't taken out for the newer one)
    spec="$(apt_spec "$1")"
    case "$spec" in
        "") return 0 ;;
        none) echo "$1 isn't available for $(apt_distro)"; return 1 ;;
        unknown:*) echo "No Debian package known for $1"; return 1 ;;
        src:*) apt_build_src "${spec#src:}" "${2:-2}" ;;
        flatpak:*) apt_flatpak "${spec#flatpak:}" ;;
        *) apt_split "$1"; apt_install "${APT_DEBS[@]}" && pm_is_installed "$1" ;;
    esac
}

# a Flathub app, for you (pm.sh)
apt_flatpak() {
    apt_flatpak_installed "$1" && return 0
    command -v flatpak &>/dev/null || apt_install flatpak || return 1
    pm_flatpak_user "$1"
}

# Rust there, but older than what's being built needs (1.N, $1: 89 for the shell and Bedrock, 95 for
# Strata and Vessel)? (Debian 13's own is 1.85, Ubuntu 26.04's 1.93.) 1: too old, and what to do
# is said: the newer one Debian packages takes the old one's place, which isn't done unasked
pm_rust_ready() {
    local min="${1:-89}" minor
    minor="$(cargo --version 2>/dev/null | sed -n 's/^cargo 1\.\([0-9]*\).*/\1/p')"
    [ -n "$minor" ] && [ "$minor" -lt "$min" ] || return 0
    echo "  Rust here is 1.$minor; building this needs 1.$min or newer."
    if apt_deb_installed cargo && apt_available cargo-web; then
        echo "  Debian packages a newer one, which takes its place. To switch, then run this again: sudo apt install rustc-web cargo-web"
    elif command -v rustup >/dev/null 2>&1; then echo "  To bring it up to date, then run this again: rustup update stable"
    else echo "  A newer one comes with rustup, which takes its place: sudo apt install rustup, then: rustup default stable"; fi
    return 1
}

# --- what Debian doesn't package, built from its source and put in /usr/local/bin ------------------
# (/usr/local/bin is on every PATH, niri's own spawns and the login screen's sessions too; the
# build itself runs as you, in ~/.cache)
apt_build_src() {
    local name="$1" jobs="${2:-2}" build root rc=1
    build="${XDG_CACHE_HOME:-$HOME/.cache}/monolith-src/$name"
    root="$build/root"
    rm -rf "$build" && mkdir -p "$root/bin" || return 1
    case "$name" in
        matugen | wl-clip-persist | wl-gammarelay-rs | satty)
            local deps=(gcc pkgconf) from=("$name") tag
            # (satty is a GTK 4 / libadwaita app drawing with OpenGL)
            [ "$name" = satty ] && deps+=(libgtk-4-dev libadwaita-1-dev libepoxy-dev libfontconfig-dev)
            # (wl-clip-persist isn't on crates.io: its newest release from GitHub)
            if [ "$name" = wl-clip-persist ]; then
                tag=$(git ls-remote --tags --refs https://github.com/Linus789/wl-clip-persist.git 2>/dev/null \
                    | sed -n 's|.*refs/tags/\(v[0-9][0-9.]*\)$|\1|p' | sort -V | tail -n 1)
                from=(--git https://github.com/Linus789/wl-clip-persist.git ${tag:+--tag "$tag"} wl-clip-persist)
            fi
            # (your own Rust, rustup's, when that's what is here: wmsrc.sh)
            apt_install "${deps[@]}" >/dev/null && wm_need_cargo || { rm -rf "$build"; return 1; }
            env CARGO_BUILD_JOBS="$jobs" CARGO_TARGET_DIR="$build/target" \
                cargo install --locked --root "$root" "${from[@]}" && rc=0
            ;;
        wooz)
            apt_install gcc git meson ninja-build pkgconf libwayland-dev libwayland-bin wayland-protocols >/dev/null || return 1
            git clone --depth 1 https://github.com/negrel/wooz.git "$build/src" \
                && meson setup "$build/build" "$build/src" --prefix "$root" --bindir bin --buildtype release \
                && ninja -C "$build/build" && ninja -C "$build/build" install && rc=0
            ;;
        mango | driftwm | umbriel | niri | xwayland-satellite)
            # (compositors, built in /usr/local with what they need: wmsrc.sh)
            rm -rf "$build"
            wm_build_src "$name" "$jobs"
            return
            ;;
        *) rm -rf "$build"; return 1 ;;
    esac
    [ $rc = 0 ] && [ -x "$root/bin/$name" ] && sudo install -m 755 "$root/bin/$name" "/usr/local/bin/$name" || rc=1
    rm -rf "$build"
    return $rc
}

# Taking out another login manager: that package alone, and only when nothing else needs it (dpkg
# refuses then; switched off is enough). Its settings stay
pm_remove_pkg() {
    local spec w
    spec="$(apt_spec "$1")"
    case "$spec" in "" | none | unknown:* | src:* | flatpak:*) return 0 ;; esac
    for w in $spec; do
        w="${w%%|*}"
        apt_deb_installed "$w" && sudo env DEBIAN_FRONTEND=noninteractive dpkg -r "$w" >/dev/null 2>&1 || true
    done
}

# (a package another would conflict with: an AUR thing; nothing like it here)
pm_remove_conflicting_pkg() { return 0; }
