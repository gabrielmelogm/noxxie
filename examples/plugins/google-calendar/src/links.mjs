// Whose Google account each person linked, per installation (server): the
// refresh token the plugin uses to reach their calendar.

import { readFileSync, writeFileSync } from "node:fs";

export class Links {
  /** @param {string | null} file where the links are kept (only its owner reads it); null keeps them in memory (tests). */
  constructor(file) {
    this.file = file;
    /** @type {Record<string, Record<string, { refreshToken: string }>>} installation → person → link */
    this.links = {};
    if (file) {
      try { this.links = JSON.parse(readFileSync(file, "utf8")); } catch { /* first run */ }
    }
  }

  save() {
    if (this.file) writeFileSync(this.file, JSON.stringify(this.links, null, 2), { mode: 0o600 });
  }

  get(installationId, userId) {
    return this.links[installationId]?.[userId] ?? null;
  }

  /** Links (or links again) the person's account; returns the token it replaced, to revoke. */
  set(installationId, userId, refreshToken) {
    const previous = this.get(installationId, userId)?.refreshToken ?? null;
    (this.links[installationId] ??= {})[userId] = { refreshToken };
    this.save();
    return previous !== refreshToken ? previous : null;
  }

  /** @returns the removed link, so its token can be revoked. */
  unlink(installationId, userId) {
    const link = this.get(installationId, userId);
    if (link) {
      delete this.links[installationId][userId];
      this.save();
    }
    return link;
  }

  /** The plugin left the server: nobody's account stays linked there. Returns the tokens to revoke. */
  forgetInstallation(installationId) {
    const removed = Object.values(this.links[installationId] ?? {}).map(link => link.refreshToken);
    if (this.links[installationId]) {
      delete this.links[installationId];
      this.save();
    }
    return removed;
  }
}
