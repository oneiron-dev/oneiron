#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
r"""Reject records that name a user's home directory (the hand-in check).

Usage:
  python3 -I check_no_home_paths.py [--allow REGEX]... [--quiet] FILE-OR-DIRECTORY...
  python3 -I check_no_home_paths.py --self-test

Reads each file named and every regular file below each directory named as UTF-8 text, line
by line. Symbolic links found below a directory are not followed; their target text is checked
as one line. A file with a NUL byte in its first 8192 bytes is binary: it is skipped and listed
as skipped. Standard library only; writes nothing but its own standard output and error.

A finding is printed as `path:line:column: rule: matched text` (line and column count from 1;
the column counts characters). Rules, in the order that decides between two matches at the
same place:

  file-url-home      a URL whose scheme ends in file (file:, git+file:, any host form) and
                     whose path is one of the paths below
  home-variable      the value of HOME, when it is set and longer than one character
  passwd-home        the current user's home in the password database, same condition
  unix-user-home     /Users/<name> or /home/<name> as a whole path component, and lower-case
                     /users/<name> (a case-insensitive Mac volume) when <name> starts with a
                     letter or an underscore (so a numeric route such as /users/42 is not flagged)
  root-home          /root, /var/root or /private/var/root followed by a slash
  windows-user-home  <drive>:, Users and <name>, separated by \ or / or the JSON-escaped \\
  tilde-home         a path token that starts with a tilde and a slash, or with a tilde, a
                     user name and a slash

A path match must start a path: the character before it may not be a letter, a digit or one
of the characters . _ - + @ % ~ / \ (the literal home values may follow a slash, as in a file:
URL). The JSON-escaped separator \/ counts as a slash. Not flagged: the bare words /home and
/Users, the path-remap tokens (/builder, /src, /cargo), placeholders such as <name> or $USER,
/Users/Shared (in any letter case), the Windows Public and Default profiles, and anything
inside a URL of another scheme (https://example.com plus a home-like path is a web address, not a
local path). A URL ends at white space or at one of , ; " ' ) > < and the backtick, so a home
path joined to a URL by such a character is still found. A path split across two lines is not
detected: each line is checked on its own.

Exit status: 0 when clean, 1 on any finding, 2 on a usage or read error (an error wins over a
finding, because the check did not read everything).
"""
import argparse
import io
import os
import re
import stat
import sys

SNIFF_BYTES = 8192

# Characters that continue a path or a word: a match may not start right after one of them.
PATH_CHAR_BEFORE = r"(?<![\w.~%+@\\/-])"
# One user-name path component, taken whole (the negative look-ahead forbids a partial name).
NAME = r"(?P<name>[\w.@+-]+)(?![\w.@+-])"
SLASH = r"\\?/"  # a slash, or the JSON-escaped form backslash-slash
WINDOWS_SEPARATOR = r"(?:\\\\|\\|/)"  # JSON-escaped backslash pair, backslash, or slash

UNIX_HOME_AT = SLASH + r"(?P<root>Users|users|home)" + SLASH + NAME
ROOT_HOME_AT = r"(?:(?:" + SLASH + r"private)?" + SLASH + r"var)?" + SLASH + r"root" + SLASH
WINDOWS_HOME_AT = r"[A-Za-z]:" + WINDOWS_SEPARATOR + r"Users" + WINDOWS_SEPARATOR + NAME

UNIX_HOME = re.compile(PATH_CHAR_BEFORE + UNIX_HOME_AT)
ROOT_HOME = re.compile(PATH_CHAR_BEFORE + ROOT_HOME_AT)
WINDOWS_HOME = re.compile(r"(?<![A-Za-z0-9])" + WINDOWS_HOME_AT, re.IGNORECASE)
TILDE_HOME = re.compile(r"(?:^|(?<=[\s\"'`=:(\[{,;|<>]))~(?:[A-Za-z_][\w.-]*)?" + SLASH)

