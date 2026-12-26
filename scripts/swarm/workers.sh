# Helpers that are no agents: each does one task of the shop (tools/swarmshop) with
# nothing but its handle, as a helper of an agent would. Sourced after lab.sh.
#
# They stand in for agents where only NyX is tried, and are never to be told as
# such.

PYTHON=${PYTHON:-python3}
# One shop for all parts of a check.
if [ -z "${shop_at:-}" ]; then
    "$PYTHON" tools/swarmshop/server.py --log "$dir/out/shop" > "$dir/out/shop.at" 2>&1 &
    others="$others $!"
    until_so test -s "$dir/out/shop.at" || { echo "the shop does not open"; exit 1; }
    shop_at=$(cat "$dir/out/shop.at")
    echo "the shop is at $shop_at"
fi

# told FILE EXPRESSION: of the results in FILE; `of(TASK, ATTEMPT)` is one.
told() {
    "$PYTHON" - "$1" "$2" <<'PY'
import json, sys
rows = json.load(open(sys.argv[1]))
of = lambda task, attempt=1: next(r for r in rows if (r["task"], r["attempt"]) == (task, attempt))
ran = [(r["started_ms"], r["ended_ms"], r["task"]) for r in rows if r["started_ms"] is not None]
at_once = lambda: max(sum(a <= t < b for a, b, _ in ran) for t, _, _ in ran)
# How long at least two went on together.
def together():
    ends, total, on, last = sorted([(a, 1) for a, _, _ in ran] + [(b, -1) for _, b, _ in ran]), 0, 0, 0
    for at, change in ends:
        total += (at - last) if on > 1 else 0
        on, last = on + change, at
    return total
print(eval(sys.argv[2]))
PY
}
# reset NAMESPACE [OPTIONS]
reset() { curl -s "$shop_at/$1/reset?$2" >/dev/null; }
# given HANDLE KEY: a value of its task.
given() { on "$1" brief | sed -n "s/^data  $2=//p"; }
step() { on "$1" report step "$2" >/dev/null; }
# sees HANDLE TEXT: that text if the page has it, else what the page begins with.
sees() {
    if on "$1" read | grep -qF -- "$2"; then echo "$2"; else on "$1" read --main | sed -n '2,4p' | tr '\n' ' '; fi
}
# claims HANDLE ID EXPECTED: that the page has the text EXPECTED.
claims() {
    seen=$(sees "$1" "$3") so=--fail
    # A page that is empty is something to report too.
    seen=${seen:-an empty page}
    [ "$seen" != "$3" ] || so=--pass
    on "$1" report assert "$2" --expected "$3" --actual "$seen" $so >/dev/null
}

opens() {
    said=$(on "$1" open "$(given "$1" url)$2")
    case $said in ok*) ;; *) echo "$said"; return 1 ;; esac
    [ -z "${asks_build:-}" ] || serves "$1"
}
# serves HANDLE: reports the build that the page says it is of, for a shop that was
# started with --build. Only who sets asks_build has that done.
serves() {
    serves=$(on "$1" read | sed -n 's/.*build \([A-Za-z0-9._-]*\).*/\1/p' | head -1)
    [ -z "$serves" ] || on "$1" report build "$serves" >/dev/null
}
sign_in() {
    opens "$1" login || return 1
    on "$1" type "$(ref "$1" User)" "$(given "$1" user)" >/dev/null
    on "$1" type "$(ref "$1" "Access code")" "$(given "$1" access-code)" >/dev/null
    on "$1" click "$(ref "$1" "Sign in")" --until-text "Account of" --timeout 10 >/dev/null
    step "$1" "Signed in as $(given "$1" user)"
}

login() {
    sign_in "$1" || return 0
    claims "$1" account "Account of $(given "$1" user)"
    on "$1" report finish
}
search() {
    opens "$1" "" || return 0
    field=$(ref "$1" Search)
    on "$1" type "$field" "$(given "$1" sku)" --until-text "1 of 24 items" --timeout 5 >/dev/null
    step "$1" "Searched for $(given "$1" sku)"
    claims "$1" found "$(given "$1" sku)"
    on "$1" click "$(ref "$1" Clear)" --until-text "24 of 24 items" --timeout 5 >/dev/null
    step "$1" "Cleared the search"
    claims "$1" full-list "24 of 24 items"
    on "$1" report finish
}
layout() {
    sign_in "$1" || return 0
    on "$1" open "$(given "$1" url)cart" >/dev/null
    on "$1" scroll bottom >/dev/null
    step "$1" "Scrolled the cart to its end"
    page=$(on "$1" read | sed -n 's/.*\(page [0-9]* x [0-9]* px\).*/\1/p')
    on "$1" report evidence --text "The page says: $page" >/dev/null
    on "$1" report evidence --shot >/dev/null
    on "$1" click "$(ref "$1" Checkout)" --until-text "12 items for" --timeout 5 >/dev/null
    step "$1" "Pressed Checkout"
    claims "$1" reachable "12 items for $(given "$1" user)"
    on "$1" report finish
}
checkout() {
    sign_in "$1" || return 0
    on "$1" open "$(given "$1" url)checkout" >/dev/null
    on "$1" click "$(ref "$1" "Place order")" --double --until-text "Order placed" --timeout 10 >/dev/null
    step "$1" "Clicked Place order twice before the first reply"
    on "$1" open "$(given "$1" url)orders" >/dev/null
    count=$(on "$1" read | sed -n 's/.*\(order_count = [0-9]*\).*/\1/p')
    count=${count:-no order_count on the page}
    on "$1" report evidence --text "$count" >/dev/null
    so=--fail
    [ "$count" != "order_count = 1" ] || so=--pass
    on "$1" report assert single-order --expected "order_count = 1" --actual "$count" $so >/dev/null
    on "$1" report finish
}
