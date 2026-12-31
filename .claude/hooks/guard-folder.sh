#!/bin/sh
# PreToolUse hook of Edit and Write: two chats must not change the same folder at once.
#
# Each chat keeps a file in `<.git>/koebi-chats/`, written here at its first edit or by
# `cargo xtask claim` (xtask/src/chats.rs has the format). An edit is refused when another chat
# that is still open has the folder. Changes made by shell commands are not covered.
#
# It runs before every edit, so it starts as few programs as it can.
chat=
dir=
while IFS= read -r line; do
    case "$line" in
        chat=*) [ -n "$chat" ] || chat=${line#chat=} ;;
        file=*) [ -n "$dir" ] || dir=${line#file=} ;;
    esac
done <<EOF
$(sed -En 'h
s/.*"session_id"[[:space:]]*:[[:space:]]*"([^"]*)".*/chat=\1/p
g
s/.*"file_path"[[:space:]]*:[[:space:]]*"(([^"\\]|\\.)*)".*/file=\1/
t path
d
:path
s/\\\\/\//g
p')
EOF
[ -n "$chat" ] && [ -n "$dir" ] || exit 0
while [ ! -d "$dir" ]; do
    case "$dir" in
        */*) dir=${dir%/*} ;;
        *) exit 0 ;;
    esac
done
cd "$dir/" 2>/dev/null || exit 0
{
    read -r folder
    read -r chats
} <<EOF
$(git rev-parse --show-toplevel --path-format=absolute --git-common-dir 2>/dev/null)
EOF
# Another repository, such as the user's notes, is not concerned.
[ -f "$folder/.claude/hooks/guard-folder.sh" ] || exit 0
chats=$chats/koebi-chats

is_open() {
    [ -n "$1" ] || return 0
    case "$(uname -s)" in
        MINGW* | MSYS* | CYGWIN*)
            tasklist //FI "PID eq $1" //NH 2>/dev/null | grep -Eqi 'claude|node'
            ;;
        *) kill -0 "$1" 2>/dev/null ;;
    esac
}

# Reads a chat's file into `process`, `other` (its folder) and `issues`.
load() {
    process= other= issues=
    while read -r key value; do
        case "$key" in
            process) process=$value ;;
            folder) other=$value ;;
            issues) issues=$value ;;
        esac
    done <"$1"
}

for file in "$chats"/*; do
    [ -f "$file" ] && [ "$file" != "$chats/$chat" ] || continue
    load "$file"
    [ "$other" = "$folder" ] || continue
    # The same process is this chat, before the user cleared its conversation.
    if [ -z "$process" ] || [ "$process" != "$CLAUDE_PID" ] && is_open "$process"; then
        echo "Another open chat works in $folder (issues: ${issues:-none}). Do not edit files" \
            "here, nor through the shell. Run \`cargo xtask claim\` with your issues, if any: it" \
            "takes the folder over if that chat is done, and says what to do otherwise." >&2
        exit 2
    fi
    # Closed: the folder is this chat's now.
    rm -f "$file"
done

# A chat opened again has another process, and a chat may have gone to another folder.
process= other= issues=
[ ! -f "$chats/$chat" ] || load "$chats/$chat"
if [ "$process" != "$CLAUDE_PID" ] || [ "$other" != "$folder" ]; then
    mkdir -p "$chats" &&
        printf 'process %s\nfolder %s\nissues %s\n' "$CLAUDE_PID" "$folder" "$issues" \
            >"$chats/$chat"
fi
exit 0
