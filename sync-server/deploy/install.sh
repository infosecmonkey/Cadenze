#!/usr/bin/env bash
# Install or update cadenze-sync on a Debian or Ubuntu server that already
# runs Tailscale. Safe to run again: it updates to the latest code.
#
#   curl -fsSLO https://raw.githubusercontent.com/infosecmonkey/Cadenze/main/sync-server/deploy/install.sh
#   less install.sh                 # read it first
#   sudo bash install.sh            # add --firewall to also set up ufw
#
# Options:
#   --firewall             Set up ufw: deny incoming except on tailscale0 and SSH
#   --ssh-tailscale-only   With --firewall, don't allow SSH from the internet
#                          (only do this if you can already SSH over Tailscale)
#   --ref <git ref>        Build this branch or tag instead of main
#   --no-serve             Don't run `tailscale serve` (publish it yourself)
set -euo pipefail

REPO="https://github.com/infosecmonkey/Cadenze.git"
REF="main"
BASE="/opt/cadenze-sync"
PORT=8787
FIREWALL=0
SSH_TS_ONLY=0
SERVE=1

while [ $# -gt 0 ]; do
  case "$1" in
    --firewall) FIREWALL=1 ;;
    --ssh-tailscale-only) SSH_TS_ONLY=1 ;;
    --ref) REF="${2:?--ref needs a value}"; shift ;;
    --no-serve) SERVE=0 ;;
    -h|--help) sed -n '2,17p' "$0"; exit 0 ;;
    *) echo "Unknown option: $1 (see --help)" >&2; exit 2 ;;
  esac
  shift
done

step() { printf '\n\033[1;36m==> %s\033[0m\n' "$*"; }
die()  { printf '\n\033[1;31mStopped: %s\033[0m\n' "$*" >&2; exit 1; }

# --- checks -----------------------------------------------------------------
[ "$(id -u)" -eq 0 ] || die "run it with sudo: sudo bash $0"
command -v apt-get >/dev/null || die "this script is for Debian or Ubuntu (apt-get not found)"
command -v systemctl >/dev/null || die "systemd is needed"
command -v tailscale >/dev/null || die "Tailscale isn't installed. Install it first: https://tailscale.com/download/linux"
tailscale status >/dev/null 2>&1 || die "Tailscale isn't connected. Run: sudo tailscale up"
if [ "$SSH_TS_ONLY" -eq 1 ] && [ "$FIREWALL" -ne 1 ]; then
  die "--ssh-tailscale-only only makes sense with --firewall"
fi

# --- build tools ------------------------------------------------------------
step "Installing build tools"
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq build-essential pkg-config curl git ca-certificates >/dev/null

export CARGO_HOME="$BASE/cargo" RUSTUP_HOME="$BASE/rustup"
export PATH="$CARGO_HOME/bin:$PATH"
if [ ! -x "$CARGO_HOME/bin/cargo" ]; then
  step "Installing Rust (into $BASE, not system-wide)"
  mkdir -p "$BASE"
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
    | sh -s -- -y --profile minimal --no-modify-path >/dev/null
else
  rustup update stable >/dev/null 2>&1 || true
fi

# --- source and build -------------------------------------------------------
step "Getting the code ($REF)"
if [ -d "$BASE/src/.git" ]; then
  git -C "$BASE/src" fetch -q --depth 1 origin "$REF"
  git -C "$BASE/src" checkout -q --force FETCH_HEAD
else
  git clone -q --depth 1 --branch "$REF" "$REPO" "$BASE/src"
fi
echo "At $(git -C "$BASE/src" log -1 --format='%h %s')"

step "Building cadenze-sync (the first build takes a few minutes)"
(cd "$BASE/src/sync-server" && CARGO_TARGET_DIR="$BASE/target" cargo build --release --locked -q)
install -m 0755 "$BASE/target/release/cadenze-sync" /usr/local/bin/cadenze-sync

# --- service ----------------------------------------------------------------
step "Setting up the service"
if ! id cadenze-sync >/dev/null 2>&1; then
  useradd --system --home /var/lib/cadenze-sync --shell /usr/sbin/nologin cadenze-sync
fi
install -m 0644 "$BASE/src/sync-server/deploy/cadenze-sync.service" /etc/systemd/system/cadenze-sync.service
systemctl daemon-reload
systemctl enable -q cadenze-sync
systemctl restart cadenze-sync

ok=0
for _ in $(seq 1 15); do
  if curl -fsS "http://127.0.0.1:$PORT/v1/health" >/dev/null 2>&1; then ok=1; break; fi
  sleep 1
done
[ "$ok" -eq 1 ] || die "the service didn't start. See: journalctl -u cadenze-sync -n 50"
echo "Running: $(curl -fsS "http://127.0.0.1:$PORT/v1/health")"

# --- tailnet ----------------------------------------------------------------
URL=""
if [ "$SERVE" -eq 1 ]; then
  step "Publishing it on your tailnet (tailscale serve)"
  if ! tailscale serve --bg "$PORT"; then
    echo "tailscale serve didn't finish. If it mentions HTTPS certificates, turn them on in the"
    echo "Tailscale admin console (DNS -> HTTPS Certificates), then run: sudo tailscale serve --bg $PORT"
  fi
  URL="$(tailscale serve status 2>/dev/null | grep -o 'https://[^ ]*' | head -1 || true)"
  URL="${URL%/}"
fi

# --- firewall ---------------------------------------------------------------
if [ "$FIREWALL" -eq 1 ]; then
  step "Firewall (ufw)"
  apt-get install -y -qq ufw >/dev/null
  ufw default deny incoming >/dev/null
  ufw default allow outgoing >/dev/null
  ufw allow in on tailscale0 >/dev/null
  if [ "$SSH_TS_ONLY" -eq 1 ]; then
    ufw delete allow 22/tcp >/dev/null 2>&1 || true
    ufw delete allow OpenSSH >/dev/null 2>&1 || true
    echo "SSH is only reachable over Tailscale."
  else
    ufw allow 22/tcp >/dev/null
  fi
  ufw --force enable >/dev/null
  ufw status verbose | sed -n '1,20p'
  echo "Also check your hosting provider's firewall panel: nothing for Cadenze needs to be open there."
fi

# --- done -------------------------------------------------------------------
step "Done"
echo "cadenze-sync is listening on 127.0.0.1:$PORT only; nothing is open to the internet for it."
if [ -n "$URL" ]; then
  echo "Server address for Cadenze:  $URL"
  echo "Check from one of your Macs:  curl $URL/v1/health"
fi
cat <<EOF

Next, for each Mac, make a one-time code (valid 24 hours):
  sudo -u cadenze-sync cadenze-sync add-device "Office Mac"
and enter it in Cadenze under Settings -> Sync.

Other commands:
  sudo -u cadenze-sync cadenze-sync devices
  sudo -u cadenze-sync cadenze-sync revoke "Old laptop"
  journalctl -u cadenze-sync -f          # the service's log
To update later, run this script again.
EOF