# A scheme that ends in file: file:, git+file:, svn+file: and the like.
FILE_URL = re.compile(r"(?<![A-Za-z0-9+.-])(?:[A-Za-z][A-Za-z0-9+.-]*)?file:(?://[^/\\\s\"'<>`]*)?", re.IGNORECASE)
FILE_URL_UNIX = re.compile(UNIX_HOME_AT)
FILE_URL_ROOT = re.compile(ROOT_HOME_AT)
FILE_URL_WINDOWS = re.compile(r"/?" + WINDOWS_HOME_AT, re.IGNORECASE)
# A URL of any scheme of two or more characters (one letter before a colon is a drive). It ends
# at white space or at one of , ; " ' ) > < and the backtick.
URL = re.compile(r"(?<![A-Za-z0-9+.-])(?P<scheme>[A-Za-z][A-Za-z0-9+.-]+)://[^\s,;\"')<>`]*")

NAME_CHAR = re.compile(r"[\w.@+-]")
DRIVE_BEFORE = re.compile(r"(?<![A-Za-z0-9])[A-Za-z]:$")
LITERAL_CHAR_BEFORE = re.compile(r"[\w.~%+@-]")

PRIORITY = {
    "file-url-home": 0,
    "home-variable": 1,
    "passwd-home": 2,
    "unix-user-home": 3,
    "root-home": 4,
    "windows-user-home": 5,
    "tilde-home": 6,
}
# Profile folders under /Users or C:\Users that belong to no person (compared in lower case).
SHARED_PROFILES = {"users": {"shared"}, "windows": {"public", "default"}}
NAME_START = re.compile(r"[A-Za-z_]")


def name_is_a_user(root, name):
    if name in (".", ".."):
        return False
    # Lower-case /users/ is a home only on a case-insensitive volume; a user name starts with a
    # letter or an underscore, so a numeric route such as /users/42 is not one.
    if root == "users" and not NAME_START.match(name):
        return False
    return name.lower() not in SHARED_PROFILES.get(root.lower(), set())


def home_values(environ, passwd_home):
    """The literal home values of this machine: (rule, value) pairs, longest first."""
    values = []
    for rule, raw in (("home-variable", environ.get("HOME")), ("passwd-home", passwd_home)):
        if not raw or len(raw) <= 1:
            continue
        forms = {raw.rstrip("/") or raw}
        try:
            forms.add(os.path.realpath(raw).rstrip("/") or "/")
        except (OSError, ValueError):
            pass
        for form in sorted(forms):
            if len(form) > 1:
                values.append((rule, form))
                values.append((rule, form.replace("/", "\\/")))
    values.sort(key=lambda pair: (-len(pair[1]), PRIORITY[pair[0]]))
    return values


def lookup_passwd_home():
    try:
        import pwd
        return pwd.getpwuid(os.getuid()).pw_dir
    except (ImportError, KeyError, AttributeError, OSError):
        return None


