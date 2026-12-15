// Audius (https://audius.co) is a free, open music catalog with a public
// API: no key, only an `app_name` that identifies who is calling.

const API = "https://api.audius.co/v1";
const APP_NAME = "noxxie-musica";

/**
 * @typedef {{ id: string, title: string, artist: string, duration: number, url: string, link: string }} Track
 */

/** The first song that can be streamed for a search, or null. */
export async function search(query, fetchImpl = fetch) {
  const url = `${API}/tracks/search?${new URLSearchParams({ query, app_name: APP_NAME })}`;
  const response = await fetchImpl(url, { signal: AbortSignal.timeout(10_000) });
  if (!response.ok) throw new Error(`Audius respondeu ${response.status}`);
  const { data } = await response.json();
  const found = (data ?? []).find(track => track.is_streamable !== false);
  return found ? toTrack(found) : null;
}

/** @returns {Track} */
export function toTrack(track) {
  return {
    id: track.id,
    title: String(track.title ?? "Sem título").slice(0, 120),
    artist: String(track.user?.name ?? "Artista desconhecido").slice(0, 80),
    duration: Number(track.duration) || 0,
    url: `${API}/tracks/${encodeURIComponent(track.id)}/stream?app_name=${APP_NAME}`,
    link: track.permalink ? `https://audius.co${track.permalink}` : "https://audius.co",
  };
}

/** 3:07, or 1:02:05 for long sets. */
export function formatDuration(seconds) {
  const total = Math.max(0, Math.round(seconds));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = String(total % 60).padStart(2, "0");
  return h ? `${h}:${String(m).padStart(2, "0")}:${s}` : `${m}:${s}`;
}
