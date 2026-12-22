#!/usr/bin/env bash
# Troca a versão da API sem tirá-la do ar (blue/green na mesma máquina).
#
#   deploy.sh <imagem>   sobe a imagem na cor parada e passa o tráfego para ela
#   deploy.sh rollback   volta para a cor anterior, que fica parada mas guardada
#
# Passos de um deploy:
#   1. a imagem nova recebe a tag da cor parada (disc-voice-api:blue ou :green)
#      e sobe nessa cor, que aplica as migrações antes de abrir a porta;
#   2. só quando /api/health responde direto no container, o Caddy passa a
#      apontar para ela (upstream.caddy + caddy reload, sem derrubar conexões);
#   3. a cor antiga recebe SIGTERM: fecha os WebSockets com 1012, os apps
#      reconectam na nova em menos de 1 s e retomam as chamadas.
#
# As migrações rodam enquanto a versão antiga ainda atende: precisam ser
# compatíveis com ela (veja "Migrações" no AGENTS.md).
#
# Roda em /opt/disc-voice, chamado por .github/workflows/api.yml.
set -euo pipefail
cd "$(dirname "$0")"

# Compose must use the synced .env even in a manual deploy or rollback.
unset ADMIN_EMAILS REQUIRE_TERMS

PROJECT=${COMPOSE_PROJECT_NAME:-disc-voice}
# Quanto esperar a cor nova responder: as migrações rodam antes.
HEALTH_TIMEOUT=${HEALTH_TIMEOUT:-120}

active=$(cat .active-color 2>/dev/null || true)
previous=$(cat .previous-color 2>/dev/null || true)

other() { [ "$1" = blue ] && echo green || echo blue; }

# O container `api` de antes do blue/green, se ainda existir.
legacy() {
  docker ps -aq --filter "label=com.docker.compose.project=$PROJECT" \
    --filter "label=com.docker.compose.service=api"
}

# Aponta o Caddy para a cor (ou para o `api` antigo). Escreve no mesmo
# arquivo (mesmo inode), que o container do Caddy monta.
point() {
  local host=$1
  local next
  next=$(cat <<EOF
# Escrito por deploy.sh: a cor que atende a API agora.
reverse_proxy $host:3001 {
	# Mantém os WebSockets abertos no reload do Caddy: a cor antiga os fecha
	# com 1012 quando recebe o SIGTERM.
	stream_close_delay 5m
}
EOF
)
  printf '%s\n' "$next" > upstream.caddy
}

reload_caddy() {
  docker compose exec -T caddy caddy reload --config /etc/caddy/Caddyfile
}

# /api/health direto no container da cor, pela rede do compose.
healthy() {
  docker compose exec -T caddy wget -q -T 3 -O /dev/null "http://$1:3001/api/health" 2>/dev/null
}

wait_healthy() {
  local host=$1 start=$SECONDS
  until healthy "$host"; do
    if (( SECONDS - start > HEALTH_TIMEOUT )); then
      echo "::error::$host não respondeu /api/health em ${HEALTH_TIMEOUT}s"
      return 1
    fi
    sleep 2
  done
  echo "$host respondeu em $(( SECONDS - start ))s"
}

# Para a cor (ou o container antigo) que não atende mais. O SIGTERM faz a API
# fechar os WebSockets com 1012; o container fica guardado para o rollback.
retire() {
  case "$1" in
    "") ;;
    legacy) docker stop -t 30 $(legacy) >/dev/null ;;
    *) docker compose stop -t 30 "api-$1" ;;
  esac
}

switch_to() {
  local color=$1
  point "api-$color"
  reload_caddy
  echo "$color" > .active-color
}

deploy() {
  local image=$1
  local from=$active
  if [ -z "$from" ] && [ -n "$(legacy)" ]; then from=legacy; fi
  local next
  next=$(other "${active:-green}")

  # Primeira vez com blue/green: o Caddy continua no `api` antigo até a cor
  # nova estar de pé. Sem nenhuma API, já aponta para a nova.
  if [ ! -s upstream.caddy ]; then
    if [ "$from" = legacy ]; then point api; else point "api-$next"; fi
  fi

  docker tag "$image" "disc-voice-api:$next"
  docker compose up -d db
  # Só recria o Caddy quando a configuração dele mudou (como na primeira vez,
  # que monta o upstream.caddy).
  docker compose up -d --no-deps caddy
  docker compose up -d --no-deps --force-recreate "api-$next"

  if ! wait_healthy "api-$next"; then
    docker compose logs --tail 80 "api-$next" || true
    docker compose stop -t 30 "api-$next"
    exit 1
  fi

  switch_to "$next"
  echo "${from}" > .previous-color
  retire "$from"
  # O container antigo só servia para o rollback do primeiro deploy.
  if [ "$from" != legacy ] && [ -n "$(legacy)" ]; then docker rm -f $(legacy) >/dev/null; fi
  echo "API em api-$next (antes: ${from:-nenhuma})"
}

rollback() {
  if [ -z "$previous" ] || [ -z "$active" ]; then
    echo "::error::Nada para voltar: não há cor anterior registrada"
    exit 1
  fi
  local target=$previous
  if [ "$target" = legacy ]; then
    local container image
    container=$(legacy)
    image=$(docker inspect --format '{{.Image}}' "$container")
    target=$(other "$active")
    docker tag "$image" "disc-voice-api:$target"
  fi
  # Reuse the previous image, but apply today's .env, including revocations.
  docker compose up -d --no-deps --force-recreate --pull never "api-$target"
  if ! wait_healthy "api-$target"; then
    docker compose stop -t 30 "api-$target"
    return 1
  fi
  switch_to "$target"
  echo "$active" > .previous-color
  retire "$active"
  echo "API de volta em api-$target"
}

case "${1:-}" in
  rollback) rollback ;;
  "") echo "uso: deploy.sh <imagem> | rollback" >&2; exit 2 ;;
  *) deploy "$1" ;;
esac
