import { describe, expect, it } from "vitest";
import type { OwnPlugin } from "@noxxie/shared";
import { actionProblem, commandProblem, declared, emptyDraft, fromPlugin, nextVersion, problems, slugify, toManifest, validHttpsUrl } from "./plugins";

const draft = () => ({
  ...emptyDraft("Levi"),
  id: "placar-de-fala", name: "Placar de fala", description: "Mostra quem mais falou na sala.",
  endpoint: "https://placar.exemplo.dev/noxxie",
});

describe("plugin drafts", () => {
  it("derive the identifier from the name", () => {
    expect(slugify("Placar de Fala!")).toBe("placar-de-fala");
    expect(slugify("Ações rápidas")).toBe("acoes-rapidas");
    expect(slugify("2 jogos")).toBe("jogos");
    expect(slugify("x".repeat(40))).toHaveLength(32);
  });

  it("become the manifest the API expects", () => {
    const manifest = toManifest({
      ...draft(),
      grants: { "messages.send": { reason: "" }, "messages.read": { reason: " Contar votos. " } },
      commands: [{ name: "placar", description: "Mostra o placar" }],
      actions: [{ id: "encerrar", label: "Encerrar" }],
      icon: { id: "file-1", url: "/api/files/file-1/icon.png" },
    });
    expect(manifest).toEqual({
      manifestVersion: 1, id: "placar-de-fala", name: "Placar de fala", version: "1.0.0",
      description: "Mostra quem mais falou na sala.", author: { name: "Levi" }, icon: "file-1",
      endpoint: "https://placar.exemplo.dev/noxxie",
      features: {
        "messages.send": {}, "messages.read": { reason: "Contar votos." },
        commands: [{ name: "placar", description: "Mostra o placar" }],
        "ui.messageAction": [{ id: "encerrar", label: "Encerrar" }],
      },
    });
  });

  it("come back from a plugin with the next version", () => {
    const manifest = toManifest({ ...draft(), grants: { "channels.read": { reason: "Listar canais." } } });
    const plugin: OwnPlugin = { id: "p1", icon: null, manifest, installations: 2, createdAt: "", updatedAt: "" };
    const back = fromPlugin(plugin);
    expect(back.version).toBe("1.0.1");
    expect(back.grants).toEqual({ "channels.read": { reason: "Listar canais." } });
    expect(toManifest({ ...back, version: "1.0.0" })).toEqual(manifest);
    expect(nextVersion("2.9.9")).toBe("2.9.10");
    // A new version saved in the editor keeps the commands' translations.
    const translated = toManifest({ ...draft(), commands: [{ name: "placar", description: "Mostra o placar", descriptionLocalizations: { en: "Shows the scoreboard" } }] });
    expect(toManifest(fromPlugin({ ...plugin, manifest: translated })).features.commands).toEqual(translated.features.commands);
  });

  it("point each problem to its step", () => {
    expect(problems(draft())).toEqual([]);
    const found = problems({ ...emptyDraft(""), grants: {} });
    expect(found.map(problem => problem.step)).toEqual([1, 1, 1, 1, 2, 4]);
    expect(problems({ ...draft(), version: "1.0" })[0]).toEqual({ step: 1, message: "A versão deve seguir o formato 1.2.3." });
    expect(problems({ ...draft(), grants: {}, commands: [{ name: "x", description: "y" }] })).toEqual([]);
    expect(declared({ ...draft(), commands: [{ name: "x", description: "y" }] })).toEqual(["messages.send", "commands"]);
  });

  it("only accept public https endpoints", () => {
    expect(validHttpsUrl("https://plugin.exemplo.dev:8443/x")).toBe(true);
    for (const bad of ["http://plugin.exemplo.dev", "https://localhost/x", "https://127.0.0.1/", "https://api.internal/", "https://intranet/", "ftp://a.dev"]) {
      expect(validHttpsUrl(bad)).toBe(false);
    }
  });

  it("check commands and actions before adding them", () => {
    expect(commandProblem("placar", "Mostra o placar", [])).toBeNull();
    expect(commandProblem("Placar", "x", [])).toMatch(/minúsculas/);
    expect(commandProblem("placar", "", [])).toMatch(/Descreva/);
    expect(commandProblem("placar", "x", [{ name: "placar", description: "x" }])).toMatch(/Já existe/);
    expect(actionProblem("Encerrar enquete", [])).toBeNull();
    expect(actionProblem("Encerrar enquete", [{ id: "encerrar-enquete", label: "Encerrar enquete" }])).toMatch(/Já existe/);
  });
});
