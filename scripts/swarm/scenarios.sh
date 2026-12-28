# Runs: which tasks go on when, what comes of each, and what is told of it. The
# helpers are shells (see workers.sh) and saved flows, not agents. Sourced by
# swarm-check.sh.

. scripts/swarm/workers.sh

# task ENGINE NAME NAMESPACE [OPTION...]: a session for it, which signs in by itself as
# a user of its own; prints its handle.
task() {
    engine=$1 name=$2 space=$3; shift 3
    web "$one" session create --swarm "$suite" --engine "$engine" --isolated --name "$name" --data "url=$shop_at/$space/" "$@" | handle
}
who() { echo "--data user=$1 --data access-code=$1-code"; }

scenarios() {
    engine=$1
    echo "Four tasks in $2, two at a time"
    for space in login search layout; do reset "$space-$engine" "seed=47&delay=150"; done
    reset "checkout-$engine" "seed=47&delay=150&double=1"
    suite=$(web "$one" swarm start --name "orders-$engine" --jobs 2 --suite orders-v1 --seed 47 --build shop-v1 --deadline 120 | handle)
    has "$(web "$one" swarm status "$suite")" "a run has no tasks at first" "is open: no tasks yet, 2 at a time"
    # shellcheck disable=SC2046
    hl=$(task "$engine" login "login-$engine" $(who ada) --goal "Sign in, and see whose account it is" --assert "account=The account of the user is shown")
    # shellcheck disable=SC2046
    hc=$(task "$engine" checkout "checkout-$engine" $(who grace) --after login --assert "single-order=Two clicks make one order")
    hs=$(task "$engine" search "search-$engine" --data sku=SKU-107 --assert "found=The item is listed" --assert "full-list=All are listed again")
    # shellcheck disable=SC2046
    hy=$(task "$engine" layout "layout-$engine" $(who linus) --viewport 390x844 --assert "reachable=Checkout can be pressed")
    hr=$(task "$engine" receipt "checkout-$engine" --after checkout --assert "receipt=It is there")
    brief=$(on "$hl" brief)
    has "$brief" "a helper reads what it is to do" "goal  Sign in, and see whose account it is"
    has "$brief" "and what it is given" "data  access-code=ada-code"
    hasnt "$brief" "and nothing of the others" grace
    has "$(on "$hs" read)" "no page is there before it is opened" "error  no page yet"

    began=$(now)
    login "$hl" > "$dir/out/login" & p1=$!
    until_so sh -c "HOME='$home' '$nyx' tabs | grep -q 'Swarm · orders-$engine'" || true
    search "$hs" > "$dir/out/search" & p2=$!
    layout "$hy" > "$dir/out/layout" & p3=$!
    checkout "$hc" > "$dir/out/checkout" & p4=$!
    on "$hr" open "$shop_at/checkout-$engine/orders" > "$dir/out/receipt" & p5=$!
    most=0 waited=0
    while kill -0 $p4 2>/dev/null || kill -0 $p3 2>/dev/null; do
        now_at=$(web "$one" swarm status "$suite")
        n=$(echo "$now_at" | grep -c '^s_[a-z]*  \(running\|awaiting-input\|paused\)' || true)
        w=$(echo "$now_at" | grep -c '^s_[a-z]*  waiting' || true)
        [ "$n" -le "$most" ] || most=$n
        [ "$w" -le "$waited" ] || { waited=$w; echo "$now_at" > "$dir/out/line"; }
    done
    wait $p1 $p2 $p3 $p4 $p5
    echo "        all were done in $(($(now) - began)) ms"
    sed 's/^/        /' "$dir/out/line"
    is "$most" "most that ran at once, looked at from outside" 2
    [ "$waited" -ge 2 ] && ok "$waited waited meanwhile" || no "two waited meanwhile" "$waited"
    has "$(cat "$dir/out/login")" "the login passed" "ok  s_login has ended as passed"
    has "$(cat "$dir/out/search")" "the search passed" "ok  s_search has ended as passed"
    has "$(cat "$dir/out/layout")" "the narrow page passed" "ok  s_layout has ended as passed"
    has "$(cat "$dir/out/checkout")" "the shop with the mistake is found out" "ok  s_checkout has ended as failed: single-order: expected order_count = 1, found order_count = 2"
    has "$(cat "$dir/out/receipt")" "what comes after it is blocked, and its helper told" "error  session blocked: s_receipt takes no commands, as s_checkout had to pass first, and ended as failed"

    file="$dir/out/$engine.json"
    has "$(web "$one" swarm results "$suite" --out "$file")" "the results are in a file" "ok  5 attempts written to $file"
    is "$(told "$file" '" ".join(r["task"] + "=" + r["outcome"] for r in rows)')" "each has its outcome" "login=passed checkout=failed search=passed layout=passed receipt=blocked"
    is "$(told "$file" 'at_once()')" "never more than two at once, by the results" 2
    t=$(told "$file" 'together()')
    [ "$t" -gt 300 ] && ok "two went on together for $t ms" || no "two went on together" "$t ms"
    is "$(told "$file" 'of("checkout")["started_ms"] >= of("login")["ended_ms"]')" "the checkout came after the login" True
    is "$(told "$file" '[of("checkout")[k] for k in ("version", "suite", "seed", "build", "assertion_id", "expected", "actual", "mode")]')" "a result is complete" "[1, 'orders-v1', 47, 'shop-v1', 'single-order', 'order_count = 1', 'order_count = 2', 'direct']"
    is "$(told "$file" 'of("layout")["viewport"]')" "the narrow page was as narrow as asked" "[390, 844]"
    has "$(told "$file" 'of("layout")["evidence"][0]["text"]')" "and says so itself" "page 390 x 844 px"
    picture=$(told "$file" 'of("layout")["evidence"][1]["file"]')
    has "$(file -b "$picture")" "its picture is there" "PNG image data, 390 x 844"
    is "$(stat -f %Lp "$(dirname "$picture")")" "where nobody else can look" 700
    for secret in "${hl#s_login-}" "${suite#run_*-}" ada-code; do hasnt "$(cat "$file")" "no secret is in the file" "$secret"; done
    has "$(told "$file" 'of("login")["data"]["access-code"]')" "but that there was one" "•••"
    has "$(web "$one" swarm status "$suite")" "the page that failed stays" "$shop_at/checkout-$engine/orders"
    hasnt "$(web "$one" swarm status "$suite")" "one that passed does not" "$shop_at/login-$engine"

    echo "What comes too late, and a second try in $2"
    has "$(on "$hc" report assert single-order --expected 1 --actual 1)" "a report after the end changes nothing" "unchanged  s_checkout has ended as failed already"
    has "$(on "$hc" report finish)" "nor does a second end" "unchanged  s_checkout has ended as failed already"
    has "$(on "$hc" click e1)" "and the page takes no command" "error  session closed: s_checkout has ended as failed"
    has "$(web "$one" swarm retry "$suite" --task nothing)" "only a task that is there is tried again" "error  no such task"
    reset "checkout-$engine" "seed=47&delay=150"
    again=$(web "$one" swarm retry "$suite" --task checkout)
    has "$again" "it is, and says what else did not run" "can be tried again too: receipt"
    h2=$(echo "$again" | handle)
    has "$(on "$hc" report finish)" "the handle before is stale" "unchanged  stale attempt"
    has "$(checkout "$h2")" "with the mistake put right it passes" "ok  s_checkout has ended as passed"
    h3=$(web "$one" swarm retry "$suite" --task receipt | handle)
    on "$h3" open "$shop_at/checkout-$engine/login" >/dev/null
    on "$h3" report assert receipt --expected yes --actual yes >/dev/null
    has "$(on "$h3" report finish)" "and so does what comes after it" "ok  s_receipt has ended as passed"
    cp "$file" "$file.before"
    web "$one" swarm results "$suite" --out "$file" >/dev/null
    is "$("$PYTHON" -c 'import json, sys
a, b = (json.load(open(f)) for f in sys.argv[1:]); print(all(row in b for row in a), len(b))' "$file.before" "$file")" "the first attempts are as they were, beside the new" "True 7"

    echo "Time, and what is cut off in $2"
    hd=$(task "$engine" slow "login-$engine" --deadline 2 --assert "never=It never comes")
    has "$(on "$hd" open "$shop_at/login-$engine/?delay=9000")" "a task that takes too long is stopped" "cancelled  after it was sent to the page"
    reset "checkout-$engine" "seed=47"
    # shellcheck disable=SC2046
    hx=$(task "$engine" stopped "checkout-$engine" $(who margaret) --assert "single-order=One order")
    sign_in "$hx"
    on "$hx" open "$shop_at/checkout-$engine/checkout" >/dev/null
    button=$(ref "$hx" "Place order")
    # From here on each answer is late, so the order is still on its way.
    curl -s "$shop_at/checkout-$engine/slow?delay=6000" >/dev/null
    on "$hx" click "$button" --until-text "never there" --timeout 20 > "$dir/out/stopped" & ps=$!
    sleep 1
    has "$(web "$one" swarm cancel "$suite" --task stopped)" "a task is stopped as it places an order" "ok  s_stopped has ended as cancelled: who planned it cancelled it"
    wait $ps
    has "$(cat "$dir/out/stopped")" "its helper is told that it was pressed" "cancelled  after it was sent to the page"
    web "$one" swarm results "$suite" --out "$file" >/dev/null
    is "$(told "$file" '[of("slow")["outcome"], of("slow")["interrupted"]["sent"]]')" "the results have the first" "['timed-out', 'yes']"
    is "$(told "$file" '[of("stopped")["outcome"], of("stopped")["interrupted"]["sent"], "Place order" in of("stopped")["interrupted"]["command"]]')" "and that the order may be there" "['cancelled', 'yes', True]"
    # Each slot is free again: two more go on at once.
    hq=$(task "$engine" one-more "search-$engine"); hw=$(task "$engine" and-another "search-$engine"); hz=$(task "$engine" last "search-$engine")
    has "$(on "$hq" open "$shop_at/search-$engine/")$(on "$hw" open "$shop_at/search-$engine/")" "no slot was lost" "ok  “Shop”"
    has "$(on "$hz" open "$shop_at/search-$engine/" --timeout 1)" "a third is told that it waits" "queued  2 of 2 at a time are running: nothing was done"
    has "$(web "$one" session close "$hq")" "one closes" "incomplete"
    has "$(on "$hz" open "$shop_at/search-$engine/")" "and the third goes on" "ok  “Shop”"

    has "$(web "$one" swarm close "$suite")" "the run closes" "ok  run_"
    hasnt "$(tabs)" "with all its pages" "Swarm · orders-$engine"
    cp "$file" "$file.before"
    web "$one" swarm results "$suite" --out "$file" >/dev/null
    is "$("$PYTHON" -c 'import json, sys
a, b = (json.load(open(f)) for f in sys.argv[1:]); print(all(row in b for row in a if row["ended_ms"]))' "$file.before" "$file")" "its results are still there" True
}

