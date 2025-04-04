# Shared targets in the default 1080 × 700 Cronix window under Xvfb.
click() { xdotool mousemove "$1" "$2" click 1; sleep .35; }
confirm() { xdotool key Tab Return; sleep .55; }
new_job() { click 1000 27; }
save_job() { click 1000 27; }
open_first() { click 145 197; }
run_now() { click 1000 27; }
toggle_job() { click 910 27; }
delete_job() { click 767 27; }
replace_expression() {
    click 600 325  # Custom
    click 150 401
    xdotool key ctrl+a
    xdotool type --delay 15 "$1"
}
