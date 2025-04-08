#!/bin/sh
set -eu
test -f /.dockerenv
. /etc/os-release
echo "Testing $PRETTY_NAME"
# Use the same payload under a prerelease version to exercise a dpkg upgrade.
dpkg-deb -R /tmp/cronix.deb /tmp/earlier
sed -i '/^Version:/s/$/~test/' /tmp/earlier/DEBIAN/control
dpkg-deb -Zgzip -z1 -b /tmp/earlier /tmp/earlier.deb
dpkg -i /tmp/earlier.deb
Xvfb :99 -screen 0 1280x850x24 -ac &
sleep 1
cron
runuser -u tester -- sh /checks/journey.sh schedule
dpkg -i /tmp/cronix.deb
runuser -u tester -- sh /checks/journey.sh delete
dpkg -r cronix
runuser -u tester -- sh -c 'crontab -l | cmp - "$HOME/original"'
echo "$PRETTY_NAME passed"
