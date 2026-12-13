#!/usr/bin/env bash
# Run the KalimantanBio api-server against the Postgres database instead of the
# bundled 5-species fixture.
#
# Why: Django and the Rust api-server must resolve the SAME species ids. With the
# fixture, api-server only knows ids 1-5 (Pongo pygmaeus, Panthera tigris, ...),
# so every other id answers 404 and the Module 2 UI shows "species not found".
# Reading the database removes that mismatch: the catalog is the production copy
# loaded by `manage.py seed_from_production` (125 species, real taxonomy).
#
# Usage:
#   ./scripts/run-api-server-db.sh                  # port 3000
#   PORT=3001 ./scripts/run-api-server-db.sh        # another port
#   DATABASE_URL=postgres://... ./scripts/run-api-server-db.sh   # explicit DB
#
# The Django env file is the source of truth for credentials, so this never
# hardcodes a password.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(dirname "$SCRIPT_DIR")"
DJANGO_ENV="${DJANGO_ENV:-/home/kiana/biodiversitas_borneo_production/.envs/.local/.postgres}"

if [ -z "${DATABASE_URL:-}" ]; then
  if [ ! -f "$DJANGO_ENV" ]; then
    echo "error: $DJANGO_ENV not found; set DATABASE_URL explicitly" >&2
    exit 1
  fi
  # shellcheck disable=SC1090
  set -a; . "$DJANGO_ENV"; set +a
  : "${POSTGRES_USER:?missing in $DJANGO_ENV}"
  : "${POSTGRES_PASSWORD:?missing in $DJANGO_ENV}"
  : "${POSTGRES_DB:?missing in $DJANGO_ENV}"
  # Django runs inside Docker and reaches Postgres as `postgres`; from the host
  # the same database is published on localhost:5432.
  DATABASE_URL="postgres://${POSTGRES_USER}:${POSTGRES_PASSWORD}@localhost:5432/${POSTGRES_DB}"
  export DATABASE_URL
fi

export PORT="${PORT:-3000}"

cd "$REPO_ROOT"
echo "api-server: DATABASE_URL host=localhost db=$POSTGRES_DB port=$PORT" >&2
exec ./target/debug/api-server
