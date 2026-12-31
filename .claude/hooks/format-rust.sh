#!/bin/sh
# PostToolUse hook of Edit and Write: formats the Rust file Claude just changed.
#
# The path comes from the hook's JSON input, so the file is formatted wherever it lies: this
# checkout or another worktree. Only that file (and its submodules) is formatted, not the
# workspace. A file that does not parse yet is left as it is: the compiler will say why.
file=$(sed -n 's/.*"file_path"[[:space:]]*:[[:space:]]*"\(\([^"\\]\|\\.\)*\)".*/\1/p' |
    head -n 1 | sed 's/\\\\/\//g')
case "$file" in
    *.rs) ;;
    *) exit 0 ;;
esac
[ -f "$file" ] || exit 0
# From the file's folder, so that rustup picks the toolchain the repository pins.
cd "$(dirname "$file")" || exit 0
rustfmt "$(basename "$file")" >/dev/null 2>&1
exit 0
