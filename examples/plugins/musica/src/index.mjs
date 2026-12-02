// Plugin de música do noxxie: recebe as instalações no endpoint do
// manifesto, conecta em cada servidor e toca as músicas pedidas com /tocar.
//
// Variáveis de ambiente (veja o README):
//   NOXXIE_API_URL   endereço da API, com /api (padrão http://127.0.0.1:3001/api)
//   PLUGIN_SECRET    chave de assinatura mostrada ao criar o plugin (nxs_…)
//   PORT, HOST       onde ouvir as entregas (padrão 127.0.0.1:8787)
//   DATA_DIR         onde guardar os tokens das instalações (padrão ./data)
//   VOLUME           volume da música, de 0 a 1 (padrão 0.35)

import { createServer } from "node:http";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { Installation } from "./installation.mjs";
import { verifyDelivery } from "./signature.mjs";

const api = process.env.NOXXIE_API_URL ?? "http://127.0.0.1:3001/api";
const secret = process.env.PLUGIN_SECRET ?? "";
const port = Number(process.env.PORT ?? 8787);
const host = process.env.HOST ?? "127.0.0.1";
const dataDir = process.env.DATA_DIR ?? "data";
const volume = Math.min(1, Math.max(0, Number(process.env.VOLUME ?? 0.35)));
const log = (...args) => console.log(new Date().toISOString(), ...args);

if (!secret.startsWith("nxs_")) {
  console.error("Defina PLUGIN_SECRET com a chave de assinatura do plugin (nxs_…). Veja o README.");
  process.exit(1);
}

mkdirSync(dataDir, { recursive: true, mode: 0o700 });
const store = join(dataDir, "installations.json");
/** @type {Map<string, { id: string, serverId: string, serverName?: string, token: string }>} */
const saved = new Map();
try {
  for (const item of JSON.parse(readFileSync(store, "utf8"))) saved.set(item.id, item);
} catch { /* first run */ }
const save = () => writeFileSync(store, JSON.stringify([...saved.values()], null, 2), { mode: 0o600 });

/** @type {Map<string, Installation>} */
const live = new Map();
function start(data) {
  live.get(data.id)?.close();
  const installation = new Installation(data, { api, log, volume });
  live.set(data.id, installation);
  installation.connect();
}
function stop(id) {
  live.get(id)?.close();
  live.delete(id);
  saved.delete(id);
  save();
}

const server = createServer((request, response) => {
  if (request.method !== "POST") { response.writeHead(405).end(); return; }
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
    const delivery = JSON.parse(body);
    if (delivery.type === "installation.created") {
      const data = { id: delivery.installationId, serverId: delivery.serverId, serverName: delivery.serverName, token: delivery.token };
      saved.set(data.id, data);
      save();
      log(`instalado em ${data.serverName ?? data.serverId}`);
      start(data);
    } else if (delivery.type === "installation.deleted") {
      log(`removido de ${delivery.serverId}`);
      stop(delivery.installationId);
    }
    response.writeHead(204).end();
  });
});

server.listen(port, host, () => {
  log(`esperando entregas em http://${host}:${port} (API: ${api})`);
  for (const data of saved.values()) start(data);
});

for (const signal of ["SIGINT", "SIGTERM"]) {
  process.on(signal, () => {
    for (const installation of live.values()) installation.close();
    server.close();
    process.exit(0);
  });
}
