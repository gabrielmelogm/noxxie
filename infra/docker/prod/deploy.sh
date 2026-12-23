#!/usr/bin/env bash
# Publica uma versão da API no Docker Swarm sem tirá-la do ar.
#
#   deploy.sh <imagem>   aplica as migrações e troca as instâncias, uma a uma
#   deploy.sh rollback   volta a API e o worker para a versão anterior
#
# Passos de um deploy:
#   1. os usuários do banco e as permissões são conferidos (roles.sql) e as
#      migrações rodam num container à parte, com a versão antiga ainda
#      atendendo: precisam ser compatíveis com ela ("Migrações" no AGENTS.md);
#   2. o Swarm sobe uma instância nova, espera o healthcheck e só então para
#      uma antiga, que fecha os WebSockets com 1012: os apps reconectam na
#      outra em menos de 1 s e retomam as chamadas;
#   3. se a versão nova não ficar saudável, o próprio Swarm volta a anterior, e
#      este script termina com erro.
#
# Roda em /opt/disc-voice, chamado por .github/workflows/api.yml. Funciona numa
# máquina nova: inicia o Swarm, a rede e os volumes que faltarem.
set -euo pipefail
cd "$(dirname "$0")"

STACK=noxxie
# Quanto esperar cada serviço terminar de trocar.
TIMEOUT=${TIMEOUT:-300}

# Um valor do .env, sem executá-lo como shell.
env_value() { grep -m1 "^$1=" .env | cut -d= -f2- || true; }

# As senhas do banco ficam no .env.db, que nenhum container recebe inteiro. As
# que faltarem são criadas aqui; o roles.sql as aplica a cada deploy, então para
# trocar uma basta apagá-la do arquivo e fazer um deploy.
db_value() { grep -m1 "^$1=" .env.db | cut -d= -f2-; }

passwords() {
  local name
  for name in POSTGRES_PASSWORD MIGRATE_DB_PASSWORD APP_DB_PASSWORD; do
    if ! grep -q "^$name=." .env.db 2>/dev/null; then
      (umask 077; echo "$name=$(openssl rand -hex 32)" >> .env.db)
    fi
  done
}

# As senhas vão pela entrada padrão, nunca na linha de comando.
roles() {
  local db
  db=$(docker ps -q --filter "label=com.docker.swarm.service.name=${STACK}_db" --filter health=healthy | head -n1)
  {
    printf "\\set admin_password '%s'\n" "$(db_value POSTGRES_PASSWORD)"
    printf "\\set migrate_password '%s'\n" "$(db_value MIGRATE_DB_PASSWORD)"
    printf "\\set app_password '%s'\n" "$(db_value APP_DB_PASSWORD)"
    cat roles.sql
  } | docker exec -i "$db" psql -qX -U noxxie -d noxxie
}

prepare() {
  if [ "$(docker info --format '{{.Swarm.LocalNodeState}}')" != active ]; then
    # Um nó só: nada do Swarm escuta fora da máquina.
    docker swarm init --advertise-addr 127.0.0.1 --listen-addr 127.0.0.1:2377 >/dev/null
    docker swarm update --task-history-limit 2 >/dev/null
  fi
  docker network inspect noxxie >/dev/null 2>&1 \
    || docker network create --driver overlay --attachable noxxie >/dev/null
  local volume
  for volume in postgres-data api-uploads caddy-data caddy-config; do
    docker volume create "disc-voice_$volume" >/dev/null
  done
}

