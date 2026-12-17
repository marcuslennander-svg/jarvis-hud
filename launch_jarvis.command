#!/bin/zsh
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"

if [ -d "$SCRIPT_DIR/J.A.R.V.I.S..app" ]; then
  open "$SCRIPT_DIR/J.A.R.V.I.S..app"
elif [ -x "$SCRIPT_DIR/src-tauri/target/release/jarvis-hud" ]; then
  "$SCRIPT_DIR/src-tauri/target/release/jarvis-hud" &
else
  "$SCRIPT_DIR/build_jarvis.sh"
  open "$SCRIPT_DIR/J.A.R.V.I.S..app"
fi