class Checker:
    def __init__(self, homes, allow):
        self.homes = homes
        self.allow = allow

    def _literal_home_at(self, line, pos):
        for rule, value in self.homes:
            if line.startswith(value, pos):
                end = pos + len(value)
                if end == len(line) or not NAME_CHAR.match(line[end]):
                    return rule, end
        return None

    def _file_url_home_end(self, line, pos):
        """End of the home path that starts the path of a file: URL at pos, or None."""
        ends = []
        literal = self._literal_home_at(line, pos)
        if literal:
            ends.append(literal[1])
        hit = FILE_URL_UNIX.match(line, pos)
        if hit and name_is_a_user(hit.group("root"), hit.group("name")):
            ends.append(hit.end())
        hit = FILE_URL_ROOT.match(line, pos)
        if hit:
            ends.append(hit.end())
        hit = FILE_URL_WINDOWS.match(line, pos)
        if hit and name_is_a_user("windows", hit.group("name")):
            ends.append(hit.end())
        return max(ends) if ends else None

    def line_findings(self, line):
        """Findings of one line: (column from 1, rule, matched text), left to right."""
        excluded = [m.span() for m in URL.finditer(line) if not m.group("scheme").lower().endswith("file")]

        def outside_urls(start):
            return not any(a <= start < b for a, b in excluded)

        candidates = []
        for m in FILE_URL.finditer(line):
            end = self._file_url_home_end(line, m.end())
            if end is not None:
                candidates.append((m.start(), PRIORITY["file-url-home"], end, "file-url-home"))
        for rule, value in self.homes:
            pos = line.find(value)
            while pos >= 0:
                before_ok = pos == 0 or not LITERAL_CHAR_BEFORE.match(line[pos - 1])
                end = pos + len(value)
                after_ok = end == len(line) or not NAME_CHAR.match(line[end])
                if before_ok and after_ok:
                    candidates.append((pos, PRIORITY[rule], end, rule))
                pos = line.find(value, pos + 1)
        for m in UNIX_HOME.finditer(line):
            # After a drive letter and a colon the path is a Windows one: its rule decides.
            if DRIVE_BEFORE.search(line, 0, m.start()):
                continue
            if name_is_a_user(m.group("root"), m.group("name")):
                candidates.append((m.start(), PRIORITY["unix-user-home"], m.end(), "unix-user-home"))
        for m in ROOT_HOME.finditer(line):
            candidates.append((m.start(), PRIORITY["root-home"], m.end(), "root-home"))
        for m in WINDOWS_HOME.finditer(line):
            if name_is_a_user("windows", m.group("name")):
                candidates.append((m.start(), PRIORITY["windows-user-home"], m.end(), "windows-user-home"))
        for m in TILDE_HOME.finditer(line):
            candidates.append((m.start(), PRIORITY["tilde-home"], m.end(), "tilde-home"))

        found = []
        covered_until = -1
        for start, _priority, end, rule in sorted(candidates):
            if start < covered_until or not outside_urls(start):
                continue
            covered_until = end
            text = line[start:end]
            if any(pattern.search(text) for pattern in self.allow):
                continue
            found.append((start + 1, rule, text))
        return found


def walk(arg, errors):
    """Yield (kind, path) for an argument: kind is file, link or special."""
    try:
        st = os.stat(arg)
    except OSError as e:
        errors.append("%s: error: %s" % (arg, e.strerror or e))
        return
    if stat.S_ISREG(st.st_mode):
        yield "file", arg
        return
    if not stat.S_ISDIR(st.st_mode):
        yield "special", arg
        return

    def onerror(e):
        errors.append("%s: error: %s" % (e.filename or arg, e.strerror or e))

    for root, dirs, files in os.walk(arg, onerror=onerror):
        dirs.sort()
        files.sort()
        for d in list(dirs):
            path = os.path.join(root, d)
            if os.path.islink(path):
                dirs.remove(d)
                yield "link", path
        for f in files:
            path = os.path.join(root, f)
            try:
                mode = os.lstat(path).st_mode
            except OSError as e:
                errors.append("%s: error: %s" % (path, e.strerror or e))
                continue
            if stat.S_ISLNK(mode):
                yield "link", path
            elif stat.S_ISREG(mode):
                yield "file", path
            else:
                yield "special", path


