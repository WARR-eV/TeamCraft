#!/usr/bin/env bash
# Snapshot, reset and refresh of a hosted TeamCraft live demo
# (docs/src/admin/live-demo.md).
#
#   sudo bash demo.sh snapshot     after scripts/seed-demo.sh: dump the demo database
#   sudo bash demo.sh reset        put the database back to that snapshot
#   sudo bash demo.sh update       pull the newest image of TEAMCRAFT_VERSION, then
#                                  reset – the nightly job (cron or a systemd timer)
#   sudo bash demo.sh reseed SRC   new demo data: pull the image, empty the database,
#                                  seed it with SRC/scripts/seed-demo.sh (SRC = a
#                                  checkout of the TeamCraft repository that fits the
#                                  image) and take a new snapshot
#
# Runs in the installation directory of deploy/install.sh (INSTALL_DIR,
# default /opt/teamcraft) and talks to the database container – the TeamCraft
# image has no PostgreSQL tools. No Docker volume is removed. The vault stays
# as it is: the demo account cannot write to it, and its cached 3D previews
# stay warm.
#
# Environment: INSTALL_DIR (/opt/teamcraft), SNAPSHOT ($INSTALL_DIR/demo/demo-db.dump);
# for reseed also BASE_URL (http://127.0.0.1:8080), ADMIN_PASSWORD_FILE
# ($INSTALL_DIR/secrets/admin_password) and DEMO_PASSWORD (default: the
# TEAMCRAFT_DEMO_PASSWORD of $INSTALL_DIR/teamcraft.env).
set -euo pipefail

INSTALL_DIR=${INSTALL_DIR:-/opt/teamcraft}
SNAPSHOT=${SNAPSHOT:-$INSTALL_DIR/demo/demo-db.dump}
BASE_URL=${BASE_URL:-http://127.0.0.1:8080}

cd "$INSTALL_DIR"
if [[ ! -f docker-compose.yml ]]; then
    echo "no docker-compose.yml in $INSTALL_DIR (set INSTALL_DIR)" >&2
    exit 1
fi

# An empty schema: also works after an upgrade – the server applies the
# newer migrations again when it starts, whereas pg_restore --clean would
# leave their tables behind.
empty_database() {
    docker compose exec -T db psql -U teamcraft -d teamcraft -v ON_ERROR_STOP=1 -q \
        -c 'DROP SCHEMA public CASCADE' -c 'CREATE SCHEMA public'
}

snapshot() {
    mkdir -p "$(dirname "$SNAPSHOT")"
    docker compose exec -T db pg_dump -U teamcraft -Fc teamcraft >"$SNAPSHOT.tmp"
    mv "$SNAPSHOT.tmp" "$SNAPSHOT"
    echo "snapshot written: $SNAPSHOT ($(wc -c <"$SNAPSHOT") bytes)"
}

reset() {
    if [[ ! -s $SNAPSHOT ]]; then
        echo "no snapshot at $SNAPSHOT – run '$0 snapshot' after seeding" >&2
        exit 1
    fi
    echo "$(date -Is) resetting the demo to $SNAPSHOT"
    docker compose stop teamcraft
    # whatever happens below, the demo comes back up – with the newest
    # pulled image (`up -d` recreates the container when the image changed)
    trap 'docker compose up -d teamcraft' EXIT
    empty_database
    docker compose exec -T db pg_restore -U teamcraft -d teamcraft --single-transaction --exit-on-error <"$SNAPSHOT"
    echo "$(date -Is) reset done"
}

pull() {
    docker compose pull teamcraft || echo "$(date -Is) pulling the image failed – keeping the current one"
}

# The value of a variable in teamcraft.env (last assignment, quotes removed).
env_value() {
    sed -n "s/^$1=//p" teamcraft.env 2>/dev/null | tail -n 1 | sed -e 's/^"\(.*\)"$/\1/' -e "s/^'\(.*\)'$/\1/"
}

wait_ready() {
    local i
    for ((i = 0; i < 90; i++)); do
        if curl -fsS --max-time 5 "$BASE_URL/readyz" >/dev/null 2>&1; then
            return 0
        fi
        sleep 2
    done
    echo "TeamCraft does not answer on $BASE_URL/readyz (set BASE_URL)" >&2
    exit 1
}

reseed() {
    local src=$1 admin_pw demo_pw out
    if [[ ! -f $src/scripts/seed-demo.sh ]]; then
        echo "no scripts/seed-demo.sh in '$src' – give the path of a TeamCraft checkout" >&2
        exit 1
    fi
    admin_pw=${ADMIN_PASSWORD_FILE:-$INSTALL_DIR/secrets/admin_password}
    if [[ ! -r $admin_pw ]]; then
        echo "the administrator's password file $admin_pw is missing (set ADMIN_PASSWORD_FILE)" >&2
        exit 1
    fi
    demo_pw=${DEMO_PASSWORD:-$(env_value TEAMCRAFT_DEMO_PASSWORD)}
    if [[ -z $demo_pw ]]; then
        echo "set DEMO_PASSWORD, or TEAMCRAFT_DEMO_PASSWORD in teamcraft.env" >&2
        exit 1
    fi
    pull
    echo "$(date -Is) emptying the demo database"
    docker compose stop teamcraft
    empty_database
    docker compose up -d teamcraft
    wait_ready
    # the administrator the seed signs in as; with TEAMCRAFT_BOOTSTRAP_ADMIN_*
    # the server has created it already
    if out=$(docker compose exec -T teamcraft teamcraft user create --username admin --role admin \
        --display-name "Alex Morgan" <"$admin_pw" 2>&1); then
        echo "created the administrator admin"
    elif grep -q "already taken" <<<"$out"; then
        echo "the administrator admin exists already"
    else
        echo "$out" >&2
        exit 1
    fi
    echo "$(date -Is) seeding from $src (several minutes)"
    (cd "$src" && BASE_URL=$BASE_URL ADMIN_PASSWORD_FILE=$admin_pw DEMO_PASSWORD=$demo_pw \
        bash scripts/seed-demo.sh)
    snapshot
    echo "$(date -Is) reseed done"
}

case ${1:-} in
snapshot) snapshot ;;
reset) reset ;;
update)
    pull
    reset
    ;;
reseed) reseed "${2:?usage: $0 reseed <path of a TeamCraft checkout>}" ;;
*)
    echo "usage: $0 snapshot|reset|update|reseed <checkout>" >&2
    exit 2
    ;;
esac
