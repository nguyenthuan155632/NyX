# The list of workers in the title bar: that its buttons do what they say, to the
# one task they are for. They are pressed with a command that only a debug build
# has (src/app/swarm/pressed.rs). Sourced by swarm-check.sh.

. scripts/swarm/workers.sh
. scripts/swarm/leaks.sh

# press TASK BUTTON
press() { web "$one" swarm press "$1" "$2"; }
state() { told_of "$one" "$suite" "next(s['state'] for s in it['sessions'] if s['task'] == '$1')"; }
makes() { web "$one" session create --swarm "$suite" --name "$1" --engine "$2" --isolated --data "url=$shop_at/$1/" --assert "so=It is so" | handle; }

reset own "seed=47"
settles
suite=$(web "$one" swarm start --name hands --jobs 3 | handle)
other=webkit
[ -z "$chrome" ] || other=chrome
a=$(makes a webkit) b=$(makes b "$other") f=$(makes fails webkit) q=$(makes queued webkit)
for s in "$a" "$b" "$f"; do on "$s" open "$shop_at/hands/" >/dev/null; done
on "$q" open "$shop_at/hands/" --timeout 60 > "$dir/out/queued" & pq=$!
sleep 0.5

echo "The list of workers"
said=$(press a look)
front=$(echo "$said" | sed -n 's/^tab  //p')
has "$said" "it opens over the tab in front, which stays: $front" "ok  the list is open"
has "$said" "a task that runs has these buttons" "buttons  inspect take-over cancel-task pause-queue stop-run"
has "$(press queued look)" "one that waits has these" "buttons  cancel-task pause-queue stop-run"
frames=$(told_of "$one" "$looks" 'it["all_runs"]["layouts"]')
began=$(now)
steps() { for i in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20; do on "$1" report step "Step $i"; done; }
steps "$a" > "$dir/out/steps.a" & p1=$!
steps "$b" > "$dir/out/steps.b" & p2=$!
steps "$f" > "$dir/out/steps.f" & p3=$!
wait $p1 $p2 $p3
took=$(($(now) - began))
n=$(($(told_of "$one" "$looks" 'it["all_runs"]["layouts"]') - frames))
[ "$n" -le $((took / 100 + 5)) ] && ok "60 reports in $took ms have it drawn anew $n times" || no "60 reports in $took ms have it drawn at most every 100 ms" "$n times"

echo "Take over and hand back, of one"
has "$(press b take-over)" "the page of one is taken over, behind the tab in front" "tab  $front"
is "$(state b)$(state a)" "that one is paused, and no other" "pausedrunning"
has "$(on "$b" click e1)" "its helper is told" "paused  "
has "$(on "$a" read)" "the other goes on" "24 of 24 items"
sleep 0.3
has "$(press b hand-back)" "it is handed back" "ok  the list is open"
is "$(state b)" "and goes on" running
has "$(on "$b" read)" "for its helper too" "24 of 24 items"

echo "Look at one, and come back"
sleep 0.3
said=$(press a inspect)
has "$said" "its page is in front" "tab  Swarm · hands"
has "$said" "and the list out of the way" "the list is closed"
has "$(on "$a" read)" "it is live" "24 of 24 items"
has "$(press - look)" "the list has a way back" "back"
has "$(press - back)" "which leads to the tab before" "tab  $front"

echo "The person pauses the queue"
press - pause-queue >/dev/null
is "$(told_of "$one" "$suite" 'it["paused_by"]')" "it is paused by them" person
has "$(web "$one" swarm resume "$suite")" "who planned the run does not resume it" "error  the person paused the queue of run_"
sleep 0.3
press - resume-queue >/dev/null
is "$(told_of "$one" "$suite" 'it["paused"]')" "they do" False
press queued cancel-task >/dev/null
wait $pq
has "$(cat "$dir/out/queued")" "a task is cancelled: its helper hears so" "cancelled  before it was sent to the page"
has "$(web "$one" swarm status "$suite")" "and who planned it, by whom" "the person cancelled it"

echo "The run is stopped, and the person keeps two pages"
on "$f" report assert so --expected 1 --actual 2 --fail >/dev/null
has "$(on "$f" report finish)" "one fails" "has ended as failed"
sleep 0.3
press fails keep-page >/dev/null
press b take-over >/dev/null
on "$a" open "$shop_at/hands/account?delay=20000" --timeout 60 > "$dir/out/stopped" & pa=$!
sleep 1
press - stop-run >/dev/null
wait $pa
has "$(cat "$dir/out/stopped")" "what went on is answered" "cancelled  after it was sent to the page"
has "$(web "$one" swarm status "$suite")" "the run is closed" "is closed"
is "$(told_of "$one" "$suite" 'it["held"]["pages"]')" "and has no page" 0
hasnt "$(tabs)" "the tab with the two pages is not called after it" "Swarm · hands"
has "$(web "$one" swarm results "$suite" --json)" "the results say who stopped it" "the person stopped the run"
is "$(told_of "$one" "$looks" '[it["all_runs"][k] for k in ("running", "stores", "due_ms")]')" "the two pages keep their logins, and nothing else is held" "[0, 2, None]"
if [ -n "$chrome" ]; then
    is "$(drawing webkit)" "one of them is drawn in WebKit" $((base_webkit + 1))
fi
kill -0 "$app" 2>/dev/null && ok "NyX still runs" || no "NyX still runs" "$(tail -5 "$dir/out/app")"
