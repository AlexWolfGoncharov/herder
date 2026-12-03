#!/bin/sh
# Restarts the herder services that run the packaged /usr/bin/herder, after the package
# manager replaced it, so they run the new version. The packages (deb, rpm, pacman: repo/ and
# aur/) install this as /usr/lib/herder/restart-services and run it, as root, after every
# install and upgrade.
#
# For each user whose systemd user manager runs (logged in, or lingering), it asks that
# manager, with `systemctl --user -M USER@`, to try-restart herder.service, herder-hub.service
# and the legacy herder-vault.service. It only touches a unit whose ExecStart is
# /usr/bin/herder (one running ~/.local/bin/herder from the install script was not upgraded),
# and try-restart leaves a stopped unit stopped. It is the restart `herder service restart`
# does: agent sessions run in their own scopes, so they keep running. --no-block keeps the
# package transaction from waiting on a daemon's shutdown.
#
# Where it can't restart a unit (the package manager runs inside that unit, so the restart
# would kill it mid-transaction) it prints the command to run instead. It never fails the
# package transaction, and does nothing without systemd (a container, another init).

restart_all() {
  [ -d /run/systemd/system ] || return 0
  command -v systemctl >/dev/null 2>&1 || return 0
  command -v loginctl >/dev/null 2>&1 || return 0
  # UID USER [LINGER STATE]
  loginctl list-users --no-legend 2>/dev/null | while read -r _ user _; do
    for unit in herder.service herder-hub.service herder-vault.service; do
      exec_start=$(timeout 10 systemctl --user -M "$user@" show -P ExecStart "$unit" 2>/dev/null) ||
        continue
      case "$exec_start" in
        *"path=/usr/bin/herder ;"*) ;;
        *) continue ;;
      esac
      if timeout 10 systemctl --user -M "$user@" is-active --quiet "$unit" 2>/dev/null; then
        if grep -q "/$unit\$" /proc/$$/cgroup 2>/dev/null; then
          echo "herder: run 'systemctl --user restart $unit' as $user to run the new herder"
        elif timeout 10 systemctl --user -M "$user@" try-restart --no-block "$unit" 2>/dev/null; then
          echo "herder: restarted $unit of $user"
        else
          echo "herder: could not restart $unit of $user; run 'systemctl --user restart $unit' as $user"
        fi
      fi
    done
  done
}

restart_all
exit 0
