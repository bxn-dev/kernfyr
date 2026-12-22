#!/bin/sh
set -eu
umask 077
cd /app

if [ ! -e storage/app.key ]; then
    ./bin/updater key:generate --show > storage/app.key.new
    mv storage/app.key.new storage/app.key
fi
APP_KEY=$(cat storage/app.key)
export APP_KEY

if [ "$#" -eq 0 ]; then
    ./bin/updater migrate --force
fi
exec ./bin/updater "$@"
