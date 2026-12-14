---
name: release
description: Cria uma release do noxxie no GitHub. Pergunta o estágio (alpha, beta ou stable; padrão alpha), calcula a próxima versão SemVer pelos commits convencionais desde a última release, abre uma PR `release(<estágio>): vX.Y.Z` que só muda a versão nos package.json, Cargo.toml e README e acrescenta as Novidades da versão ao changelog do app, espera o usuário revisar e dar merge e então publica a release, cujo workflow gera o instalador do Windows e os pacotes do Linux (AppImage, .deb, .rpm e Flatpak) e os envia ao bucket do site. Pergunta também se a release terá a versão para macOS: o `.dmg` é gerado à parte, na VM macOS do Docker, e enviado ao bucket e à release. Use quando pedirem para criar, publicar ou lançar uma release/versão.
argument-hint: "[alpha|beta|stable]"
---

# Release no GitHub

O fluxo tem duas fases, porque `main` só recebe mudanças por PR:

1. **PR de versão**: `release(<estágio>): v<versão>`, só com a versão nova nos manifestos e
   no README e a entrada da versão nas Novidades do app (`changelog.ts`). A skill abre a PR e **espera** o usuário revisar e dar merge.
2. **Release**: assim que a PR é mergeada, a skill cria a release no commit do merge.

Se a sessão acabar antes do merge, rodar `/release` de novo retoma: o script detecta que a
versão já está em `main` sem release (`pendingOnMain`) e vai direto para a fase 2.

O que roda no GitHub em cada passo:

- **Merge da PR de versão** (push em `main` com commit `release(`): só os **testes** de
  `api.yml`, `website.yml` e `desktop.yml`. O deploy da API e a imagem do site são pulados.
  Por isso o título da PR (que vira a mensagem do squash) precisa começar com `release(`.
- **Release publicada** (pela skill ou à mão na aba Releases): `desktop.yml` roda os testes
  de novo no Windows e no Linux, gera os pacotes (`build-windows`; `build-linux`, com AppImage,
  `.deb` e `.rpm`; `build-flatpak`, que reempacota o `.deb`) e o job `publish`:
  - anexa à release `noxxie_<versão>_x64-setup.exe`, `noxxie_<versão>_x86_64.AppImage`,
    `noxxie_<versão>_amd64.deb`, `noxxie_<versão>_x86_64.rpm` e
    `noxxie_<versão>_x86_64.flatpak`, junto com um `SHA256SUMS` de todos;
  - envia os pacotes ao bucket em `releases/v<versão>/`;
  - atualiza `releases/latest/`, que o botão de download do site usa, quando a release é
    stable ou quando ainda não existe nenhuma stable (fase alpha), e nunca com uma versão mais
    antiga que a mais nova;
  - acrescenta às notas a seção "Qual arquivo baixar?", com a tabela de downloads e o hash.

O macOS não é gerado pelo workflow. Quando o usuário pede, a skill gera o `.dmg` na VM macOS
do contêiner Docker `macos`, depois que o workflow termina, e o envia ao bucket e à release
(seção 4).

**Antes de abrir a PR, peça a confirmação explícita do usuário.** O merge da PR, feito por ele,
é a aprovação para publicar a release. Não é preciso perguntar de novo, a não ser que a fase
2 comece numa nova execução de `/release`.

## 1. Calcular a versão

```powershell
git fetch origin --tags --quiet
node .claude/skills/release/next-version.mjs --channel <estágio> --target origin/main --notes-out "<scratchpad>\release-notes.md"
```

Na primeira rodada, use `--channel alpha` só para ver se há `pendingOnMain`. Se houver, pule
para a **fase 2**: o estágio vem da própria versão (campo `channel`), sem perguntar.

