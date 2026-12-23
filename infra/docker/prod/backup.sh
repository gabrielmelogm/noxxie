#!/usr/bin/env bash
# Cópia diária do PostgreSQL de produção, criptografada, no bucket do Lightsail.
#
# - pg_dump (formato custom) criptografado com age para BACKUP_AGE_RECIPIENT,
#   uma chave pública: a privada fica só com quem opera, fora do servidor, e
#   as chaves do bucket (da API e do site) não leem o conteúdo;
# - enviado para s3://$FILES_BUCKET/backups/, que guarda as últimas $KEEP cópias;
# - a cópia mais recente também fica em /opt/disc-voice/backups.
#
# Não muda o custo: o plano do bucket tem 5 GB, e o envio para lá é tráfego de
# entrada. O script recusa uma cópia maior que MAX_MB para não estourar o plano.
#
# Roda todo dia pelo cron (/etc/cron.d/noxxie-backup), que o deploy da API
# instala. Para restaurar, veja infra/docker/prod/README.md, "Backup do banco".
set -euo pipefail
cd "$(dirname "$0")"

KEEP=${KEEP:-7}
MAX_MB=${MAX_MB:-300}
AWS_CLI=amazon/aws-cli:2.43.6

# Um valor do .env do servidor, sem executá-lo como shell.
env_value() { grep -m1 "^$1=" .env | cut -d= -f2- || true; }

recipient=$(env_value BACKUP_AGE_RECIPIENT)
bucket=$(env_value FILES_BUCKET)
export AWS_DEFAULT_REGION
AWS_DEFAULT_REGION=$(env_value FILES_REGION)
export AWS_ACCESS_KEY_ID
AWS_ACCESS_KEY_ID=$(env_value FILES_ACCESS_KEY_ID)
export AWS_SECRET_ACCESS_KEY
AWS_SECRET_ACCESS_KEY=$(env_value FILES_SECRET_ACCESS_KEY)

if [[ ! "$recipient" =~ ^age1[a-z0-9]{58}$ ]]; then
  echo "BACKUP_AGE_RECIPIENT ausente ou inválido no .env: nenhum backup feito." >&2
  exit 1
fi

# O container do serviço `db` do Swarm (stack.yaml).
db=$(docker ps -q --filter label=com.docker.swarm.service.name=noxxie_db --filter status=running | head -n1)
if [ -z "$db" ]; then
  echo "O banco (serviço noxxie_db) não está no ar: nenhum backup feito." >&2
  exit 1
fi

mkdir -p backups
name="discvoice-$(date -u +%Y-%m-%dT%H%MZ).dump.age"
partial=backups/.partial
trap 'rm -f "$partial"' EXIT
# pipefail: uma falha do pg_dump falha o script, sem enviar uma cópia pela metade.
docker exec "$db" pg_dump -U discvoice -d discvoice -Fc | age -r "$recipient" > "$partial"
size=$(stat -c %s "$partial")
if (( size < 1024 )); then
  echo "Cópia pequena demais ($size bytes): algo deu errado." >&2
  exit 1
fi
if (( size > MAX_MB * 1024 * 1024 )); then
  echo "Cópia de $(( size / 1024 / 1024 )) MB passa de MAX_MB ($MAX_MB): não enviada, para não estourar o plano do bucket." >&2
  exit 1
fi
mv "$partial" "backups/$name"
find backups -maxdepth 1 -name 'discvoice-*.dump.age' ! -name "$name" -delete

if [ -z "$bucket" ] || [ -z "$AWS_ACCESS_KEY_ID" ] || [ -z "$AWS_SECRET_ACCESS_KEY" ]; then
  echo "Sem FILES_BUCKET/FILES_ACCESS_KEY_ID/FILES_SECRET_ACCESS_KEY: a cópia ficou só em backups/$name." >&2
  exit 1
fi

# As chaves vão pelo ambiente (-e NOME), nunca na linha de comando.
aws() {
  docker run --rm -e AWS_ACCESS_KEY_ID -e AWS_SECRET_ACCESS_KEY -e AWS_DEFAULT_REGION \
    -v "$PWD/backups:/backups:ro" "$AWS_CLI" "$@"
}

aws s3 cp --only-show-errors "/backups/$name" "s3://$bucket/backups/$name"
# Mantém só as últimas $KEEP (os nomes começam pela data, então ordenam por ela).
aws s3 ls "s3://$bucket/backups/" | awk '{print $4}' \
  | grep -E '^discvoice-.*\.dump\.age$' | sort | head -n "-$KEEP" \
  | while read -r old; do aws s3 rm --only-show-errors "s3://$bucket/backups/$old"; done
echo "Backup enviado: s3://$bucket/backups/$name ($(( size / 1024 )) KB)"
