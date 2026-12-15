// Plugin do Google Agenda do noxxie: recebe as instalações no endpoint do
// manifesto, conecta em cada servidor e responde ao /agenda: listar, criar
// eventos e ligar a conta do Google de cada pessoa por OAuth.
//
// Variáveis de ambiente (veja o README):
//   NOXXIE_API_URL        endereço da API, com /api (padrão http://127.0.0.1:3001/api)
//   PLUGIN_SECRET         chave de assinatura mostrada ao criar o plugin (nxs_…)
//   GOOGLE_CLIENT_ID      cliente OAuth (aplicativo da Web) do Google Cloud
//   GOOGLE_CLIENT_SECRET  segredo desse cliente
//   PUBLIC_URL            endereço do plugin no navegador (padrão http://localhost:PORT);
//                         o Google volta para PUBLIC_URL/oauth/callback
//   PORT, HOST            onde ouvir (padrão 127.0.0.1:8788)
//   DATA_DIR              onde guardar os tokens (padrão ./data)

import { createServer } from "node:http";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { Google } from "./google.mjs";
import { translator } from "./i18n.mjs";
import { Installation } from "./installation.mjs";
import { Links } from "./links.mjs";
import { Authorizations, PAGE_HEADERS } from "./oauth.mjs";
import { verifyDelivery } from "./signature.mjs";

const api = process.env.NOXXIE_API_URL ?? "http://127.0.0.1:3001/api";
const secret = process.env.PLUGIN_SECRET ?? "";
const clientId = process.env.GOOGLE_CLIENT_ID ?? "";
const clientSecret = process.env.GOOGLE_CLIENT_SECRET ?? "";
const port = Number(process.env.PORT ?? 8788);
const host = process.env.HOST ?? "127.0.0.1";
const publicUrl = (process.env.PUBLIC_URL ?? `http://localhost:${port}`).replace(/\/$/, "");
const dataDir = process.env.DATA_DIR ?? "data";
const log = (...args) => console.log(new Date().toISOString(), ...args);

if (!secret.startsWith("nxs_")) {
  console.error("Defina PLUGIN_SECRET com a chave de assinatura do plugin (nxs_…). Veja o README.");
  process.exit(1);
}
if (!clientId || !clientSecret) {
  console.error("Defina GOOGLE_CLIENT_ID e GOOGLE_CLIENT_SECRET com o cliente OAuth do Google. Veja o README.");
  process.exit(1);
}

const google = new Google({ clientId, clientSecret, redirectUri: `${publicUrl}/oauth/callback` });
mkdirSync(dataDir, { recursive: true, mode: 0o700 });
const links = new Links(join(dataDir, "links.json"));
const store = join(dataDir, "installations.json");
/** @type {Map<string, { id: string, serverId: string, serverName?: string, token: string }>} */
const saved = new Map();
try {
  for (const item of JSON.parse(readFileSync(store, "utf8"))) saved.set(item.id, item);
} catch { /* first run */ }
const save = () => writeFileSync(store, JSON.stringify([...saved.values()], null, 2), { mode: 0o600 });

/** @type {Map<string, Installation>} */
const live = new Map();
const authorizations = new Authorizations({
  google, links, publicUrl, log,
  // Back from Google: tells the channel where /agenda conectar was used.
  onLinked: pending => {
    log(`agenda ligada para ${pending.user.id}`);
    live.get(pending.installationId)?.reply({ id: pending.interactionId }, translator(pending.locale)("linked", { name: pending.user.name }));
  },
});

function start(data) {
  live.get(data.id)?.close();
  const installation = new Installation(data, { api, log, google, links, authorizations });
  live.set(data.id, installation);
  installation.connect();
}
function stop(id) {
  live.get(id)?.close();
  live.delete(id);
  saved.delete(id);
  save();
  // Nobody's Google account stays reachable through a server the plugin left.
  for (const token of links.forgetInstallation(id)) google.revoke(token).catch(error => log("não deu para revogar:", error.message));
}

function delivery(request, response) {
  let body = "";
  request.setEncoding("utf8");
  request.on("data", chunk => {
    body += chunk;
    if (body.length > 64 * 1024) request.destroy();
  });
  request.on("end", () => {
    const ok = verifyDelivery({
      secret, body,
      timestamp: String(request.headers["x-noxxie-timestamp"] ?? ""),
      signature: String(request.headers["x-noxxie-signature"] ?? ""),
    });
    if (!ok) { log("entrega com assinatura inválida recusada"); response.writeHead(401).end(); return; }
    const event = JSON.parse(body);
    if (event.type === "installation.created") {
      const data = { id: event.installationId, serverId: event.serverId, serverName: event.serverName, token: event.token };
      saved.set(data.id, data);
      save();
      log(`instalado em ${data.serverName ?? data.serverId}`);
      start(data);
    } else if (event.type === "installation.deleted") {
      log(`removido de ${event.serverId}`);
      stop(event.installationId);
    }
    response.writeHead(204).end();
  });
}

const server = createServer((request, response) => {
  if (request.method === "POST") { delivery(request, response); return; }
  if (request.method !== "GET") { response.writeHead(405).end(); return; }
  // The pages of the OAuth flow, opened in the person's browser.
  authorizations.handle(new URL(request.url ?? "/", publicUrl)).then(result => {
    if (!result) { response.writeHead(404).end(); return; }
    response.writeHead(result.status, PAGE_HEADERS).end(result.body);
  }, error => {
    log("página falhou:", error.message);
    response.writeHead(500).end();
  });
});

server.listen(port, host, () => {
  log(`esperando entregas em http://${host}:${port} (API: ${api}); OAuth volta em ${publicUrl}/oauth/callback`);
  for (const data of saved.values()) start(data);
});

for (const signal of ["SIGINT", "SIGTERM"]) {
  process.on(signal, () => {
    for (const installation of live.values()) installation.close();
    server.close();
    process.exit(0);
  });
}
