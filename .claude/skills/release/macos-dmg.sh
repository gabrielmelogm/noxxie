#!/usr/bin/env bash
# Optional Intel test build in the Docker-OSX VM on this Linux host.
# GitHub Actions builds and publishes the universal DMG for releases.
#
#   macos-dmg.sh start-vm               starts the VM and waits for its SSH
#   macos-dmg.sh build <tag>            copies the tag's code to the VM and starts the build
#   macos-dmg.sh status                 running | exit=<code> | unreachable
#   macos-dmg.sh fetch <tag>            checks the .app and brings the .dmg to ~/noxxie-builds
set -euo pipefail

CONTAINER=macos
SSH_PORT=50922
VM_USER=${MACOS_VM_USER:-gabrielmelo}
OUT=${MACOS_DMG_DIR:-$HOME/noxxie-builds}

vm() { ssh -p "$SSH_PORT" -o BatchMode=yes -o ConnectTimeout=10 "$VM_USER@localhost" "$@"; }
version_of() { echo "${1#v}"; }

start_vm() {
  if vm true 2>/dev/null; then echo "A VM já está no ar."; return; fi
  # The VM's window needs the X cookie of this login session, which changes at every login.
  # The macOS disk lives in the container itself: never recreate it (docker rm/run).
  if [[ -n "${XAUTHORITY:-}" && -f "$XAUTHORITY" ]]; then
    local cookie
    cookie=$(mktemp)
    cp "$XAUTHORITY" "$cookie" && chmod 600 "$cookie"
    docker cp -a "$cookie" "$CONTAINER:/home/arch/.Xauthority"
    rm -f "$cookie"
  fi
  docker start "$CONTAINER" >/dev/null
  for _ in $(seq 1 60); do
    if vm true 2>/dev/null; then echo "VM no ar."; return; fi
    sleep 10
  done
  echo "A VM não respondeu ao SSH em 10 minutos. Veja a janela do QEMU (talvez o macOS esteja esperando algo na tela)." >&2
  exit 1
}

build() {
  local tag=$1
  git rev-parse -q --verify "refs/tags/$tag" >/dev/null || git fetch origin tag "$tag" --quiet
  # Only the tracked files of the tag. The Rust cache stays in ~/noxxie-target between versions.
  git archive --format=tar --prefix=noxxie/ "$tag" | vm 'rm -rf ~/noxxie && tar -xf - -C ~'
  vm 'cat > ~/noxxie-build.sh <<"EOF"
#!/bin/zsh
export PATH=$HOME/.local/node/bin:$HOME/.cargo/bin:/usr/bin:/bin:/usr/sbin:/sbin
# CI=true: the .dmg is laid out without scripting Finder, which SSH cannot be allowed to do.
export CI=true CARGO_TARGET_DIR=$HOME/noxxie-target
cd ~/noxxie || exit 1
npm ci --no-audit --no-fund || { echo "exit=1"; exit 1; }
cd apps/desktop && npx tauri build --target x86_64-apple-darwin --bundles app,dmg
echo "exit=$?"
EOF
chmod +x ~/noxxie-build.sh
nohup ~/noxxie-build.sh > ~/noxxie-build.log 2>&1 < /dev/null & disown'
  echo "Build iniciado na VM. Log: ~/noxxie-build.log"
}

status() {
  local out
  out=$(vm 'grep -E "^exit=" ~/noxxie-build.log; pgrep -f noxxie-build.sh >/dev/null && echo running; true' 2>/dev/null) || { echo unreachable; return; }
  case "$out" in
    *exit=*) grep -oE 'exit=[0-9]+' <<<"$out" | tail -1 ;;
    *running*) echo running ;;
    *) echo "stopped" ;;
  esac
}

fetch() {
  local tag=$1 product name bundle
  product=$(git show "$tag:apps/desktop/src-tauri/tauri.conf.json" | node -p 'JSON.parse(require("node:fs").readFileSync(0, "utf8")).productName')
  name="${product}_$(version_of "$tag")_x64.dmg"
  bundle='~/noxxie-target/x86_64-apple-darwin/release/bundle'
  # Ad-hoc signed with the hardened runtime, the microphone and camera entitlements, macOS 14+.
  vm "codesign -dv --entitlements - $bundle/macos/'$product.app' 2>&1 | grep -E 'flags=|audio-input|camera'; \
      /usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' -c 'Print :LSMinimumSystemVersion' $bundle/macos/'$product.app'/Contents/Info.plist; \
      ls -l $bundle/dmg/'$name'"
  mkdir -p "$OUT"
  scp -P "$SSH_PORT" -q "$VM_USER@localhost:${bundle#\~/}/dmg/$name" "$OUT/$name"
  sha256sum "$OUT/$name"
}

case "${1:-}" in
  start-vm) start_vm ;;
  build) build "${2:?tag}" ;;
  status) status ;;
  fetch) fetch "${2:?tag}" ;;
  *) sed -n '2,8p' "$0"; exit 2 ;;
esac
