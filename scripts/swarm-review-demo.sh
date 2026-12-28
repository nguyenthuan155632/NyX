#!/bin/sh
# Takes a failure from a run of browser tests to a repair that was seen to hold, in
# the real app: docs/browser-swarm.md, "From a failure to a repair".
#
#   scripts/bundle.sh                    first, it runs target/NyX.app
#   scripts/swarm-review-demo.sh DIR     all of it
#   NYX_SWARM_KEEP=1 scripts/swarm-review-demo.sh DIR   leave the app open at the end,
#                                        with the reviews in its Git panel
#
# Four scenarios of the shop: login and layout pass, checkout makes two orders of two
# clicks, and search is too slow. That is reviewed, the shop is repaired in a copy of
# its own, and checkout is tried again. Then three times what can go wrong: a page
# from before the repair, a repair that does not hold, and a server that was not
# started again.
#
# It starts a NyX of its own (see scripts/swarm/lab.sh), and a shop of its own from a
# repository in DIR. A window opens; leave it alone until it is gone. DIR is to be new,
# or one of an earlier check, and to have a short path. The helpers are shells, not
# agents, and Pilot takes no part: all of it goes over the command line and JSON.
set -eu
cd "$(dirname "$0")/.."
[ $# -eq 1 ] || { sed -n '2,23p' "$0"; exit 2; }
. scripts/swarm/lab.sh

# The shop, as somebody works on it ------------------------------------------
PYTHON=${PYTHON:-python3}
repo="$dir/repo"
rm -rf "$repo"
mkdir -p "$repo/shop"
git_here() { GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 git -C "$repo" -c user.name=Demo -c user.email=demo@example.invalid -c commit.gpgsign=false -c core.hooksPath=/dev/null "$@"; }
git_here init --quiet
cp tools/swarmshop/server.py "$repo/shop/server.py"
git_here add --all
git_here commit --quiet -m "The shop"

port=0 shop=
# serve BUILD: the shop as it is in the repository now, always at one address: a task
# that is tried again has the address it had.
serve() {
    if [ -n "$shop" ]; then
        kill "$shop" 2>/dev/null || true
        wait "$shop" 2>/dev/null || true
        # It is over: at the end its number can be somebody else's.
        others=$(printf %s " $others " | sed "s/ $shop / /")
    fi
    : > "$dir/out/shop.at"
    PYTHONDONTWRITEBYTECODE=1 "$PYTHON" "$repo/shop/server.py" "$port" --log "$dir/out/shop" --build "$1" > "$dir/out/shop.at" 2>&1 &
    shop=$!
    others="$others $shop"
    until_so grep -q '^http://' "$dir/out/shop.at" || { echo "the shop does not open:"; cat "$dir/out/shop.at"; exit 1; }
    shop_at=$(head -1 "$dir/out/shop.at")
    port=${shop_at##*:}
}
# edit OLD NEW: in the shop's code, once.
edit() {
    "$PYTHON" - "$repo/shop/server.py" "$1" "$2" <<'PY'
import sys
path, old, new = sys.argv[1:]
text = open(path, encoding="utf-8").read()
assert text.count(old) == 1, (old, text.count(old))
open(path, "w", encoding="utf-8").write(text.replace(old, new))
PY
}
handler="\$('place').onclick = async () => {"
# The first click is on its way: the second one does nothing.
repair() { edit "$handler" "$handler
  if (sent) return;"; }

serve shop-1
echo "the shop is at $shop_at"
asks_build=1
. scripts/swarm/workers.sh

# The helpers -----------------------------------------------------------------
# What the shop was sent since line $1 of its log, without what tells nothing.
orders_since() {
    tail -n "+$(($1 + 1))" "$dir/out/shop" | "$PYTHON" -c 'import json, sys
for line in map(json.loads, sys.stdin):
    if line["namespace"] == sys.argv[1] and line["method"] == "POST" and line["page"] == "api/orders": print(line["method"], line["page"], line["code"])' "$2"
}
# As the one in workers.sh, and it keeps what the shop recorded too.
checkout() {
    sign_in "$1" || return 0
    buys "$1"
}
buys() {
    space=$(given "$1" url | sed 's,.*/\([^/]*\)/$,\1,')
    before=$(wc -l < "$dir/out/shop")
    on "$1" open "$(given "$1" url)checkout" >/dev/null
    on "$1" click "$(ref "$1" "Place order")" --double --until-text "Order placed" --timeout 10 >/dev/null
    step "$1" "Clicked Place order twice before the first reply"
    on "$1" open "$(given "$1" url)orders" >/dev/null
    count=$(on "$1" read | sed -n 's/.*\(order_count = [0-9]*\).*/\1/p')
    on "$1" report evidence --text "The shop recorded:
$(orders_since "$before" "$space")" >/dev/null
    so=--fail
    [ "$count" != "order_count = 1" ] || so=--pass
    on "$1" report assert single-order --expected "order_count = 1" --actual "${count:-no order_count on the page}" $so >/dev/null
    on "$1" report finish
}
broken="seed=47&delay=150&double=1"
# run NAME BUILD: a run of that suite; its handle is $suite then.
run() { suite=$(web "$one" swarm start --name "$1" --jobs 4 --suite "$1" --seed 47 --build "$2" --deadline 600 | handle); }
# has_task NAME [OPTION...]: a session for it; prints its handle.
has_task() {
    name=$1; shift
    web "$one" session create --swarm "$suite" --engine webkit --isolated --name "$name" --data "url=$shop_at/$name/" "$@" | handle
}
buyer() { has_task checkout --data user=grace --data access-code=grace-code --goal "Click Place order twice before the first answer, once. See how many orders there are" --assert "single-order=Two clicks make one order"; }
# again BUILD: checkout once more, for that build; prints its handle.
again() { web "$one" swarm retry "$suite" --task checkout --build "$1" | handle; }
results() { web "$one" swarm results "$suite" --out "$file" >/dev/null; }

# The review ------------------------------------------------------------------
# review WORD...: `nyx review WORD...` in the repository, in the first terminal. What it
# says beside its answer is in $dir/out/said, and how it ended in $dir/out/code.
review() {
    # shellcheck source=/dev/null
    (. "$dir/panes/$one"; cd "$repo"; HOME="$home" NYX_PANE="$pane" NYX_SOCKET="$socket" GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 "$nyx" review "$@") 2> "$dir/out/said" && echo 0 > "$dir/out/code" || echo $? > "$dir/out/code"
}
said() { cat "$dir/out/said"; }
code() { cat "$dir/out/code"; }
# reports EXPRESSION: of the report of $r, as `r`.
reports() {
    review report "$r" --json > "$dir/out/report"
    "$PYTHON" -c 'import json, sys
r = json.load(open(sys.argv[1])); print(eval(sys.argv[2]))' "$dir/out/report" "$1"
}
counts='"%d scenarios, %d attempts, %d passed, %d failed, %d incomplete" % (r["scenarios"]["total"], r["attempts"]["total"], r["scenarios"]["passed"], r["scenarios"]["failed"], r["scenarios"]["incomplete"])'
finding='r["each_finding"][0]["state"]'
id=checkout.single-order
# takes: the results of $suite into a review, whose id is $r then.
takes() {
    results
    r=$(review import --from swarm "$file")
}

echo "Four scenarios"
file="$dir/out/results.json"
reset login "seed=47&delay=50"; reset layout "seed=47&delay=50"; reset checkout "$broken"; reset search "seed=47&delay=9000"
run shop-demo shop-1
hl=$(has_task login --data user=ada --data access-code=ada-code --assert "account=The account of the user is shown")
hy=$(has_task layout --data user=linus --data access-code=linus-code --viewport 390x844 --assert "reachable=Checkout can be pressed")
hc=$(buyer)
hs=$(has_task search --data sku=SKU-107 --deadline 5 --assert "found=The item is listed" --assert "full-list=All are listed again")
login "$hl" > "$dir/out/login" & p1=$!
layout "$hy" > "$dir/out/layout" & p2=$!
checkout "$hc" > "$dir/out/checkout" & p3=$!
search "$hs" > "$dir/out/search" & p4=$!
wait $p1 $p2 $p3 $p4
results
is "$(told "$file" '" ".join(x["task"] + "=" + x["outcome"] for x in rows)')" "each has its outcome" "login=passed layout=passed checkout=failed search=timed-out"
is "$(told "$file" '[of("checkout")["build"], of("checkout")["served"]]')" "the server said which build it serves" "['shop-1', 'shop-1']"

echo "What failed becomes a finding"
takes
has "$(said)" "one is new" "4 attempts, 4 of them new; 1 new finding: $id"
is "$(reports "$counts")" "the first report" "4 scenarios, 4 attempts, 2 passed, 1 failed, 1 incomplete"
takes
has "$(said)" "the same results again change nothing" "4 attempts, 0 of them new; 0 new findings"
is "$(reports 'r["findings"]["total"], r["findings"]["unresolved"]')" "it is one finding, and open" "(1, 1)"
list=$(review list "$r" --json)
has "$list" "with both requests that the shop recorded" 'POST api/orders 200\nPOST api/orders 200'
has "$list" "and how many orders there were" '"actual": "order_count = 2"'
for secret in "${hc#s_checkout-}" "${suite#run_*-}" grace-code; do hasnt "$list" "no secret came along" "$secret"; done
line=$(grep -nF "$handler" "$repo/shop/server.py" | cut -d: -f1)
place="shop/server.py:$line-$((line + 6))"
is "$(review locate "$r" $id "$place" --cause "nothing stops a second click while the first is on its way")" "somebody names the code" "updated $id"
request=$(review request "$r")
has "$request" "the request for a repair has the lines" "$handler"
has "$request" "and says that the cause is a guess" "Suspected cause, which nobody has proved"
has "$request" "and how it is tried again" "nyx web swarm retry RUN --task checkout --build BUILD"

echo "A repair"
repair
echo "What to do next" > "$repo/notes.md"
changes=$(review changes "$r" $id)
has "$changes" "the change is in the lines of the finding" "lines	shop/server.py:$((line + 1))	+1 -0"
has "$changes" "and another one is told apart" "elsewhere	notes.md"
git_here commit --quiet -m "Refuse a second click" shop/server.py
review verify "$r" $id --build shop-2 >/dev/null
is "$(code)" "a commit is no proof" 4
has "$(said)" "and it is said why" "checkout was not tried again"
serve shop-2
reset checkout "$broken"
h2=$(again shop-2)
has "$(checkout "$h2")" "checkout passes now, in the shop that would still take two orders" "ok  s_checkout has ended as passed"
takes
has "$(said)" "one attempt is new" "5 attempts, 1 of them new; 0 new findings"
is "$(told "$file" '[of("checkout", 2)["actual"], of("checkout", 2)["served"]]')" "one order, on the new build" "['order_count = 1', 'shop-2']"
is "$(review verify "$r" $id --build shop-2)" "the same assertion holds" "$id is open, verified"
review status "$r" $id resolved --note "A second click is refused while the first is on its way" >/dev/null
is "$(reports "$counts")" "the last report" "4 scenarios, 5 attempts, 3 passed, 0 failed, 1 incomplete"
is "$(reports '[a["outcome"] for s in r["each_scenario"] if s["task"] == "checkout" for a in s["attempts"]]')" "the first failure is still there" "['failed', 'passed']"
is "$(reports "$finding")" "the repair is verified" verified
has "$(review report "$r")" "search is still to be looked at" "still to look at: search"
review report "$r" | sed 's/^/        /'

echo "Once the pages are gone"
web "$one" swarm close "$suite" >/dev/null
hasnt "$(tabs)" "the run has no page any more" "Swarm · shop-demo"
rm -f "$dir/out/review.json"
review export "$r" "$dir/out/review.json"
hasnt "$(cat "$dir/out/review.json")" "a file of the review gives no right over a page" "${h2#s_checkout-}"
first=$r
r=$(review import "$dir/out/review.json")
is "$(reports "$counts")" "it says the same from a file" "4 scenarios, 5 attempts, 3 passed, 0 failed, 1 incomplete"
[ "$first" != "$r" ] && ok "as another review, $r" || no "as another review" "$r"

# fails NAME: a run of that suite with checkout alone, on the shop as it was, and its
# finding in a review.
fails() {
    git_here checkout --quiet "$before_repair" -- shop/server.py
    git_here diff --cached --quiet || git_here commit --quiet -m "The shop as it was"
    serve shop-1
    reset checkout "$broken"
    run "$1" shop-1
    file="$dir/out/$1.json"
    checkout "$(buyer)" >/dev/null
    takes
    is "$(reports "$finding")" "it fails first, in $r" unresolved
}
before_repair=$(git_here rev-list --max-parents=0 HEAD)

echo "A page from before the repair"
fails stale-page
repair
git_here commit --quiet -m "Refuse a second click" shop/server.py
h=$(again shop-2)
sign_in "$h"
serve shop-2
reset checkout "$broken"
# It goes on where the new shop is, which does not know it yet.
checkout "$h" >/dev/null
takes
is "$(told "$file" '[of("checkout", 2)["outcome"], of("checkout", 2)["served"]]')" "it passes, and saw both builds" "['passed', 'shop-1, then shop-2']"
review verify "$r" $id --build shop-2 >/dev/null
is "$(code)" "that is no proof" 4
has "$(said)" "and it is said why" "the server said that it serves shop-1, then shop-2"
is "$(reports "$counts")" "it counts as incomplete" "1 scenarios, 2 attempts, 0 passed, 0 failed, 1 incomplete"
h=$(again shop-2)
reset checkout "$broken"
checkout "$h" >/dev/null
takes
is "$(review verify "$r" $id --build shop-2)" "one that began on the new build is" "$id is open, verified"

echo "A repair that does not hold"
fails rejected-repair
edit "'Placing the order'" "'Placing the order, please wait'"
git_here commit --quiet -m "Say that it takes a while" shop/server.py
review status "$r" $id resolved --note "It says to wait" >/dev/null
is "$(reports "$finding")" "that somebody says so is no proof" unproven
serve shop-3
reset checkout "$broken"
h=$(again shop-3)
has "$(checkout "$h")" "there are two orders again" "ok  s_checkout has ended as failed"
takes
has "$(said)" "the finding is open again" "failed again, and open again: $id"
is "$(review verify "$r" $id --build shop-3)" "and its check has failed" "$id is open, failed"
is "$(reports "$finding")" "it is not repaired" unresolved
is "$(reports 'len(r["each_finding"][0]["seen_in"])')" "both failures are of one finding" 2

echo "A server that was not started again"
fails wrong-build
repair
git_here commit --quiet -m "Refuse a second click" shop/server.py
reset checkout "$broken"
h=$(again shop-2)
checkout "$h" >/dev/null
takes
review verify "$r" $id --build shop-2 >/dev/null
is "$(code)" "what the old build does says nothing of the repair" 4
has "$(said)" "and it is said why" "was to test shop-2, and the server said that it serves shop-1"
is "$(reports "$counts")" "it counts as incomplete" "1 scenarios, 2 attempts, 0 passed, 0 failed, 1 incomplete"
is "$(reports "$finding")" "and the finding stays open" unresolved
ends
