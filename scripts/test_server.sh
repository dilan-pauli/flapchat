#!/usr/bin/env bash
# Starts a throwaway Matrix server for the core's tests, and stops when interrupted.
#   scripts/test_server.sh [folder] [port]
# Needs Python 3.10 or later. Installs Synapse into the folder the first time.
set -euo pipefail
folder=${1:-target/test-server}
port=${2:-8008}
mkdir -p "$folder"
cd "$folder"
if ! [ -x venv/bin/python ]; then
  python3 -m venv venv
  venv/bin/pip install --quiet matrix-synapse
fi
rm -rf data
mkdir data
venv/bin/python -m synapse.app.homeserver --generate-config --report-stats no \
  --server-name localhost --config-path data/homeserver.yaml --data-directory data > data/setup.log 2>&1
# No public_baseurl: apps would switch to it, and tests that sit in between would be left out.
cat > data/tests.yaml <<YAML
listeners:
  - { port: $port, type: http, bind_addresses: ["127.0.0.1"], resources: [{ names: [client, media] }] }
enable_registration: true
enable_registration_without_verification: true
# Far shorter than usual, so that every test also covers replacing them.
refreshable_access_token_lifetime: 2s
user_directory: { search_all_users: true }
# Where the tests listen for pushes. Servers don't normally send those to addresses like this.
ip_range_whitelist: ['127.0.0.1/32']
rc_message: { per_second: 1000, burst_count: 1000 }
rc_registration: { per_second: 1000, burst_count: 1000 }
rc_joins: { local: { per_second: 1000, burst_count: 1000 } }
rc_invites: { per_issuer: { per_second: 1000, burst_count: 1000 }, per_user: { per_second: 1000, burst_count: 1000 }, per_room: { per_second: 1000, burst_count: 1000 } }
rc_login:
  address: { per_second: 1000, burst_count: 1000 }
  account: { per_second: 1000, burst_count: 1000 }
  failed_attempts: { per_second: 1000, burst_count: 1000 }
YAML
exec venv/bin/python -m synapse.app.homeserver --config-path data/homeserver.yaml --config-path data/tests.yaml > data/server.log 2>&1
