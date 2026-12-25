#!/bin/sh
# Installs the Spielstand agent for the current user and pairs it with the server.
#
#   curl -fsSL __SPIELSTAND_SERVER__/install.sh | sh -s -- <pairing-code>
#
# On a PC that is already paired with this server it updates the agent; no code is needed:
#
#   curl -fsSL __SPIELSTAND_SERVER__/install.sh | sh
#
# No root needed: the binary goes to ~/.local/bin, the service is a systemd user unit.
# Environment: SPIELSTAND_NAME (device name), SPIELSTAND_NO_SYSTEMD=1 (skip the service),
# SPIELSTAND_LANG (de or en, instead of the session's language).
set -eu

# In a function called at the very end, so that a download cut off in the middle does nothing.
main() {
  SERVER="__SPIELSTAND_SERVER__"
  VERSION="__SPIELSTAND_VERSION__"
  CODE="${1:-}"

  # The language as the agent chooses it (crates/agent/src/lang.rs): the first one set decides.
  LANGUAGE_SET="${SPIELSTAND_LANG:-${LC_ALL:-${LC_MESSAGES:-${LANG:-}}}}"
  # say and fail take the German and the English text.
  pick() { case "$LANGUAGE_SET" in [dD][eE]*) printf '%s' "$1" ;; *) printf '%s' "$2" ;; esac; }
  say() { printf '%s\n' "$(pick "$1" "$2")"; }
  fail() { printf 'spielstand: %s\n' "$(pick "$1" "$2")" >&2; exit 1; }

  CONFIG_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/spielstand"
  [ -z "${SPIELSTAND_AGENT_HOME:-}" ] || CONFIG_DIR="$SPIELSTAND_AGENT_HOME/config"
  # Paired at all, under whatever address: the same server is often reachable under several
  # (http://homeserver:8467 and https://spielstand.home behind a proxy).
  PAIRED=0
  [ -f "$CONFIG_DIR/agent.toml" ] && PAIRED=1

  [ -n "$CODE" ] || [ "$PAIRED" = 1 ] ||
    fail "Kopplungscode fehlt: curl -fsSL $SERVER/install.sh | sh -s -- <code>" \
      "the pairing code is missing: curl -fsSL $SERVER/install.sh | sh -s -- <code>"
  [ "$(id -u)" != 0 ] ||
    fail "bitte als normaler Benutzer ausführen, nicht als root" "run this as a normal user, not as root"
  command -v curl >/dev/null 2>&1 || fail "curl wird gebraucht" "curl is needed"

  case "$(uname -m)" in
    x86_64 | amd64) ARCH=x86_64 ;;
    aarch64 | arm64) ARCH=aarch64 ;;
    *) fail "Architektur $(uname -m) wird nicht unterstützt" "$(uname -m) is not supported" ;;
  esac

  BIN_DIR="${XDG_BIN_HOME:-$HOME/.local/bin}"
  BIN="$BIN_DIR/spielstand-agent"
  mkdir -p "$BIN_DIR"

  say "Lade Spielstand-Agent $VERSION ($ARCH) …" "Downloading Spielstand agent $VERSION ($ARCH) …"
  # Next to its place: /tmp may not allow running programs, and there it is replaced in one step.
  TMP="$(mktemp "$BIN_DIR/.spielstand-agent.XXXXXX")"
  trap 'rm -f "$TMP"' EXIT
  curl -fsSL "$SERVER/download/agent/$ARCH" -o "$TMP"
  chmod 0755 "$TMP"
  # A page of a proxy, or a build for another system, must not take the place of a working agent.
  case "$("$TMP" --version 2>/dev/null)" in
    "spielstand-agent "*) ;;
    *) fail "was $SERVER geschickt hat, ist kein Agent, der hier läuft. Nichts wurde geändert" \
      "what $SERVER sent is no agent that runs here. Nothing was changed" ;;
  esac
  mv "$TMP" "$BIN"
  trap - EXIT

  pair() {
    NAME="${SPIELSTAND_NAME:-}"
    if [ "$PAIRED" = 1 ] && [ -z "$NAME" ]; then
      # Pairing again keeps the device and its name.
      "$BIN" pair --server "$SERVER" --code "$CODE"
      return
    fi
    if [ -z "$NAME" ]; then
      NAME="$(hostname 2>/dev/null || cat /etc/hostname 2>/dev/null || echo pc)"
      if [ -r /dev/tty ] && [ -t 1 ]; then
        printf '%s [%s]: ' "$(pick "Name für dieses Gerät" "Name for this device")" "$NAME"
        read -r ANSWER </dev/tty || ANSWER=""
        [ -n "$ANSWER" ] && NAME="$ANSWER"
      fi
    fi
    "$BIN" pair --server "$SERVER" --code "$CODE" --name "$NAME"
  }

  if [ -n "$CODE" ]; then
    pair
  else
    say "Bereits gekoppelt: nur der Agent wird aktualisiert." "Paired already: only the agent is updated."
  fi

  if [ "${SPIELSTAND_NO_SYSTEMD:-0}" != 1 ] && command -v systemctl >/dev/null 2>&1; then
    UNIT_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
    mkdir -p "$UNIT_DIR"
    cat >"$UNIT_DIR/spielstand-agent.service" <<UNIT
[Unit]
Description=Spielstand agent: keeps game saves in sync with $SERVER
After=network-online.target

[Service]
ExecStart=$BIN run
Restart=on-failure
RestartSec=10
# A background service: the PC in use comes first.
Nice=10
IOSchedulingClass=idle
CPUQuota=100%

[Install]
WantedBy=default.target
UNIT
    systemctl --user daemon-reload
    systemctl --user enable spielstand-agent.service
    # restart, not start: after an update the old agent would keep running.
    systemctl --user restart spielstand-agent.service
    say "Dienst läuft: systemctl --user status spielstand-agent" \
      "The service runs: systemctl --user status spielstand-agent"
  else
    say "Ohne systemd: starte den Agent mit '$BIN run'" "Without systemd: start the agent with '$BIN run'"
  fi

  say "" ""
  say "Fertig: Spielstand-Agent $VERSION, gekoppelt mit $SERVER." \
    "Done: Spielstand agent $VERSION, paired with $SERVER."
  say "Optional für Steam-Spiele (lädt vor dem Start, sichert danach):" \
    "Optional for Steam games (loads before the start, backs up afterwards):"
  say "  Startoption: $BIN launch %command%" "  Launch option: $BIN launch %command%"
}

main "$@"