def check_paths(args, checker, out, err, quiet):
    errors = []
    findings = 0
    files_with_findings = 0
    text_files = 0
    binary_files = 0
    other_skipped = 0

    def report(path, lineno, line):
        hits = checker.line_findings(line)
        for column, rule, text in hits:
            out.write("%s:%d:%d: %s: %s\n" % (path, lineno, column, rule, text))
        return len(hits)

    for arg in args:
        for kind, path in walk(arg, errors):
            if kind == "special":
                other_skipped += 1
                if not quiet:
                    out.write("%s: skipped: not a regular file\n" % path)
                continue
            if kind == "link":
                try:
                    target = os.readlink(path)
                except OSError as e:
                    errors.append("%s: error: %s" % (path, e.strerror or e))
                    continue
                other_skipped += 1
                if not quiet:
                    out.write("%s: skipped: symbolic link not followed (its target text is checked)\n" % path)
                n = report(path, 1, target)
                findings += n
                files_with_findings += 1 if n else 0
                continue
            try:
                with open(path, "rb") as f:
                    head = f.read(SNIFF_BYTES)
                if b"\0" in head:
                    binary_files += 1
                    if not quiet:
                        out.write("%s: skipped: binary file (NUL byte in the first %d bytes)\n" % (path, SNIFF_BYTES))
                    continue
                n = 0
                with io.open(path, "r", encoding="utf-8", errors="replace", newline="") as f:
                    for lineno, line in enumerate(f, 1):
                        n += report(path, lineno, line.rstrip("\r\n"))
                text_files += 1
                findings += n
                files_with_findings += 1 if n else 0
            except OSError as e:
                errors.append("%s: error: %s" % (path, e.strerror or e))
    for line in errors:
        err.write(line + "\n")
    if not quiet:
        out.write(
            "check_no_home_paths: %d finding%s in %d file%s; %d text file%s checked, "
            "%d binary file%s skipped, %d other entr%s skipped, %d read error%s\n"
            % (findings, "" if findings == 1 else "s", files_with_findings, "" if files_with_findings == 1 else "s",
               text_files, "" if text_files == 1 else "s", binary_files, "" if binary_files == 1 else "s",
               other_skipped, "y" if other_skipped == 1 else "ies", len(errors), "" if len(errors) == 1 else "s"))
    if errors:
        return 2
    return 1 if findings else 0


class UsageError(Exception):
    pass


class ArgumentParser(argparse.ArgumentParser):
    def error(self, message):
        raise UsageError(message)


def main(argv=None, out=None, err=None, environ=None, passwd_home=lookup_passwd_home):
    out = out or sys.stdout
    err = err or sys.stderr
    environ = os.environ if environ is None else environ
    parser = ArgumentParser(
        prog="check_no_home_paths.py",
        description="Reject records that name a user's home directory. Exit 0 clean, 1 findings, 2 usage or read error.")
    parser.add_argument("paths", nargs="*", metavar="FILE-OR-DIRECTORY")
    parser.add_argument("--allow", action="append", default=[], metavar="REGEX",
                        help="drop a finding whose matched text this regular expression finds (repeatable; for a deliberate fixture)")
    parser.add_argument("--quiet", action="store_true", help="print only findings and errors")
    parser.add_argument("--self-test", action="store_true", help="run the built-in unit tests")
    try:
        args = parser.parse_args(argv)
        if args.self_test and args.paths:
            raise UsageError("--self-test takes no paths")
        if not args.self_test and not args.paths:
            raise UsageError("name at least one file or directory")
        allow = []
        for pattern in args.allow:
            try:
                allow.append(re.compile(pattern))
            except re.error as e:
                raise UsageError("--allow %r: %s" % (pattern, e))
    except UsageError as e:
        err.write(parser.format_usage())
        err.write("check_no_home_paths.py: error: %s\n" % e)
        return 2
    if args.self_test:
        return run_self_test(err)
    checker = Checker(home_values(environ, passwd_home() if callable(passwd_home) else passwd_home), allow)
    return check_paths(args.paths, checker, out, err, args.quiet)


# ---------------------------------------------------------------------------------------------
# Built-in unit tests (--self-test). Home-like strings are joined at run time from pieces so
# that this file itself passes the check.

