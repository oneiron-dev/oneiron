# SPDX-License-Identifier: Apache-2.0
# Sourced (`source ./record_paths.sh`, after the `cd` to the package root) by the scripts that
# write records for hand-in. A record names a file inside its record folder by its path relative
# to that folder, and a file outside it by its file name, size and SHA-256: never by an absolute
# path, which would name the home directory the package was built in.
#   record_paths_init FOLDER  remember the record folder (it must exist), the package root ($PWD)
#                             and $HOME, each also in its physical form, for redact_paths.
#   redact_paths              copy standard input to standard output line by line, writing the
#                             record folder as <run>, the package root as <package> and the home
#                             directory as <home> (longest prefix first, whole path components only).
#                             Every tool output copied into a record goes through it.
#   digest_by_name FILE...    "<sha256>  <file name>" lines (the shasum / sha256sum format).
#   otool_by_name FILE        `otool -L` of FILE, its first line naming the file by its name.
#   uname_without_host        `uname -a` with the host name written as <host>.
#   check_record_folder [--quiet] DIR
#                             run check_no_home_paths.py on DIR from inside DIR (so its listing
#                             names files relative to the record folder); fails on any finding.
# Bash 3.2 and the BSD userland of macOS: no GNU-only options.

record_paths_dir=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
record_path_prefixes=

# record_path_pair DIR TOKEN: print the absolute DIR and TOKEN, then the physical DIR and TOKEN
# when the physical form differs (a symbolic link on the way).
record_path_pair() {
    local dir=$1 token=$2 logical physical
    case $dir in
        /*) ;;
        *) dir=$PWD/$dir ;;
    esac
    logical=$(cd "$dir" 2>/dev/null && pwd) || logical=$dir
    physical=$(cd "$dir" 2>/dev/null && pwd -P) || physical=$logical
    printf '%s\n%s\n' "$logical" "$token"
    if [[ $physical != "$logical" ]]; then
        printf '%s\n%s\n' "$physical" "$token"
    fi
}

record_paths_init() {
    local folder=${1:?record folder}
    record_path_prefixes=$(
        record_path_pair "$folder" '<run>'
        record_path_pair "$PWD" '<package>'
        if [[ -n ${CARGO_HOME:-} && ${CARGO_HOME} != "${HOME:-}/.cargo" && ${CARGO_HOME} != "${HOME:-}" ]]; then
            record_path_pair "$CARGO_HOME" '<cargo-home>'
        fi
        if [[ -n ${CARGO_TARGET_DIR:-} && ${CARGO_TARGET_DIR} != "$PWD" && ${CARGO_TARGET_DIR} != "$PWD"/* ]]; then
            record_path_pair "$CARGO_TARGET_DIR" '<target>'
        fi
        if [[ -n ${HOME:-} ]]; then record_path_pair "$HOME" '<home>'; fi
    )
}

redact_paths() {
    RECORD_PATH_PREFIXES=$record_path_prefixes LC_ALL=C awk '
        # A prefix is replaced only as whole path components: the character before it may not
        # continue a file name, and the character after it must end the component.
        function name_char(c) { return c != "" && c ~ /[A-Za-z0-9._-]/ }
        function replace_prefix(s, p, t,    out, i, before, after) {
            out = ""
            while ((i = index(s, p)) > 0) {
                before = (i > 1) ? substr(s, i - 1, 1) : ""
                after = substr(s, i + length(p), 1)
                if (!name_char(before) && !name_char(after)) {
                    out = out substr(s, 1, i - 1) t
                } else {
                    out = out substr(s, 1, i - 1 + length(p))
                }
                s = substr(s, i + length(p))
            }
            return out s
        }
        BEGIN {
            n = split(ENVIRON["RECORD_PATH_PREFIXES"], raw, "\n")
            m = 0
            for (i = 1; i + 1 <= n; i += 2) {
                if (length(raw[i]) > 1) { m++; prefix[m] = raw[i]; token[m] = raw[i + 1] }
            }
            for (i = 2; i <= m; i++) {
                p = prefix[i]; t = token[i]
                for (k = i - 1; k >= 1 && length(prefix[k]) < length(p); k--) {
                    prefix[k + 1] = prefix[k]; token[k + 1] = token[k]
                }
                prefix[k + 1] = p; token[k + 1] = t
            }
        }
        {
            line = $0
            for (i = 1; i <= m; i++) line = replace_prefix(line, prefix[i], token[i])
            print line
            fflush()
        }'
}

record_sha256() {
    if [[ $(uname -s) == Darwin ]]; then shasum -a 256 "$@"; else sha256sum "$@"; fi
}

digest_by_name() {
    local file
    for file in "$@"; do
        (cd "$(dirname "$file")" && record_sha256 "$(basename "$file")")
    done
}

otool_by_name() {
    (cd "$(dirname "$1")" && otool -L "$(basename "$1")")
}

uname_without_host() {
    uname -a | awk -v host="$(uname -n)" '{ for (i = 1; i <= NF; i++) if ($i == host) $i = "<host>"; print }'
}

check_record_folder() {
    local checker=$record_paths_dir/check_no_home_paths.py
    if [[ ${1:-} == --quiet ]]; then
        (cd "${2:?record folder}" && python3 -I "$checker" --quiet .)
    else
        (cd "${1:?record folder}" && python3 -I "$checker" .)
    fi
}