Se não houver, pergunte o estágio. Se o argumento da skill já for `alpha`, `beta` ou
`stable`, use-o. Senão, pergunte com `AskUserQuestion` ("Qual o estágio do projeto para esta
release?") e rode o script de novo com o estágio escolhido:

- **alpha (Recomendado)**: pré-release, o padrão por enquanto
- **beta**: pré-release
- **stable**: release estável (vira a "Latest" e atualiza o download do site)

O script só lê git e gh. Ele devolve um JSON com `lastRelease`, `bump`, `tag`, `channel`,
`prerelease`, `pendingOnMain`, `commits`, `warnings` e `notes`. Estas são as regras que ele
aplica:

- **Commits convencionais** (`tipo(escopo)!: descrição`):
  - `feat` ou `feature` → minor
  - `fix` ou `perf` → patch
  - `!` no tipo ou `BREAKING CHANGE:` no corpo → major
  - Outros tipos (`chore`, `docs`, `ci`…) entram nas notas, mas não sobem a versão.
  - Commits `release(...)` ficam de fora das notas.
- **SemVer**: o bump é medido desde a última release **stable** (ou desde o início, se não
  houver). Enquanto a versão for `0.x`, uma quebra sobe só o minor.
- **Pré-releases**: `X.Y.Z-alpha.N` ou `X.Y.Z-beta.N`. `X.Y.Z` é a próxima versão estável, e
  `N` aumenta dentro do mesmo canal. A tag antiga `Alpha` (título `v0.1.0-alpha`) conta como
  `alpha.0`.
- **Notas**: só os commits desde a última release, de qualquer canal.

Se `bump` vier `none` (só commits sem impacto na versão), avise o usuário e pergunte se deve
forçar com `--bump patch|minor|major`. Se houver outros `warnings`, mostre-os e resolva antes
de seguir. Por exemplo, se a tag já existe, não a sobrescreva.

## 2. Fase 1: PR de versão

**Confirmar.** Mostre um resumo curto: a última release → a nova versão, o tipo de bump e os
commits que o causaram, e as notas. Pergunte com `AskUserQuestion` se pode abrir a PR. Aceite
ajustes na versão antes de seguir.

Na mesma chamada do `AskUserQuestion`, faça uma segunda pergunta: "Adicionar a versão para
macOS (beta) a esta release?"
- **Sim**: gera o `.dmg` na VM macOS do Docker e o publica (seção 4)
- **Não**: só Windows e Linux

Guarde a resposta para a fase 2. Ela não muda nada na PR de versão.

**Branch a partir de `main`.** A árvore precisa estar limpa: arquivos rastreados modificados
bloqueiam, e arquivos não rastreados não importam porque não entram no commit.

```powershell
git switch -c release/v<versão> origin/main
node .claude/skills/release/bump-version.mjs --version <versão>
```

O `bump-version.mjs` troca a versão atual (a do `package.json` da raiz) pela nova nestes
arquivos:

- `package.json` da raiz e dos workspaces, e `package-lock.json`
- `apps/desktop/src-tauri/tauri.conf.json`
- os `Cargo.toml` dos membros do workspace Rust, e `Cargo.lock`
- `README.md`: o texto e os badges do shields.io, onde `-` vira `--`

**Novidades do app.** Acrescente no topo de `CHANGELOG`, em `apps/desktop/src/lib/changelog.ts`,
a entrada da nova versão (a mesma do `package.json`) com a data de hoje (`YYYY-MM-DD`). Ela
aparece em Configurações → Novidades, no idioma escolhido no app, e é escrita para quem usa o
app, a partir das notas:

- Linguagem simples, sem termos técnicos ("endpoint", "refactor", "PR", "realtime", "CI",
  "bucket", nomes de bibliotecas…) e sem números de PR ou commit.
- Diga o que a pessoa pode fazer agora: "Agora você pode reagir às mensagens com emojis", e não
  "Reações em mensagens".
- Separe em `added` (Novo), `improved` (Melhorias) e `fixed` (Correções). Deixe de fora o que
  não muda nada para quem usa o app (CI, testes, infraestrutura, skills).
- Escreva cada item nos três idiomas do app: português do Brasil (`"pt-BR"`), inglês (`en`) e
  espanhol (`es`, neutro da América Latina, tratando por "tú"). Traduza o sentido, com o mesmo
  tom simples e amigável, e use os nomes que o app mostra em cada idioma (Configurações →
  Novidades vira Settings → What's new e Configuración → Novedades).

```ts
{
  version: "0.2.0",
  date: "2026-12-15",
  added: [
    {
      "pt-BR": "Agora você pode reagir às mensagens com emojis.",
      en: "You can now react to messages with emojis.",
      es: "Ahora puedes reaccionar a los mensajes con emojis.",
    },
  ],
},
```

Se a release não tiver nenhuma mudança visível, escreva uma melhoria genérica ("Ajustes para o
app ficar mais estável.", "Tweaks to make the app more stable.", "Ajustes para que la app sea
más estable."). O teste `changelog.test.ts` falha se a entrada do topo não for da versão do
`package.json` ou se algum item não tiver os três idiomas.

O `bump-version.mjs` imprime a lista de arquivos alterados. Confira se `git status --short`
mostra só esses arquivos e o `changelog.ts`, e se os locks continuam válidos:

```powershell
cargo metadata --locked --format-version 1 --no-deps | Out-Null; $LASTEXITCODE
npm ls --workspaces --depth 0 | Out-Null; $LASTEXITCODE
```

**Commit, push e PR.** Adicione só os arquivos listados pelo script e o `changelog.ts` (nunca
use `git add -A`).
O título da PR e a mensagem do commit seguem o formato `release(<estágio>): v<versão>`, por
exemplo `release(alpha): v0.1.0-alpha.1`.

```powershell
git add <arquivos listados>
git commit -m "release(<estágio>): v<versão>"
git push -u origin release/v<versão>
gh pr create --base main --head release/v<versão> --title "release(<estágio>): v<versão>" --body-file "<scratchpad>\release-notes.md"
```

Passe o link da PR ao usuário e diga que a skill está esperando ele revisar e dar merge.

**Esperar o merge.** Rode em segundo plano (`run_in_background: true`). O comando termina
quando a PR deixa de estar aberta, e a sessão é avisada nesse momento:

```powershell
do { Start-Sleep 60; $s = gh pr view <número> --json state -q .state } while ($s -eq 'OPEN'); $s
```

- `MERGED`: siga para a fase 2 sem perguntar de novo, porque o merge foi a aprovação.
- `CLOSED`: a PR foi fechada sem merge. Não publique nada. Avise o usuário e, se ele quiser,
  apague a branch `release/v<versão>`.
- Se o comando parar sem resposta (por exemplo, porque a sessão foi encerrada), o usuário
  retoma rodando `/release` depois do merge.

**Auditoria de segurança (obrigatória).** Logo depois de iniciar a espera acima, sempre
invoque a skill `security-audit` com o número da PR (`Skill` com `skill: "security-audit"`,
`args: "<número>"`), ainda na branch `release/v<versão>`. Ela audita o código sem modificar
nada e publica o resultado como comentário na PR. Não é preciso pedir confirmação: o usuário
já aprovou abrir a PR. Se ela apontar achados Críticos ou Altos, avise o usuário antes do
merge; a decisão de mergear continua sendo dele.

**Preparação para produção (obrigatória).** Depois da auditoria, sempre invoque também a skill
`production-readiness` com o número da PR (`Skill` com `skill: "production-readiness"`,
`args: "<número>"`). Ela não altera arquivos: comenta na PR as configurações de hospedagem e
as mudanças de código que faltam para produção. Passe ao usuário o resumo e o link dos dois
comentários.

Não acompanhe os checks de CI do merge: eles só testam. A release roda os testes de novo
antes de gerar o instalador.

## 3. Fase 2: publicar a release (versão já em `main`)

Rode `git fetch origin --tags --quiet` e o `next-version.mjs` de novo (com `--notes-out`). Use
a `tag`, o `channel` e as `notes` de `pendingOnMain`: os commits `release(...)` ficam de fora
das notas, e o link de comparação já aponta para a nova tag.

Se a fase 2 começou numa nova execução de `/release` (e não logo depois da espera do merge),
mostre a tag e as notas e pergunte com `AskUserQuestion`. As opções são "Publicar", "Criar
como rascunho" e "Cancelar". Na mesma chamada, refaça a pergunta da versão para macOS, porque
a resposta da fase 1 se perdeu com a sessão.

Crie a tag no commit do merge da PR de versão, e não num `main` que pode ter andado:

```powershell
$sha = gh pr view <número> --json mergeCommit -q .mergeCommit.oid   # ou: git log -1 --format=%H --grep '^release(' origin/main
gh release create v<versão> --target $sha --title v<versão> --notes-file "<scratchpad>\release-notes.md" <flags>
```

- alpha ou beta: `--prerelease`
- stable: `--latest`
- rascunho: acrescente `--draft`. O workflow só roda quando a release for publicada.

Não escreva a seção de downloads nas notas: o workflow a acrescenta depois de anexar o
instalador.

Depois, passe ao usuário o link da release e o run do workflow, sem ficar acompanhando o
build:

```powershell
gh run list --workflow desktop.yml --event release --limit 1
```

Se o usuário pediu a versão para macOS, siga para a seção 4. Se não pediu, a skill termina aqui.

## 4. Versão para macOS (quando pedida)

O workflow não gera o macOS. O `.dmg` é gerado na VM macOS (Docker-OSX) do contêiner `macos`,
nesta máquina Linux, a partir da **tag** da release. Tudo passa por
`.claude/skills/release/macos-dmg.sh`, em bash; os comandos abaixo rodam da raiz do repositório.

Sobre a VM:
- Ela roda macOS Intel (x86_64), então o `.dmg` é só Intel. Em Macs com chip Apple ele roda
  pelo Rosetta.
- O SSH fica em `localhost:50922`, com o usuário `gabrielmelo` e a chave desta máquina.
- Já tem as Command Line Tools do Xcode, o Rust (`rustup`, com `x86_64-apple-darwin`) e o Node
  em `~/.local/node`.
- O disco do macOS fica dentro do próprio contêiner. **Nunca** rode `docker rm`, `docker run`
  nem `docker commit` nele: só `docker start`.
- A janela do QEMU aparece na tela do usuário. Se ela for fechada, a VM desliga e o build para.

**1. Subir a VM.** O script copia o cookie do X da sessão atual para o contêiner (o cookie muda a
cada login) e espera o SSH por até 10 minutos.

```bash
.claude/skills/release/macos-dmg.sh start-vm
```

Avise o usuário para não fechar a janela do QEMU até o fim. Se o SSH não responder, peça que ele
olhe a janela: o macOS pode estar parado numa tela, como a de atualização ou a de login.

**2. Gerar.** O script copia o código da tag com `git archive`, só os arquivos rastreados, e
inicia na VM, desacoplado do SSH, `npm ci` e
`tauri build --target x86_64-apple-darwin --bundles app,dmg`. O cache do Rust fica em
`~/noxxie-target` entre versões. Mesmo assim, compilar tudo do zero leva perto de uma hora, com
a CPU emulada.

```bash
.claude/skills/release/macos-dmg.sh build v<versão>
```

Acompanhe com `Monitor`, sem ficar consultando à mão. O comando abaixo termina quando o build
acaba, ou depois de 3 falhas seguidas de conexão:

```bash
f=0; while true; do s=$(.claude/skills/release/macos-dmg.sh status); case $s in exit=*) echo $s; break;; running) f=0;; *) f=$((f+1)); [ $f -ge 3 ] && { echo $s; break; };; esac; sleep 60; done
```

- `exit=0`: siga para o passo 3.
- Outro `exit=`: leia o fim do log (`ssh -p 50922 gabrielmelo@localhost 'tail -60 ~/noxxie-build.log'`),
  corrija e rode o `build` de novo. Uma correção de código precisa de uma nova release: não gere o
  `.dmg` a partir de outra referência sem combinar com o usuário.
- `unreachable` ou `stopped`: a VM caiu, provavelmente porque a janela foi fechada. Rode
  `start-vm` e `build` de novo; o cache continua lá.

**3. Trazer e conferir.** O `fetch` confere o `.app`: assinatura ad-hoc com `runtime` nas flags,
as permissões de microfone e câmera, a versão e o macOS mínimo 14.0. Depois copia o `.dmg` para
`~/noxxie-builds/`, fora do repositório, e mostra o SHA-256.

```bash
.claude/skills/release/macos-dmg.sh fetch v<versão>
```

**4. Publicar.** Antes, espere o run da release terminar
(`gh run watch <id> --exit-status`, em segundo plano). O job `publish` reescreve o `SHA256SUMS`
e as notas, e publicar antes dele perderia a linha do macOS.

O bucket é do Lightsail e só aceita as chaves do próprio bucket, não IAM. O script usa
`FILES_ACCESS_KEY_ID` e `FILES_SECRET_ACCESS_KEY` do ambiente. Se elas não estiverem
definidas, peça que o usuário rode o comando ele mesmo, com `!` no prompt e as chaves na linha,
para o segredo não passar pela conversa:

```bash
! FILES_ACCESS_KEY_ID=... FILES_SECRET_ACCESS_KEY=... .claude/skills/release/macos-dmg.sh publish v<versão> [--latest]
```

Use `--latest` na mesma regra do workflow: release stable, ou nenhuma stable publicada ainda
(fase alpha e beta). Nunca use com uma versão mais antiga que a que está em `releases/latest/`.
O `publish` faz o seguinte:
- envia `noxxie_x64.dmg` ao bucket em `releases/v<versão>/` e, com `--latest`, em
  `releases/latest/`, que o `/download/mac` do site assina;
- anexa `noxxie_<versão>_x64.dmg` à release e acrescenta o hash dele ao `SHA256SUMS`;
- troca a linha "macOS" da tabela "Qual arquivo baixar?" pela do `.dmg`, marcada como beta.

Passe ao usuário o link da release e lembre que o `.dmg` não é notarizado. Na primeira
abertura, é preciso clicar com o botão direito e escolher **Abrir**.
