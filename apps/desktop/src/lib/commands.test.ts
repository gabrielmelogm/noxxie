import { describe, expect, it } from "vitest";
import type { ServerCommand } from "@noxxie/shared";
import { commandMatches, commandQuery, localizedDescription, parseCommand } from "./commands";

const plugin = { id: "plugin-1", name: "Música", plugin: true };
const commands: ServerCommand[] = [
  { pluginId: "plugin-1", plugin, name: "tocar", description: "Toca uma música", options: [{ name: "musica", type: "string", required: true }] },
  { pluginId: "plugin-1", plugin, name: "parar", description: "Para a música" },
  { pluginId: "plugin-1", plugin, name: "volume", description: "Muda o volume", options: [{ name: "nivel", type: "integer" }] },
];

describe("plugin commands in the message field", () => {
  it("offer commands while only `/name` is typed", () => {
    expect(commandQuery("/")).toBe("");
    expect(commandQuery("/To")).toBe("to");
    expect(commandQuery("/tocar lofi")).toBeNull();
    expect(commandQuery("oi /tocar")).toBeNull();
    expect(commandMatches(commands, "").map(c => c.name)).toEqual(["tocar", "parar", "volume"]);
    expect(commandMatches(commands, "p").map(c => c.name)).toEqual(["parar"]);
  });

  it("turn the text after the name into the first option", () => {
    expect(parseCommand("/tocar  Lofi para estudar ", commands)).toEqual({ command: commands[0], options: { musica: "Lofi para estudar" } });
    expect(parseCommand("/parar", commands)).toEqual({ command: commands[1], options: {} });
    expect(parseCommand("/volume 7", commands)).toEqual({ command: commands[2], options: { nivel: 7 } });
    expect(parseCommand("/tocar", commands)).toEqual({ command: commands[0], missing: "musica" });
    // Anything else is a message.
    expect(parseCommand("/shrug", commands)).toBeNull();
    expect(parseCommand("tocar lofi", commands)).toBeNull();
  });
});

describe("localizedDescription", () => {
  const command = { description: "Mostra os seus eventos", descriptionLocalizations: { en: "Shows your events", es: "" } };

  it("uses the app's language and falls back to the manifest's description", () => {
    expect(localizedDescription(command, "en")).toBe("Shows your events");
    expect(localizedDescription(command, "pt-BR")).toBe("Mostra os seus eventos");
    expect(localizedDescription(command, "es")).toBe("Mostra os seus eventos");
    expect(localizedDescription({ description: "Sem tradução" }, "en")).toBe("Sem tradução");
    expect(localizedDescription({}, "en")).toBe("");
  });
});
