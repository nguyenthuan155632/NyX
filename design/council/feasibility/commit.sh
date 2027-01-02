#!/bin/sh
# Tries the commit for a seat (implementation-workflow.md#commits) with real Git, in a new folder that is its own. Nothing else is touched.
# Usage: LAB=$(mktemp -d) sh commit.sh
set -eu
: "${LAB:?set LAB to an empty folder}"
cd "$LAB"; export GIT_CONFIG_GLOBAL="$LAB/none" GIT_CONFIG_NOSYSTEM=1
git init -q -b council/x/codex r; cd r; git config user.name Person; git config user.email p@example.invalid
printf '1\n2\n3\n' > both.txt; echo 1 > task.txt; echo 1 > staged.txt; echo 1 > unstaged.txt; echo 1 > gone.txt; git add .; git commit -qm base
git config core.hooksPath ../hooks; mkdir ../hooks
printf '#!/bin/sh\ngit diff --cached --name-only HEAD > ../seen\n' > ../hooks/pre-commit; chmod +x ../hooks/pre-commit
# the work of the seat, and other things that lie about
echo 2 > task.txt; rm gone.txt; echo new > "added file.txt"; echo mine > staged.txt; echo mine > unstaged.txt; echo mine > extra.txt; git add staged.txt extra.txt
printf '1\n2\n3\nmine\n' > both.txt; git add both.txt; printf 'theirs\n2\n3\nmine\n' > both.txt

commit() { # approved parent, message, list of "mode blob path" (mode 0: removed); prints the commit or a refusal
  parent=$1 msg=$2 list=$3 ref=$(git symbolic-ref HEAD) idx="$LAB/index.$$"
  [ "$(git rev-parse HEAD)" = "$parent" ] || { echo "refused: parent_moved"; return 1; }
  rm -f "$idx"; GIT_INDEX_FILE=$idx git read-tree "$parent"
  while read -r mode blob path; do if [ "$mode" = 0 ]; then GIT_INDEX_FILE=$idx git update-index --force-remove -- "$path"; else GIT_INDEX_FILE=$idx git update-index --add --cacheinfo "$mode,$blob,$path"; fi; done < "$list"
  want=$(GIT_INDEX_FILE=$idx git write-tree)
  GIT_INDEX_FILE=$idx git hook run --ignore-missing pre-commit >&2 || { echo "refused: hook"; return 1; }
  [ "$(GIT_INDEX_FILE=$idx git write-tree)" = "$want" ] || { echo "refused: hook_changed_it"; return 1; }
  new=$(printf '%s\n' "$msg" | git commit-tree "$want" -p "$parent")
  while read -r mode blob path; do # which entries of the real index are as they were at the parent, or as approved already
    old=$(git rev-parse -q --verify "$parent:$path" || true); now=$(git ls-files -s -- "$path" | cut -d' ' -f2)
    if [ "$now" = "$old" ] || [ "$now" = "$blob" ]; then echo "$mode $blob $path"; fi; done < "$list" > "$LAB/free"
  git update-ref -m "council: t3" "$ref" "$new" "$parent" || { echo "refused: parent_moved"; return 1; }
  while read -r mode blob path; do if [ "$mode" = 0 ]; then git update-index --force-remove -- "$path"; else git update-index --add --cacheinfo "$mode,$blob,$path"; fi; done < "$LAB/free"
  echo "$new"; }
say() { if [ "$2" = "$3" ]; then echo "ok    $1"; else echo "FAIL  $1"; echo "  is   : $2"; echo "  wants: $3"; bad=1; fi; }; bad=0
P=$(git rev-parse HEAD); before=$(find . -path ./.git -prune -o -type f -exec cksum {} + | sort)
blob() { git hash-object -w --path "$1" --stdin; }
{ echo "100644 $(blob task.txt < task.txt) task.txt"; echo "0 - gone.txt"; echo "100644 $(blob 'added file.txt' < 'added file.txt') added file.txt"; echo "100644 $(printf 'theirs\n2\n3\n' | blob both.txt) both.txt"; } > "$LAB/list"
echo later >> task.txt; before=$(find . -path ./.git -prune -o -type f -exec cksum {} + | sort)   # changed after it was approved
C=$(commit "$P" 'Queue the changes' "$LAB/list")
say "only approved paths are in the commit" "$(git diff --name-only "$P" "$C" | tr '\n' ,)" "added file.txt,both.txt,gone.txt,task.txt,"
say "the contents are those that were approved, not those of now" "$(git show "$C:task.txt")" "2"
say "of a file with two hands only the approved lines" "$(git show "$C:both.txt" | tr '\n' ,)" "theirs,2,3,"
say "what was staged stays staged, with its contents" "$(git show :staged.txt):$(git show :extra.txt):$(git show :both.txt | tr '\n' ,)" "mine:mine:1,2,3,mine,"
say "what was not staged stays so" "$(git diff --name-only | tr '\n' ,)" "both.txt,task.txt,unstaged.txt,"
say "no file of the folder was written" "$(find . -path ./.git -prune -o -type f -exec cksum {} + | sort)" "$before"
say "the hook ran, and saw only that" "$(tr '\n' , < "$LAB/seen")" "added file.txt,both.txt,gone.txt,task.txt,"
say "identity of the person" "$(git log -1 --format='%an %ae')" "Person p@example.invalid"
say "on another parent: refused" "$(commit "$P" again "$LAB/list" || true)" "refused: parent_moved"
printf '#!/bin/sh\necho formatted > task.txt; git add task.txt\n' > ../hooks/pre-commit
cp task.txt ../task.keep; H=$(git rev-parse HEAD); echo "100644 $(echo 9 | blob task.txt) task.txt" > "$LAB/list"
say "a hook that changes the contents: refused" "$(commit "$H" x "$LAB/list" || true)" "refused: hook_changed_it"
say "and the branch is where it was" "$(git rev-parse HEAD)" "$H"
git --version; exit $bad