def run_self_test(err):
    import shutil
    import tempfile
    import unittest

    def j(*parts):
        return "".join(parts)

    USERS = j("/", "Users")
    HOMES = j("/", "home")
    ROOT = j("/", "root", "/")
    VAR_ROOT = j("/var", "/", "root", "/")
    TILDE = j("~", "/")
    BS = "\\"
    WIN = j("C:", "/Users")  # the drive, a slash and Users
    LOWER_USERS = j("/", "users")
    PRIVATE_ROOT = j("/private/var", "/", "root", "/")
    FAKE_HOME = "/opt/neon-check-home"
    FAKE_PASSWD = "/srv/neon-check-passwd"

    def checker(allow=(), home=FAKE_HOME, passwd=FAKE_PASSWD):
        env = {"HOME": home} if home is not None else {}
        return Checker(home_values(env, passwd), [re.compile(a) for a in allow])

    def rules(line, **kw):
        return [(col, rule, text) for col, rule, text in checker(**kw).line_findings(line)]

    class Rules(unittest.TestCase):
        def assertFinds(self, line, rule, text, column=None, **kw):
            got = rules(line, **kw)
            self.assertTrue(any(r == rule and t == text and (column is None or c == column) for c, r, t in got),
                            "%r: wanted %s %r at %s, got %r" % (line, rule, text, column, got))

        def assertClean(self, line, **kw):
            self.assertEqual(rules(line, **kw), [], repr(line))

        def test_unix_user_home(self):
            self.assertFinds(USERS + "/alice/code/x", "unix-user-home", USERS + "/alice", 1)
            self.assertFinds('"binary": "' + HOMES + '/bob/t/neon-decode"', "unix-user-home", HOMES + "/bob", 12)
            self.assertFinds("HOME=" + HOMES + "/bob", "unix-user-home", HOMES + "/bob", 6)
            self.assertFinds("PATH=/usr/bin:" + HOMES + "/bob/bin", "unix-user-home", HOMES + "/bob")
            self.assertFinds("--remap-path-prefix=" + USERS + "/x.y=/builder", "unix-user-home", USERS + "/x.y")
            self.assertFinds("(" + HOMES + "/runner/work)", "unix-user-home", HOMES + "/runner")
            for clean in ["/home", "/Users", "the /home and /Users folders", HOMES + "/", HOMES + "//x",
                          HOMES + "/<name>/", HOMES + "/$USER/x", USERS + "/${USER}/x", "/mnt" + HOMES + "/bob/x",
                          "x" + HOMES + "/bob", "/homes/bob/x", USERS + "/Shared/x", HOMES + "/./x", HOMES + "/../x",
                          "/builder/x", "/src/main.rs", "/cargo/registry/src", "<home>/x", "<package>/target",
                          "target/release/neon-decode", "/proc/self/exe"]:
                self.assertClean(clean)

        def test_lower_case_users(self):
            self.assertFinds(LOWER_USERS + "/alice/x", "unix-user-home", LOWER_USERS + "/alice", 1)
            self.assertFinds("cd " + LOWER_USERS + "/_svc/x", "unix-user-home", LOWER_USERS + "/_svc", 4)
            for clean in [LOWER_USERS + "/42/posts", "GET " + LOWER_USERS + "/42 200", LOWER_USERS + "/shared/x",
                          USERS + "/shared/x", LOWER_USERS + "/", "/api" + LOWER_USERS + "/alice",
                          "https://example.com" + LOWER_USERS + "/alice", "https://example.com" + LOWER_USERS + "/alice/repos"]:
                self.assertClean(clean)

        def test_json_escaped_unix(self):
            self.assertFinds('"' + BS + HOMES + BS + "/bob" + BS + '/x"', "unix-user-home", BS + HOMES + BS + "/bob", 2)

        def test_root_home(self):
            self.assertFinds(ROOT + ".cargo/registry", "root-home", ROOT, 1)
            self.assertFinds("x " + VAR_ROOT + "Library", "root-home", VAR_ROOT, 3)
            self.assertFinds('"' + ROOT + '"', "root-home", ROOT)
            self.assertFinds(PRIVATE_ROOT + "Library", "root-home", PRIVATE_ROOT, 1)
            self.assertFinds("x=" + PRIVATE_ROOT, "root-home", PRIVATE_ROOT, 3)
            for clean in ["/root", "the /root folder", "/rootfs/x", "/mnt" + ROOT + "x", "/var/rooted/x",
                          "root:xnu-11215/RELEASE_ARM64", "/private/var/rooted/x", "/private/var", "/mnt/private/var/tmp"]:
                self.assertClean(clean)

        def test_windows_user_home(self):
            self.assertFinds("C:" + BS + "Users" + BS + "alice" + BS + "x", "windows-user-home", "C:" + BS + "Users" + BS + "alice", 1)
            self.assertFinds(WIN + "/alice/x", "windows-user-home", WIN + "/alice", 1)
            self.assertFinds("d:" + BS + "users" + BS + "Bob", "windows-user-home", "d:" + BS + "users" + BS + "Bob")
            esc = BS + BS
            self.assertFinds('"C:' + esc + "Users" + esc + "alice" + esc + 'x"', "windows-user-home",
                             "C:" + esc + "Users" + esc + "alice", 2)
            for clean in ["C:" + BS + "Users" + BS + "Public" + BS + "x", WIN + "/Default/x", "C:" + BS + "Users" + BS,
                          "C:" + BS + "Users" + BS + "<name>" + BS, "C:" + BS + "Program Files" + BS + "x",
                          ]:
                self.assertClean(clean)
            # Not a drive: the Windows rule stays silent and the slash path after the colon is a Unix one.
            self.assertEqual([r for _, r, _ in rules("X" + WIN + "/alice/x")], ["unix-user-home"])

        def test_file_url_home(self):
            self.assertFinds("see file://" + HOMES + "/alice/x", "file-url-home", "file://" + HOMES + "/alice", 5)
            self.assertFinds("file://" + USERS + "/alice/x", "file-url-home", "file://" + USERS + "/alice", 1)
            self.assertFinds("file://localhost" + HOMES + "/alice/", "file-url-home", "file://localhost" + HOMES + "/alice")
            self.assertFinds("file:///" + WIN + "/alice/x", "file-url-home", "file:///" + WIN + "/alice")
            self.assertFinds("FILE://" + ROOT + "x", "file-url-home", "FILE://" + ROOT)
            self.assertFinds("file:" + HOMES + "/alice/x", "file-url-home", "file:" + HOMES + "/alice")
            self.assertFinds("file://" + FAKE_HOME + "/x", "file-url-home", "file://" + FAKE_HOME)
            # A compound scheme that ends in file is a local file URL too.
            self.assertFinds("git+file://" + USERS + "/alice/x", "file-url-home", "git+file://" + USERS + "/alice", 1)
            self.assertFinds("url = svn+FILE://" + HOMES + "/bob/repo", "file-url-home", "svn+FILE://" + HOMES + "/bob", 7)
            self.assertFinds("file://" + PRIVATE_ROOT + "x", "file-url-home", "file://" + PRIVATE_ROOT)
            for clean in ["file:///etc/hosts", "file:///tmp/x", "file://" + USERS + "/Shared/x", "profile:/x",
                          "git+file:///srv/repo.git"]:
                self.assertClean(clean)

        def test_tilde_home(self):
            self.assertFinds(TILDE + "notes", "tilde-home", TILDE, 1)
            self.assertFinds("cd " + TILDE + "x", "tilde-home", TILDE, 4)
            self.assertFinds('"' + TILDE + 'x"', "tilde-home", TILDE, 2)
            self.assertFinds("--dir=" + TILDE + "x", "tilde-home", TILDE)
            self.assertFinds("PATH=a:" + TILDE + "bin", "tilde-home", TILDE)
            self.assertFinds("~alice" + "/x", "tilde-home", "~alice" + "/", 1)
            for clean in ["~", "cd ~", "a" + TILDE + "x", "https://example.com/~alice/x", "~+/x", "~1/x",
                          "~<name>/x", "x = ~v;", "tilde~caret^", "3.41.3~3/RELEASE"]:
                self.assertClean(clean)

        def test_home_variable_and_passwd(self):
            self.assertFinds(FAKE_HOME + "/records/a.json", "home-variable", FAKE_HOME, 1)
            self.assertFinds('"' + FAKE_HOME + '"', "home-variable", FAKE_HOME, 2)
            self.assertFinds("x=" + FAKE_PASSWD + "/y", "passwd-home", FAKE_PASSWD, 3)
            self.assertFinds("x " + FAKE_HOME.replace("/", BS + "/") + BS + "/y", "home-variable",
                             FAKE_HOME.replace("/", BS + "/"))
            for clean in [FAKE_HOME + "2/x", "/mnt" + FAKE_HOME + "/x", "a" + FAKE_HOME, FAKE_HOME + ".bak/x"]:
                self.assertClean(clean)
            # HOME unset, empty, or one character: no literal rule.
            self.assertClean("/x/y", home="/", passwd="")
            self.assertClean("/opt/z", home=None, passwd=None)
            self.assertEqual(home_values({"HOME": "/"}, "x"), [])
            # A trailing slash on HOME is ignored.
            self.assertFinds(FAKE_HOME + "/x", "home-variable", FAKE_HOME, home=FAKE_HOME + "/")
            # The home variable wins over the generic rule at the same place.
            got = rules(HOMES + "/carol/x", home=HOMES + "/carol")
            self.assertEqual(got, [(1, "home-variable", HOMES + "/carol")])

        def test_other_url_schemes_are_not_local_paths(self):
            for clean in ["https://example.com" + HOMES + "/x/y", "http://host" + USERS + "/alice/",
                          "ssh://bob@host" + HOMES + "/bob/x", "https://[::1]" + HOMES + "/x/",
                          "git+https://example.com" + ROOT + "x", "https://example.com" + FAKE_HOME + "/x"]:
                self.assertClean(clean)
            # A home path after a URL on the same line is still found.
            self.assertFinds("https://example.com/x " + HOMES + "/bob/y", "unix-user-home", HOMES + "/bob", 23)
            # A URL ends at punctuation: a home path joined to it with no space is outside it.
            for sep in [",", ";", '"', "'", ")", ">", "<", "`"]:
                self.assertFinds("https://a.b" + sep + USERS + "/alice/x", "unix-user-home", USERS + "/alice", 13)
            self.assertFinds("(see https://a.b)" + HOMES + "/bob/x", "unix-user-home", HOMES + "/bob", 18)
            # Brackets stay inside a URL (an IPv6 host), and so does a query.
            for clean in ["https://[::1]:8080" + HOMES + "/x/y", "https://a.b/p?q=" + HOMES + "/x/"]:
                self.assertClean(clean)

        def test_several_findings_and_columns(self):
            line = "a " + HOMES + "/bob/x b " + USERS + "/eve/y"
            self.assertEqual(rules(line), [(3, "unix-user-home", HOMES + "/bob"),
                                           (17, "unix-user-home", USERS + "/eve")])

        def test_split_line_is_not_detected(self):
            # Documented limit: each line is checked on its own.
            self.assertClean("/ho")
            self.assertClean("me/alice/x")

        def test_allow(self):
            self.assertClean(HOMES + "/neon-fixture/x", allow=["^" + HOMES + "/neon-fixture$"])
            self.assertFinds(HOMES + "/neon-other/x", "unix-user-home", HOMES + "/neon-other",
                             allow=["^" + HOMES + "/neon-fixture$"])

    class Files(unittest.TestCase):
        def setUp(self):
            self.dir = tempfile.mkdtemp(prefix="neon-check-self-test-")

        def tearDown(self):
            shutil.rmtree(self.dir, ignore_errors=True)

        def write(self, name, data):
            path = os.path.join(self.dir, name)
            os.makedirs(os.path.dirname(path), exist_ok=True)
            with open(path, "wb") as f:
                f.write(data)
            return path

        def run_main(self, argv):
            out, err = io.StringIO(), io.StringIO()
            status = main(argv, out, err, {"HOME": FAKE_HOME}, FAKE_PASSWD)
            return status, out.getvalue(), err.getvalue()

        def test_clean_exit_0(self):
            self.write("rec/build.txt", j("RUSTFLAGS=--remap-path-prefix=<package>=/src\n", "https://example.com", HOMES, "/x\n").encode())
            status, out, _ = self.run_main([os.path.join(self.dir, "rec")])
            self.assertEqual(status, 0, out)
            self.assertIn("0 findings in 0 files; 1 text file checked", out)

        def test_finding_exit_1_names_line_and_column(self):
            path = self.write("rec/sub/SUMMARY.json", ('{\n  "a": 1,\n  "binary": "' + HOMES + '/bob/neon-decode"\n}\n').encode())
            status, out, _ = self.run_main([os.path.join(self.dir, "rec")])
            self.assertEqual(status, 1, out)
            self.assertIn("%s:3:14: unix-user-home: %s/bob\n" % (path, HOMES), out)
            self.assertIn("1 finding in 1 file;", out)

        def test_binary_is_skipped_and_listed(self):
            path = self.write("rec/neon-decode", b"\x7fELF\0\0" + (HOMES + "/bob/x").encode())
            status, out, _ = self.run_main([os.path.join(self.dir, "rec")])
            self.assertEqual(status, 0, out)
            self.assertIn("%s: skipped: binary file" % path, out)
            self.assertIn("1 binary file skipped", out)

        def test_invalid_utf8_is_read_as_text(self):
            path = self.write("log.txt", b"\xff\xfe " + (HOMES + "/bob/x").encode() + b"\n")
            status, out, _ = self.run_main([path])
            self.assertEqual(status, 1, out)
            self.assertIn("%s:1:4: unix-user-home" % path, out)

        def test_symlink_is_not_followed_but_its_target_is_checked(self):
            self.write("rec/a.txt", b"clean\n")
            os.symlink(HOMES + "/bob/secret", os.path.join(self.dir, "rec", "link"))
            status, out, _ = self.run_main([os.path.join(self.dir, "rec")])
            self.assertEqual(status, 1, out)
            self.assertIn("link: skipped: symbolic link not followed", out)
            self.assertIn("link:1:1: unix-user-home", out)

        def test_quiet_prints_only_findings(self):
            self.write("rec/a.bin", b"\0")
            path = self.write("rec/b.md", (TILDE + "x\n").encode())
            status, out, _ = self.run_main(["--quiet", os.path.join(self.dir, "rec")])
            self.assertEqual(status, 1)
            self.assertEqual(out, "%s:1:1: tilde-home: %s\n" % (path, TILDE))

        def test_usage_and_read_errors_exit_2(self):
            self.assertEqual(self.run_main([])[0], 2)
            self.assertEqual(self.run_main(["--self-test", self.dir])[0], 2)
            self.assertEqual(self.run_main(["--allow", "(", self.dir])[0], 2)
            self.assertEqual(self.run_main(["--bogus", self.dir])[0], 2)
            status, _, err = self.run_main([os.path.join(self.dir, "missing")])
            self.assertEqual(status, 2)
            self.assertIn("error:", err)
            # An error wins over a finding.
            path = self.write("x.txt", (HOMES + "/bob\n").encode())
            self.assertEqual(self.run_main([path, os.path.join(self.dir, "missing")])[0], 2)

        def test_allow_option(self):
            path = self.write("fixture.txt", (HOMES + "/neon-fixture/x\n").encode())
            self.assertEqual(self.run_main([path])[0], 1)
            self.assertEqual(self.run_main(["--allow", "neon-fixture", path])[0], 0)

    suite = unittest.TestSuite()
    loader = unittest.TestLoader()
    for case in (Rules, Files):
        suite.addTests(loader.loadTestsFromTestCase(case))
    result = unittest.TextTestRunner(stream=err, verbosity=2).run(suite)
    return 0 if result.wasSuccessful() else 1


if __name__ == "__main__":
    for stream in (sys.stdout, sys.stderr):
        try:
            stream.reconfigure(errors="backslashreplace")
        except (AttributeError, ValueError):
            pass
    sys.exit(main())
