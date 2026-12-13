#!/usr/bin/env bash
# First install of helm-relay on the VPS (specs/relay.md §6.4), as root, from this directory; safe to run again.
# Usage: install.sh [helm-deploy public key file]
set -euo pipefail
cd "$(dirname "$0")"

if [[ $EUID -ne 0 ]]; then
    echo "run as root" >&2
    exit 1
fi
deploy_key=${1:-}

if ! id helm-relay &>/dev/null; then
    useradd --system --user-group --no-create-home --home-dir /nonexistent --shell /usr/sbin/nologin helm-relay
fi
if ! id helm-deploy &>/dev/null; then
    useradd --user-group --create-home --shell /bin/bash helm-deploy
fi

install -d -o root -g root -m 755 /var/lib/helm-relay /etc/helm-relay
install -d -o helm-deploy -g helm-deploy -m 755 /var/lib/helm-relay/pages
install -d -o helm-deploy -g helm-deploy -m 700 /var/lib/helm-relay/incoming
if [[ ! -e /etc/helm-relay/rooms ]]; then
    printf '# Rooms this relay serves: one room id per line (helm › Preferences › Phone).\n' > /etc/helm-relay/rooms
    chmod 644 /etc/helm-relay/rooms
fi

install -o root -g root -m 755 helm-relay-deploy /usr/local/bin/helm-relay-deploy
visudo -cf helm-deploy.sudoers
install -o root -g root -m 440 helm-deploy.sudoers /etc/sudoers.d/helm-deploy

if [[ -n $deploy_key ]]; then
    install -d -o helm-deploy -g helm-deploy -m 700 /home/helm-deploy/.ssh
    printf 'restrict,command="/usr/local/bin/helm-relay-deploy" %s\n' "$(cat "$deploy_key")" > /home/helm-deploy/.ssh/authorized_keys
    chown helm-deploy:helm-deploy /home/helm-deploy/.ssh/authorized_keys
    chmod 600 /home/helm-deploy/.ssh/authorized_keys
fi

install -o root -g root -m 644 helm-relay.service /etc/systemd/system/helm-relay.service
systemctl daemon-reload
systemctl enable helm-relay
if [[ -x /usr/local/bin/helm-relay ]]; then
    systemctl restart helm-relay
else
    echo "no /usr/local/bin/helm-relay yet: deploy one (ssh helm-deploy@<host> binary < helm-relay), it starts the service"
fi

if ! command -v caddy &>/dev/null; then
    apt-get install -y debian-keyring debian-archive-keyring apt-transport-https curl gnupg
    curl -1sLf https://dl.cloudsmith.io/public/caddy/stable/gpg.key \
        | gpg --batch --yes --dearmor -o /usr/share/keyrings/caddy-stable-archive-keyring.gpg
    curl -1sLf https://dl.cloudsmith.io/public/caddy/stable/debian.deb.txt \
        > /etc/apt/sources.list.d/caddy-stable.list
    chmod o+r /usr/share/keyrings/caddy-stable-archive-keyring.gpg /etc/apt/sources.list.d/caddy-stable.list
    apt-get update
    apt-get install -y caddy
fi
caddy validate --adapter caddyfile --config Caddyfile
install -o root -g root -m 644 Caddyfile /etc/caddy/Caddyfile
systemctl enable caddy
systemctl reload-or-restart caddy
