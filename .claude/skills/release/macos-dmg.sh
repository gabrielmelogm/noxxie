#!/usr/bin/env bash
# The macOS build of a release, made outside the CI: in the macOS VM of the
# Docker container `macos` (Docker-OSX), on the Linux host that runs it.
#
#   macos-dmg.sh start-vm               starts the VM and waits for its SSH
#   macos-dmg.sh build <tag>            copies the tag's code to the VM and starts the build
#   macos-dmg.sh status                 running | exit=<code> | unreachable
#   macos-dmg.sh fetch <tag>            checks the .app and brings the .dmg to ~/noxxie-builds
#   macos-dmg.sh publish <tag> [--latest]
#                                       bucket (releases/<tag>/, and releases/latest/ with
#                                       --latest), then the GitHub release: the .dmg, the
#                                       SHA256SUMS and the macOS row of "Qual arquivo baixar?"
#
# publish needs FILES_ACCESS_KEY_ID and FILES_SECRET_ACCESS_KEY in the environment: the
# bucket is a Lightsail bucket, which only takes its own access keys (not IAM).
set -euo pipefail

CONTAINER=macos
SSH_PORT=50922
VM_USER=${MACOS_VM_USER:-gabrielmelo}
REPO=gabrielmelogm/noxxie
BUCKET=disc-voice-files-481116707314
REGION=sa-east-1
OUT=${MACOS_DMG_DIR:-$HOME/noxxie-builds}

vm() { ssh -p "$SSH_PORT" -o BatchMode=yes -o ConnectTimeout=10 "$VM_USER@localhost" "$@"; }
version_of() { echo "${1#v}"; }
dmg_name() { echo "noxxie_$(version_of "$1")_x64.dmg"; }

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
  local tag=$1 name bundle
  name=$(dmg_name "$tag")
  bundle='~/noxxie-target/x86_64-apple-darwin/release/bundle'
  # Ad-hoc signed with the hardened runtime, the microphone and camera entitlements, macOS 14+.
  vm "codesign -dv --entitlements - $bundle/macos/noxxie.app 2>&1 | grep -E 'flags=|audio-input|camera'; \
      /usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' -c 'Print :LSMinimumSystemVersion' $bundle/macos/noxxie.app/Contents/Info.plist; \
      ls -l $bundle/dmg/$name"
  mkdir -p "$OUT"
  scp -P "$SSH_PORT" -q "$VM_USER@localhost:${bundle#\~/}/dmg/$name" "$OUT/$name"
  sha256sum "$OUT/$name"
}

publish() {
  local tag=$1 latest=${2:-} name file work
  name=$(dmg_name "$tag")
  file="$OUT/$name"
  [[ -f "$file" ]] || { echo "Falta $file: rode fetch antes." >&2; exit 1; }
  : "${FILES_ACCESS_KEY_ID:?defina FILES_ACCESS_KEY_ID}" "${FILES_SECRET_ACCESS_KEY:?defina FILES_SECRET_ACCESS_KEY}"

  local folders=("$tag")
  [[ "$latest" == "--latest" ]] && folders+=(latest)
  for folder in "${folders[@]}"; do
    AWS_ACCESS_KEY_ID=$FILES_ACCESS_KEY_ID AWS_SECRET_ACCESS_KEY=$FILES_SECRET_ACCESS_KEY \
      aws s3 cp "$file" "s3://$BUCKET/releases/$folder/noxxie_x64.dmg" \
      --content-type application/x-apple-diskimage --region "$REGION" --only-show-errors
    echo "Bucket: releases/$folder/noxxie_x64.dmg"
  done

  work=$(mktemp -d)
  gh release upload "$tag" -R "$REPO" "$file" --clobber
  gh release download "$tag" -R "$REPO" -p SHA256SUMS -D "$work"
  grep -v " $name\$" "$work/SHA256SUMS" > "$work/SHA256SUMS.new" || true
  (cd "$OUT" && sha256sum "$name") >> "$work/SHA256SUMS.new"
  mv "$work/SHA256SUMS.new" "$work/SHA256SUMS"
  gh release upload "$tag" -R "$REPO" "$work/SHA256SUMS" --clobber

  gh release view "$tag" -R "$REPO" --json body --jq .body > "$work/notes.md"
  python3 - "$work/notes.md" "$name" <<'EOF'
import re, sys
path, name = sys.argv[1], sys.argv[2]
notes = open(path).read()
row = (f"| macOS 14 ou mais novo (beta; Intel, e chip Apple pelo Rosetta) | `{name}`: abra, arraste o noxxie "
       "para Aplicativos e, na primeira vez, clique nele com o botão direito e escolha **Abrir** |")
notes, rows = re.subn(r"^\| macOS.*$", row, notes, count=1, flags=re.M)
if not rows:
    sys.exit("A tabela \"Qual arquivo baixar?\" não tem a linha do macOS: o workflow ainda não terminou?")
notes = notes.replace("esta versão para Windows e Linux.", "esta versão para Windows, Linux e macOS.")
open(path, "w").write(notes)
EOF
  gh release edit "$tag" -R "$REPO" --notes-file "$work/notes.md" >/dev/null
  rm -rf "$work"
  echo "Release $tag: .dmg, SHA256SUMS e notas atualizados."
}

case "${1:-}" in
  start-vm) start_vm ;;
  build) build "${2:?tag}" ;;
  status) status ;;
  fetch) fetch "${2:?tag}" ;;
  publish) publish "${2:?tag}" "${3:-}" ;;
  *) sed -n '2,16p' "$0"; exit 2 ;;
esac
