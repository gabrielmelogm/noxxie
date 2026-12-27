# Produção da API

A stack do Docker Swarm que roda no servidor (Caddy, PostgreSQL, Redis, duas réplicas da API e um worker) e os scripts de deploy e backup. A instância do Lightsail, o firewall, o bucket e as roles da AWS são criados pelo Terraform do repositório privado [`gabrielmelogm/noxxie-infra`](https://github.com/gabrielmelogm/noxxie-infra), que tem a própria CI de plan e apply. Este repositório só faz o deploy da API e das releases.

## Variáveis e secrets do repositório

O deploy (`.github/workflows/api.yml`) e as releases (`.github/workflows/desktop.yml`) usam:

- Variável `AWS_DEPLOY_ROLE_ARN`: role `disc-voice-github-deploy`, criada pelo bootstrap do `noxxie-infra` (output `github_deploy_role_arn`). Ela só confia na `main` deste repositório.
- Variáveis `LIGHTSAIL_HOST` (IP estático), `PUBLIC_URL` (`https://api.noxxie.io`) e `LIGHTSAIL_KNOWN_HOSTS` (chave do host SSH).
- Secret `LIGHTSAIL_SSH_KEY`: chave privada de deploy, cuja chave pública está em `~ubuntu/.ssh/authorized_keys` no servidor.
- Secret `KLIPY_TOKEN`: chave da API do Klipy (GIFs). O deploy grava o valor no `.env` do servidor.
- Secrets `FILES_ACCESS_KEY_ID` e `FILES_SECRET_ACCESS_KEY`: chave do bucket de arquivos (veja "Arquivos" no README do `noxxie-infra`).
- Secret `SENTRY_DSN` (opcional): endereço do projeto no Sentry que recebe os erros da API; veja "Erros (Sentry)".
- Secret `RELEASE_NOTIFY_TOKEN` e variável opcional `BACKUP_AGE_RECIPIENT`: descritos abaixo.
- Variável `ADMIN_EMAILS` (opcional): e-mails das contas que veem a aba **Administração** do app (limites dos planos e quem tem o Pro), separados por vírgula em uma linha. O deploy sempre sincroniza essa lista com o `.env`, inclusive quando ela está vazia ou foi removida no GitHub. A lista nova vale conforme as réplicas são trocadas.
- Variável `REQUIRE_TERMS` (opcional): com `true`, a API recusa criar conteúdo até a pessoa aceitar os termos. Ligue só quando os apps publicados tiverem a tela de aceite.
- Variáveis `APNS_KEY_ID` e `APNS_TEAM_ID` e secret `APNS_KEY` (opcionais): notificações push do app do iPhone. `APNS_KEY` é o conteúdo do `.p8` criado em developer.apple.com > Keys com "Apple Push Notifications service" (exige o Apple Developer Program). O deploy grava as três no `.env` do servidor, com a chave numa linha só (`\n` no lugar das quebras). Sem elas, a API só avisa no log que as notificações estão desativadas.
- Variáveis `APPLE_KEY_ID` e `APPLE_TEAM_ID` e secret `APPLE_KEY` (opcionais): login com a Apple no iPhone. `APPLE_KEY` é o conteúdo do `.p8` criado em developer.apple.com > Keys com "Sign in with Apple".
- Secret `FCM_SERVICE_ACCOUNT` (o JSON da conta de serviço do Firebase, como baixado) e variáveis `FCM_APP_ID` e `FCM_API_KEY` (opcionais): notificações push do app Android. O deploy grava o JSON em base64 no `.env` do servidor.
- Variável `ANDROID_CERT_SHA256` (opcional): impressões SHA-256 dos certificados do app Android, separadas por vírgula. Com ela, os links de convite abrem direto no app.

## Deploy da API

`.github/workflows/api.yml` testa a API e, na `main`, compila a imagem no runner, envia por SSH (`docker save | docker load`) e roda `infra/docker/prod/deploy.sh` no servidor. O Docker Swarm, num nó só, troca as réplicas sem tirar a API do ar:

| Serviço (`noxxie_*`) | Réplicas | Função |
| --- | --- | --- |
| `api` | 2 | HTTP e WebSocket (`noxxie-api serve`) |
| `worker` | 1, nunca mais | gateway do Discord e importações (`noxxie-api worker`) |
| `redis` | 1 | estado do tempo real entre as réplicas, contagem dos limites e logins em andamento; nada vai para o disco |
| `db` | 1 | PostgreSQL |
| `caddy` | 1 | TLS, nas portas 80 e 443 da própria máquina, para enxergar o IP de quem acessa |

1. As migrações rodam num container à parte (`noxxie-api migrate`), com a versão antiga ainda atendendo.
2. O Swarm sobe uma réplica nova, espera o healthcheck (`/api/health` só responde 200 depois de a réplica copiar o estado das outras) e só então para uma antiga. Depois repete com a outra.
3. A réplica antiga recebe SIGTERM, fecha os WebSockets com o código 1012 (Service Restart), sem avisar ninguém que as pessoas saíram das chamadas ou ficaram offline, e termina as requisições em andamento. O app reconecta em outra réplica em até 1 s (sem o backoff) e retoma a chamada com o mesmo id de conexão, comprovado por um HMAC da sessão. Áudio e vídeo vão direto entre os participantes, então a chamada não cai.
4. Se a versão nova não ficar saudável, o Swarm volta a anterior sozinho e o deploy termina com erro. Se `/api/health` público falhar depois da troca, o workflow roda `deploy.sh rollback`.

Se uma réplica morrer, a outra segue atendendo e o Swarm recria a que faltou. Se o Redis cair, as réplicas fecham as conexões e os apps voltam sozinhos em alguns segundos. As duas réplicas ficam na mesma máquina: elas cobrem deploys e falhas do processo, não a queda da instância.

Regras para não quebrar isso:

- **Plano do bucket e `FILES_BUCKET_CAPACITY_GB` mudam juntos.** O `stack.yaml` diz à API que o bucket tem 5 GB, o tamanho do plano `small_1_0` (`files_bundle_id` no terraform do `noxxie-infra`). Ao trocar o plano, troque o número: a aba **Administração** calcula o espaço usado com ele.
- **Migrações compatíveis com a versão anterior.** A migração nova roda enquanto a versão antiga ainda atende. Adicione colunas como nullable ou com default e não renomeie nem apague colunas ou tabelas que a versão no ar usa. Para remover, faça em dois deploys: primeiro o código para de usar, depois a migração apaga.
- **Não rode `docker stack deploy` à mão:** ele não lê o `.env`. Use `bash deploy.sh <imagem>`, com a imagem que está no ar para só reaplicar o `.env` ou o `stack.yaml`.
- **Não aumente as réplicas de `worker` nem de `db`.** As de `api` podem mudar com a memória da máquina.

Comandos úteis no servidor:

```sh
docker stack services noxxie                          # réplicas e imagens
docker service ps noxxie_api                          # histórico das trocas
docker service logs --since 1h noxxie_api             # logs das duas réplicas
docker service update --force noxxie_api              # reinicia uma de cada vez
bash /opt/noxxie/deploy.sh rollback               # volta à versão anterior
```

## Erros (Sentry)

A API e o worker enviam ao [Sentry](https://sentry.io) os panics e o que registram com `tracing::error!`, com os avisos anteriores como trilha, a versão (o commit) e o papel do processo (`role`). O IP, os cookies e o corpo das requisições não são enviados. O plano gratuito basta, e nada roda na nossa máquina.

Para ligar, crie um projeto Rust no Sentry e copie o DSN para o secret `SENTRY_DSN`. O próximo deploy grava o valor no `.env` do servidor. Sem ele, os erros ficam só no log.

A porta 22 não fica aberta para a internet. Antes de enviar a imagem, o deploy assume a role `disc-voice-github-deploy`, que só pode ler e regravar o firewall da instância, e abre a porta 22 para o IP do próprio runner. No fim, mesmo se algo falhar, ele restaura as regras de antes. Para entrar no servidor, use o SSH pelo navegador no console do Lightsail ou acrescente o seu IP na variável `SSH_ALLOWED_CIDRS` do repositório `noxxie-infra` e rode o workflow **Terraform** de lá.

## Usuários do banco

| Usuário | Quem usa | O que pode |
| --- | --- | --- |
| `noxxie_app` | API e worker | ler e gravar dados |
| `noxxie_migrate` | as migrações do deploy | dono das tabelas: mudar a estrutura |
| `noxxie` | backup e manutenção | superusuário |

O `roles.sql`, que o `deploy.sh` roda antes das migrações, cria os usuários e ajusta as permissões. As senhas ficam em `/opt/noxxie/.env.db`, criadas no próprio servidor. A API recebe só a dela. Para trocar uma senha, apague a linha do arquivo e faça um deploy.

Para abrir um console no servidor: `docker exec -it "$(docker ps -q --filter label=com.docker.swarm.service.name=noxxie_db)" psql -U noxxie`.

## Backup do banco

Todo dia, às 03:17 de Brasília, o cron do servidor (`/etc/cron.d/noxxie-backup`, instalado pelo deploy da API) roda `infra/docker/prod/backup.sh`. Ele faz um `pg_dump`, criptografa com [age](https://age-encryption.org) para uma chave pública e envia para `backups/` no bucket de arquivos, que guarda as 7 cópias mais recentes. A última também fica em `/opt/noxxie/backups`. Não muda o custo: as cópias ocupam alguns MB do plano de 5 GB do bucket, e o script recusa uma cópia acima de 300 MB.

A cópia é criptografada porque as duas chaves do bucket (a da API e a do site) leem tudo nele. A chave privada fica só com quem opera, fora do servidor e do repositório.

**Configurar (uma vez):**

```sh
age-keygen -o noxxie-backup.key   # guarde este arquivo num cofre de senhas; sem ele as cópias não abrem
```

Copie a linha `# public key: age1...` para a variável `BACKUP_AGE_RECIPIENT` do repositório. O próximo deploy da API grava o valor no `.env` do servidor e instala o cron. **Enquanto a variável não existir, o backup fica desligado:** o deploy não instala o cron.

**Restaurar:**

```sh
aws s3 cp s3://disc-voice-files-481116707314/backups/<arquivo>.dump.age . --region sa-east-1
age -d -i noxxie-backup.key <arquivo>.dump.age > noxxie.dump
# no servidor, com a API parada ou num banco novo:
docker exec -i "$(docker ps -q --filter label=com.docker.swarm.service.name=noxxie_db)" pg_restore -U noxxie -d noxxie --clean --if-exists --no-owner --no-acl < noxxie.dump
# devolve as tabelas ao noxxie_migrate e as permissões ao noxxie_app:
bash /opt/noxxie/deploy.sh <imagem no ar>
```

Teste a restauração de vez em quando num banco descartável. Um backup que nunca foi restaurado não está garantido.

## Releases

Ao publicar uma release no GitHub, `.github/workflows/desktop.yml` gera o instalador do Windows e os pacotes do Linux (AppImage, `.deb` e `.rpm`), anexa os arquivos à release e envia uma cópia de cada um para o mesmo bucket, na pasta `releases/`, sempre com estes nomes:

- `noxxie-Setup.exe`, `noxxie_x86_64.AppImage`, `noxxie_amd64.deb` e `noxxie_x86_64.rpm`
- em `releases/<tag>/`: cópia de cada versão;
- em `releases/latest/`: a release stable mais nova (ou a pré-release mais nova, enquanto não existe nenhuma stable).

O bucket continua privado. Os botões de download do site apontam para `/download/windows` e `/download/linux/{appimage,deb,rpm}` (`apps/website/src/lib/releases.ts`), que redirecionam para um link assinado do arquivo em `releases/latest/`, válido por 5 minutos. O site precisa das variáveis de ambiente `RELEASES_ACCESS_KEY_ID` e `RELEASES_SECRET_ACCESS_KEY` (no Vercel, ou no `.env` do compose). Sem elas, ou se o arquivo ainda não estiver no bucket, o botão leva para a página de releases do GitHub. Use uma chave de acesso própria do bucket para o site (o Lightsail permite duas por bucket), para revogá-la sem afetar a API:

```powershell
aws lightsail create-bucket-access-key --bucket-name disc-voice-files-481116707314 --region sa-east-1
```

### Atualização automática do app

Quando uma release é publicada, o workflow grava `releases/channels/<canal>.json` no bucket e chama `POST /api/releases/notify` na API, que avisa pelo realtime todo app aberto, inclusive quem está em chamada. O app (instalador do Windows e AppImage) mostra um botão discreto na barra, sem forçar nada. Quem estava offline descobre a versão ao abrir o app e a cada 4 horas, em `/api/update/latest?channel=<canal>` no site, que não devolve link nenhum.

Só quando o usuário clica em atualizar o app chama `https://noxxie.io/api/update/{target}/{arch}/{versão}`, e só essa rota (`apps/website/src/lib/updates.ts`) gera um link assinado (15 minutos) para o instalador em `releases/<tag>/`. O app baixa, confere a assinatura, instala e reinicia. Em chamada, a chamada continua durante o download e só é encerrada na hora de reiniciar. `.deb` e `.rpm` não se atualizam sozinhos.

- **Chave de assinatura:** a pública fica em `apps/desktop/src-tauri/tauri.conf.json` (`plugins.updater.pubkey`); a privada e a senha, nos secrets `TAURI_SIGNING_PRIVATE_KEY` e `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. Faça backup da chave privada: sem ela, as instalações existentes não recebem mais atualizações. Builds locais não assinam e não precisam dela.
- **Aviso em tempo real:** secret `RELEASE_NOTIFY_TOKEN` (um valor aleatório qualquer). O deploy da API grava no `.env` do servidor e o `desktop.yml` envia no aviso. Sem ele, os apps só descobrem a versão na próxima verificação.
- **Canais:** uma release entra no próprio canal e nos menos estáveis (stable → stable, beta e alpha; beta ou rc → beta e alpha; alpha → alpha), a não ser que o canal já ofereça uma versão mais nova.
- **Controle manual:** editar ou apagar `releases/channels/<canal>.json` no bucket segura, libera ou troca a versão oferecida.

O workflow envia os arquivos com os secrets `FILES_ACCESS_KEY_ID` e `FILES_SECRET_ACCESS_KEY` (a chave do bucket, criada como descrito no README do `noxxie-infra`). A tag da release vira a versão do app (`v1.2.3` vira `1.2.3`) e precisa seguir semver.