# O que o stack.yaml interpola. O resto do .env chega aos containers pelo env_file.
stack() {
  local name
  for name in APP_DOMAIN API_DOMAIN DOMAIN; do
    export "$name=$(env_value "$name")"
  done
  for name in POSTGRES_PASSWORD APP_DB_PASSWORD; do
    export "$name=$(db_value "$name")"
  done
  export API_IMAGE=$1 API_RELEASE=${1##*:}
  docker stack deploy --detach=true --resolve-image never --prune -c stack.yaml "$STACK"
}

exists() { docker service inspect "${STACK}_$1" >/dev/null 2>&1; }

field() { docker service inspect --format "$2" "${STACK}_$1"; }

# Containers do serviço que passaram no healthcheck, com esta imagem.
healthy() {
  docker ps -q --filter "label=com.docker.swarm.service.name=${STACK}_$1" \
    --filter health=healthy --filter "ancestor=$2" | wc -l
}

# Espera o serviço ter todas as instâncias saudáveis na imagem.
converge() {
  local service=$1 image=$2 start=$SECONDS wanted state
  wanted=$(field "$service" '{{.Spec.Mode.Replicated.Replicas}}')
  while true; do
    state=$(field "$service" '{{if .UpdateStatus}}{{.UpdateStatus.State}}{{end}}')
    case "$state" in
      rollback*|paused)
        echo "::error::$service não ficou saudável: o Swarm voltou a versão anterior"
        return 1 ;;
    esac
    if [ "$state" != updating ] \
      && [ "$(field "$service" '{{.Spec.TaskTemplate.ContainerSpec.Image}}')" = "$image" ] \
      && [ "$(healthy "$service" "$image")" -ge "$wanted" ]; then
      echo "$service: $wanted instância(s) em $(( SECONDS - start ))s"
      return 0
    fi
    if (( SECONDS - start > TIMEOUT )); then
      echo "::error::$service não terminou a troca em ${TIMEOUT}s (estado: ${state:-nenhum})"
      docker service ps --no-trunc "${STACK}_$service" | head -n 8
      return 1
    fi
    sleep 2
  done
}

show_logs() { docker service logs --tail 60 "${STACK}_$1" 2>&1 || true; }

deploy() {
  local image=$1 first=no
  prepare
  passwords
  # Nova, ou parada para manutenção (docker service scale noxxie_api=0).
  if ! exists api || [ "$(field api '{{.Spec.Mode.Replicated.Replicas}}')" = 0 ]; then
    first=yes
  fi
  if [ "$first" = yes ]; then
    # Primeiro só o banco e o Redis: a API espera as migrações.
    API_REPLICAS=0 WORKER_REPLICAS=0 stack "$image"
    # O Swarm leva um instante para começar a trocar o banco.
    sleep 5
  fi
  converge db "$(field db '{{.Spec.TaskTemplate.ContainerSpec.Image}}')"
  roles
  docker run --rm --network noxxie --env-file .env \
    -e "DATABASE_URL=postgres://noxxie_migrate:$(db_value MIGRATE_DB_PASSWORD)@db:5432/noxxie" \
    "$image" /app/disc-api migrate
  stack "$image"
  local service
  for service in api worker; do
    if ! converge "$service" "$image"; then
      show_logs "$service"
      exit 1
    fi
  done
  # O arquivo é o mesmo no container; recarregar não derruba conexões.
  local caddy
  for _ in $(seq 30); do
    caddy=$(docker ps -q --filter "label=com.docker.swarm.service.name=${STACK}_caddy" | head -n1)
    if [ -n "$caddy" ] && docker exec "$caddy" caddy reload --config /etc/caddy/Caddyfile; then
      echo "Versão no ar: $image"
      return
    fi
    sleep 1
  done
  echo "::error::O Caddy não aceitou a configuração"
  exit 1
}

rollback() {
  local service
  for service in api worker; do
    if [ -z "$(field "$service" '{{with .PreviousSpec}}{{.TaskTemplate.ContainerSpec.Image}}{{end}}')" ]; then
      echo "::error::Nada para voltar: $service não tem versão anterior"
      exit 1
    fi
    docker service rollback --detach=false "${STACK}_$service"
  done
}

case "${1:-}" in
  rollback) rollback ;;
  "") echo "uso: deploy.sh <imagem> | rollback" >&2; exit 2 ;;
  *) deploy "$1" ;;
esac