# play HANDLE FLOW ID TEXT [KEY=VALUE...]: a task done by a saved flow, which has
# passed when TEXT is on the page then. As in skills/nyx-web/swarm.md.
play() {
    h=$1 flow=$2 id=$3 text=$4; shift 4
    said=$(on "$h" flow run "$flow" "$@" | head -1)
    on "$h" report step "Played the flow $flow: $said" >/dev/null
    so=--fail
    if on "$h" read | grep -qF -- "$text"; then said=$text so=--pass; fi
    on "$h" report assert "$id" --expected "$text" --actual "$said" $so >/dev/null
    on "$h" report finish
}

flows() {
    echo "Saved flows, two at a time"
    reset flow-a "seed=47&delay=150"; reset flow-b "seed=47&delay=150"
    suite=$(web "$one" swarm start --name flows --jobs 2 --suite orders-v1 | handle)
    hf=$(task webkit makes flow-a)
    on "$hf" open "$shop_at/flow-a/login" >/dev/null
    on "$hf" type "$(ref "$hf" User)" ada >/dev/null
    on "$hf" type "$(ref "$hf" "Access code")" ada-code >/dev/null
    on "$hf" click "$(ref "$hf" "Sign in")" --until-text "Account of" >/dev/null
    has "$(on "$hf" flow save shop-login --done-text "Account of")" "a flow is saved in a session" "ok"
    keys=$(HOME="$home" web "$one" flow show shop-login)
    echo "$keys" | sed 's/^/        /' | head -12
    web "$one" session close "$hf" >/dev/null
    hf=$(task webkit first flow-a --assert "account=Whose account it is"); hg=$(task webkit second flow-a --assert "account=Whose account it is")
    play "$hf" shop-login account "Account of ada" user=ada access_code=ada-code > "$dir/out/first" & p1=$!
    play "$hg" shop-login account "Account of grace" user=grace access_code=grace-code > "$dir/out/second" & p2=$!
    wait $p1 $p2
    has "$(cat "$dir/out/first")" "one is played" "ok  s_first has ended as passed"
    has "$(cat "$dir/out/second")" "with another one beside it" "ok  s_second has ended as passed"
    file="$dir/out/flows.json"
    web "$one" swarm results "$suite" --out "$file" >/dev/null
    is "$(told "$file" '[of("makes")["mode"], of("first")["mode"], of("second")["mode"]]')" "the results say that flows did it" "['direct', 'flow', 'flow']"
    t=$(told "$file" 'together()')
    [ "$t" -gt 100 ] && ok "they went on together for $t ms" || no "they went on together" "$t ms"
    web "$one" swarm close "$suite" >/dev/null
}

scenarios webkit WebKit
if [ -d "/Applications/Google Chrome.app" ]; then scenarios chrome Chrome; fi
flows
