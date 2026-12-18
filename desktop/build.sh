#!/usr/bin/env bash
# Gera o app do Não Te Esquece para o Mac (Tauri 2, sem node), no molde do OmegaShell/desktop/build.sh.
# Compila no próprio Mac por ssh e traz o .dmg universal (Intel + Apple).
#
#   desktop/build.sh --testar   # gera os ícones (1ª vez) e roda os testes do Rust no Mac
#   desktop/build.sh --mac      # testa e gera o .dmg universal em $DESTINO
#
# Pré-requisitos no Mac: Rust (rustup) e `cargo install tauri-cli --version '^2' --locked`
# (já instalados no Mac). O .app sai com assinatura ad-hoc (signingIdentity "-"): sem
# CI=true pula o AppleScript do Finder (sem sessão gráfica por ssh) e o .dmg sai sem o layout de ícones.
# Developer ID o macOS avisa na 1ª abertura: botão direito > Abrir.
set -euo pipefail
AQUI=$(cd "$(dirname "$0")" && pwd)
MAC=${MAC_SSH:-mac}
DESTINO=${DESTINO:-/mnt/nvme2tb/instaladores/naoteesquece}
REMOTO='~/naoteesquece-desktop-build'
VERSAO=$(sed -n 's/^version = "\(.*\)"/\1/p' "$AQUI/src-tauri/Cargo.toml" | head -1)
PREPARA='export PATH=$HOME/.cargo/bin:/usr/local/bin:/opt/homebrew/bin:$PATH'

modo=${1:-}
[ "$modo" = "--testar" ] || [ "$modo" = "--mac" ] || { echo "uso: $0 --testar | --mac"; exit 2; }

echo "▶ enviando o código para $MAC"
ssh "$MAC" "rm -rf $REMOTO && mkdir -p $REMOTO"
tar -C "$AQUI" --exclude=src-tauri/target --exclude=src-tauri/gen -cf - . | ssh "$MAC" "tar -C $REMOTO -xf -"

echo "▶ ícones (se faltar o icon.icns) e testes do Rust"
ssh "$MAC" "$PREPARA; cd $REMOTO \
  && { [ -f src-tauri/icons/icon.icns ] || cargo tauri icon src-tauri/icons/fonte-1024.png -o src-tauri/icons; } \
  && cd src-tauri && cargo test"
# Os ícones gerados voltam para o repositório (são código-fonte do app).
ssh "$MAC" "tar -C $REMOTO/src-tauri -cf - icons" | tar -C "$AQUI/src-tauri" -xf -
[ "$modo" = "--testar" ] && { echo "✔ testes ok"; exit 0; }

echo "▶ macOS universal (.dmg)"
ssh "$MAC" "$PREPARA; cd $REMOTO \
  && rustup target add x86_64-apple-darwin aarch64-apple-darwin >/dev/null \
  && CI=true caffeinate -dimsu cargo tauri build --target universal-apple-darwin --bundles dmg"
# Ícone do volume do .dmg (o que aparece ao montar o instalador): o do app, em vez do disco genérico.
ssh "$MAC" "$PREPARA; cd $REMOTO/src-tauri/target/universal-apple-darwin/release/bundle/dmg \
  && D=\$(ls *.dmg | head -1) && rm -rf /tmp/nte-vol && mkdir -p /tmp/nte-vol \
  && hdiutil convert \"\$D\" -format UDRW -o /tmp/nte-vol/rw.dmg -quiet \
  && MNT=\$(hdiutil attach /tmp/nte-vol/rw.dmg -nobrowse -readwrite | awk -F'\t' 'END{print \$NF}') \
  && cp $REMOTO/src-tauri/icons/icon.icns \"\$MNT/.VolumeIcon.icns\" && SetFile -a C \"\$MNT\" \
  && hdiutil detach \"\$MNT\" -quiet && rm -f \"\$D\" \
  && hdiutil convert /tmp/nte-vol/rw.dmg -format UDZO -o \"\$D\" -quiet && rm -rf /tmp/nte-vol"
mkdir -p "$DESTINO"
ssh "$MAC" "cat $REMOTO/src-tauri/target/universal-apple-darwin/release/bundle/dmg/*.dmg" > "$DESTINO/naoteesquece-$VERSAO-macos-universal.dmg"
chmod 644 "$DESTINO/naoteesquece-$VERSAO-macos-universal.dmg"
echo "  ✔ $DESTINO/naoteesquece-$VERSAO-macos-universal.dmg ($(du -h "$DESTINO/naoteesquece-$VERSAO-macos-universal.dmg" | cut -f1))"
