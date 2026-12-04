#!/usr/bin/env bash
# Runs once, when the Postgres data volume is empty (first start).
# One database per service, each owned by its own role that can only connect to it.
set -euo pipefail

create_service_db() {
    local name="$1" password="$2"

    psql -v ON_ERROR_STOP=1 --username "$POSTGRES_USER" --dbname postgres \
        -v name="$name" -v password="$password" <<-'EOSQL'
		CREATE ROLE :"name" LOGIN PASSWORD :'password';
		CREATE DATABASE :"name" OWNER :"name";
		REVOKE ALL ON DATABASE :"name" FROM PUBLIC;
	EOSQL
}

# Every role may connect to the default `postgres` database unless told otherwise.
psql -v ON_ERROR_STOP=1 --username "$POSTGRES_USER" --dbname postgres \
    -c 'REVOKE CONNECT ON DATABASE postgres FROM PUBLIC;'

create_service_db posts "${POSTS_DB_PASSWORD:?POSTS_DB_PASSWORD must be set}"
