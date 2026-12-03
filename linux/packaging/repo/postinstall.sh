#!/bin/sh
# The package's post-install and post-upgrade hook (nfpm.yaml): restarts the herder user
# services that run /usr/bin/herder (linux/packaging/restart-services.sh in herder's repo). Never fails the transaction.
/usr/lib/herder/restart-services || true
