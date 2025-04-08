#!/bin/sh
# Run from the project root after packaging. All cron writes stay inside containers.
set -eu
package=$(realpath "${1:-dist/cronix_0.2.0_amd64.deb}")
test -f "$package"
check_distribution() {
    docker build --build-arg BASE="$1" -t "cronix-check-$2" -f tests/Dockerfile tests
    docker run --rm --network none --env DISPLAY=:99 \
        -v "$package:/tmp/cronix.deb:ro" -v "$PWD/tests:/checks:ro" \
        "cronix-check-$2" sh -ec '
            dpkg -i /tmp/cronix.deb
            Xvfb :99 -screen 0 1280x850x24 -ac &
            sleep 1
            runuser -u tester -- sh /checks/desktop.sh
        '
    docker run --rm --network none --env DISPLAY=:99 \
        -v "$package:/tmp/cronix.deb:ro" -v "$PWD/tests:/checks:ro" \
        "cronix-check-$2" sh /checks/container.sh
}
check_distribution debian:trixie-slim debian &
debian_pid=$!
check_distribution ubuntu:26.04 ubuntu &
ubuntu_pid=$!
rc=0
wait "$debian_pid" || rc=1
wait "$ubuntu_pid" || rc=1
exit "$rc"
