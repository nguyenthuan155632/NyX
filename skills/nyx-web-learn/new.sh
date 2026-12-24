#!/bin/bash
# new.sh REPO_DIR SHORT_NAME: make (or renew the library of) REPO_DIR/.claude/skills/drive-SHORT_NAME
set -euo pipefail
[ $# -eq 2 ] || { echo "usage: new.sh REPO_DIR SHORT_NAME" >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
repo=$(git -C "$1" rev-parse --show-toplevel)
[[ $2 =~ ^[a-z0-9-]+$ ]] || { echo "SHORT_NAME: a-z, 0-9 and - only" >&2; exit 2; }
dir="$repo/.claude/skills/drive-$2"
mkdir -p "$dir/scripts"
cp "$here/templates/scripts/"* "$dir/scripts/"
if [ -e "$dir/SKILL.md" ]; then
  echo "renewed $dir/scripts/lib.sh"
else
  sed "s/{{NAME}}/$2/g" "$here/templates/SKILL.md" > "$dir/SKILL.md"
  echo "made $dir"
fi
