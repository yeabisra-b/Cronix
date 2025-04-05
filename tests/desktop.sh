#!/bin/sh
# Inside a fresh test image with the package installed, exercise the script editor.
set -eu
test -f /.dockerenv && test "$(id -un)" = tester || exit 1
cd "$HOME"
sql() { sqlite3 -cmd '.timeout 5000' .local/share/cronix/cronix.db "$1"; }
. /checks/ui.sh
cronix &
pid=$!
trap 'kill "$pid" || true' EXIT
sleep 1
xdotool windowfocus "$(xdotool search --name '^Cronix$' | head -1)"
click 1017 666
test "$(sql "SELECT value FROM preferences WHERE key='appearance'")" = 2
new_job
save_job  # Inline errors should clear when the required fields are filled.
click 150 155
xdotool type "Weekday backup"
click 637 205
click 150 243
script="$HOME/weekday backup.sh"
xdotool type "$script"
replace_expression "15 6 * * 1-5"
click 353 325  # Weekly must adopt the entered time.
save_job
confirm
test "$(sql 'SELECT count(*) FROM jobs')" = 0
printf '#!/bin/sh\necho worked >> proof\n' > "$script"
chmod 700 "$script"
click 996 106
save_job
confirm
crontab -l | grep -q '^15 6 \* \* 1-5 /usr/lib/cronix/cronix-run '
test "$(sql 'SELECT script FROM job_revisions')" = 1
open_first
run_now
xdotool key Escape; sleep .4
test ! -e proof
test "$(sql 'SELECT count(*) FROM runs')" = 0
run_now
confirm
test "$(cat proof)" = worked
test "$(sql "SELECT count(*) FROM runs WHERE result='Succeeded' AND trigger='Manual'")" = 1
# Interrupt the headless runner while a harmless foreground script sleeps.
printf '#!/bin/sh\nsleep 1\n' > "$script"
/usr/lib/cronix/cronix-run "$(sql 'SELECT id FROM jobs')" 1 &
runner=$!
sleep .3
test "$(sql "SELECT count(*) FROM runs WHERE result='Running'")" = 1
kill "$runner"
wait "$runner" || true
sleep 5
test "$(sql "SELECT count(*) FROM runs WHERE result='Interrupted'")" = 1
delete_job
confirm
test "$(sql 'SELECT count(*) FROM jobs')" = 0
test -x "$script"
test -z "$(crontab -l)"
echo "Script, cancellation, interruption and deletion checks passed"

