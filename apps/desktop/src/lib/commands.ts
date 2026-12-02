import { useEffect, useState } from "react";
import type { CommandOptionValue, ServerCommand } from "@noxxie/shared";
import { api } from "./api";

/** The commands of each server, fetched once per session and shared by its channels. */
const cache = new Map<string, Promise<ServerCommand[]>>();

/** The commands of the server's plugins; empty outside servers or while loading. */
export function useServerCommands(serverId: string | null | undefined): ServerCommand[] {
  const [commands, setCommands] = useState<ServerCommand[]>([]);
  useEffect(() => {
    setCommands([]);
    if (!serverId) return;
    let alive = true;
    let request = cache.get(serverId);
    if (!request) {
      request = api.serverCommands(serverId);
      cache.set(serverId, request);
      // A failure is tried again the next time a channel opens.
      request.catch(() => cache.delete(serverId));
    }
    request.then(found => { if (alive) setCommands(found); }, () => {});
    return () => { alive = false; };
  }, [serverId]);
  return commands;
}

/** Forgets the cached commands, e.g. after a plugin was installed or removed. */
export function forgetServerCommands(serverId?: string) {
  if (serverId) cache.delete(serverId); else cache.clear();
}

/** The `/name` being typed as the whole field, before any space; null otherwise. */
export function commandQuery(text: string): string | null {
  const match = /^\/([a-z0-9_-]*)$/i.exec(text);
  return match ? match[1].toLowerCase() : null;
}

export function commandMatches(commands: ServerCommand[], query: string): ServerCommand[] {
  return commands.filter(command => command.name.startsWith(query)).slice(0, 10);
}

export type ParsedCommand =
  | { command: ServerCommand; options: Record<string, CommandOptionValue> }
  | { command: ServerCommand; missing: string }
  | null;

/**
 * A known command typed in the field, e.g. `/tocar lofi`: what follows the
 * name fills the command's first option. Null when the text is not one of
 * the commands (it is then sent as a message).
 */
export function parseCommand(text: string, commands: ServerCommand[]): ParsedCommand {
  const match = /^\/([a-z0-9_-]+)(?:\s+([\s\S]*))?$/i.exec(text.trim());
  if (!match) return null;
  const command = commands.find(item => item.name === match[1].toLowerCase());
  if (!command) return null;
  const rest = (match[2] ?? "").trim();
  const first = command.options?.[0];
  if (!first) return { command, options: {} };
  if (!rest) return first.required ? { command, missing: first.name } : { command, options: {} };
  let value: CommandOptionValue = rest;
  if (first.type === "integer" && /^-?\d+$/.test(rest)) value = Number(rest);
  if (first.type === "boolean" && /^(sim|s|yes|y|true|1)$/i.test(rest)) value = true;
  if (first.type === "boolean" && /^(não|nao|n|no|false|0)$/i.test(rest)) value = false;
  return { command, options: { [first.name]: value } };
}
