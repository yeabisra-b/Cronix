#!/bin/sh
set -eu
test -f /.dockerenv && test "$(id -un)" = tester || exit 1
cd "$HOME"
database=.local/share/cronix/cronix.db
sql() { sqlite3 -cmd '.timeout 5000' "$database" "$1"; }
start_ui() {
    cronix &
    pid=$!
    sleep 1
    xdotool windowfocus "$(xdotool search --name '^Cronix$' | head -1)"
}
close_ui() {
    kill "$pid"
    wait "$pid" || true
}
. /checks/ui.sh
type_text() { xdotool type --delay 15 "$1"; }
check_other() { crontab -l | cmp - original; }

if [ "$1" = schedule ]; then
    printf '# other application  \nMAILTO=""\n\n1 2 * * * /bin/true  \n' > original
    crontab original
    start_ui
    new_job
    click 150 155
    type_text "Release check"
    click 150 243
    type_text "echo once >> launches; sleep 90"
    replace_expression "* * * * 9"
    save_job
    test "$(sql 'SELECT count(*) FROM jobs')" = 0
    replace_expression "0 0 31 2 *"
    save_job
    test "$(sql 'SELECT count(*) FROM jobs')" = 0
    replace_expression "* * * * *"
    click 235 325  # Explore Daily, then recover the every-minute draft.
    click 600 325
    save_job
    sleep .4
    confirm
    sleep .5
    crontab -l | grep -q '^\* \* \* \* \* /usr/lib/cronix/cronix-run '
    close_ui
    echo "Waiting for a 90-second run and a skipped schedule with the window closed"
    for i in $(seq 1 180); do
        if [ "$(sql "SELECT count(*) FROM runs WHERE result='Succeeded'")" = 1 ]; then break; fi
        sleep 1
    done
    sql 'SELECT trigger,result,code,reason,duration FROM runs'
    test "$(sql "SELECT count(*) FROM runs WHERE result='Succeeded' AND code=0 AND duration>=89000")" = 1
    test "$(sql "SELECT count(*) FROM runs WHERE result='Skipped' AND reason='Already running'")" = 1
    test "$(cat launches)" = once
    start_ui
    open_first
    run_now
    xdotool key Escape; sleep .4
    test "$(sql 'SELECT count(*) FROM runs')" = 2
    toggle_job
    confirm
    check_other
    close_ui
else
    check_other
    test "$(sql 'SELECT enabled FROM jobs')" = 0
    test "$(sql 'SELECT count(*) FROM runs')" = 2
    start_ui
    open_first
    toggle_job
    confirm
    test "$(sql 'SELECT enabled FROM jobs')" = 1
    cronix --remove-schedules --yes
    check_other
    close_ui
    start_ui
    open_first
    toggle_job
    confirm
    delete_job
    confirm
    test "$(sql 'SELECT count(*) FROM jobs')" = 0
    check_other
    close_ui
fi
