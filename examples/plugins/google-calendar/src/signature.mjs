import { createHash, createHmac, timingSafeEqual } from "node:crypto";

/** Deliveries older than this are refused, so a captured one can't be replayed later. */
const MAX_AGE_SECONDS = 5 * 60;

/**
 * Whether a delivery came from noxxie: `X-Noxxie-Signature` is `sha256=` and
 * the HMAC-SHA256 of `{timestamp}.{body}`, keyed with the hex SHA-256 of the
 * plugin's secret.
 */
export function verifyDelivery({ secret, body, timestamp, signature, now = Date.now() / 1000 }) {
  if (!/^\d+$/.test(timestamp) || Math.abs(now - Number(timestamp)) > MAX_AGE_SECONDS) return false;
  const key = createHash("sha256").update(secret).digest("hex");
  const expected = Buffer.from(`sha256=${createHmac("sha256", key).update(`${timestamp}.${body}`).digest("hex")}`);
  const given = Buffer.from(signature);
  return given.length === expected.length && timingSafeEqual(given, expected);
}
