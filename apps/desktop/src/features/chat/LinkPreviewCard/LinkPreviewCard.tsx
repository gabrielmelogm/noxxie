import { useEffect, useRef, useState, type MouseEvent, type ReactNode } from "react";
import type { LinkPreview } from "@noxxie/shared";
import { ExternalLink, Play } from "lucide-react";
import { formatDate, useT } from "@/i18n";
import { mediaUrl } from "@/lib/api";
import { openExternal } from "@/lib/external";
import { chat } from "@/locales/chat";
import styles from "./LinkPreviewCard.module.css";

/** Past this, a preview still loading is given up on: the server stopped before finishing it. */
export const LOADING_LIMIT = 15_000;

/** Only the API's own copies: showing a card never contacts the linked site. */
export function previewImage(url?: string) {
  return url?.startsWith("/api/files/") ? mediaUrl(url) : undefined;
}

/** The address of the player, only when it is one of the API's embed pages. */
export function playerUrl(player?: string) {
  return player && /^\/api\/embed\/[a-z]+\/[\w-]+(\?[\w=&-]*)?$/.test(player) ? mediaUrl(player) : undefined;
}

/** "3:07", "1:02:09". */
export function durationLabel(seconds: number) {
  const total = Math.max(0, Math.round(seconds));
  const pad = (value: number) => String(value).padStart(2, "0");
  const hours = Math.floor(total / 3600), minutes = Math.floor(total / 60) % 60;
  return hours ? `${hours}:${pad(minutes)}:${pad(total % 60)}` : `${minutes}:${pad(total % 60)}`;
}

/** The site's icon, or its first letter. */
export function SiteIcon({ preview, large = false }: { preview: LinkPreview; large?: boolean }) {
  const src = previewImage(preview.icon);
  const [failed, setFailed] = useState<string>();
  const className = `${styles.icon} ${large ? styles.large : ""}`;
  return src && src !== failed
    ? <img className={className} src={src} alt="" onError={() => setFailed(src)} />
    : <span className={className} aria-hidden="true">{preview.site.charAt(0).toUpperCase()}</span>;
}

/** An image that goes away when it cannot be loaded. */
export function PreviewImage({ preview }: { preview: LinkPreview }) {
  const src = previewImage(preview.image?.url);
  const [failed, setFailed] = useState<string>();
  return src && src !== failed ? <img src={src} alt="" loading="lazy" onError={() => setFailed(src)} /> : null;
}

/** Turns true when a preview has been loading for too long, without waiting for another render. */
function useLoadingExpired(loading: boolean, createdAt: string) {
  // The computer's clock may be off: never wait longer than the limit.
  const left = () => Math.min(LOADING_LIMIT, Math.max(0, new Date(createdAt).getTime() + LOADING_LIMIT - Date.now()) || 0);
  const [expired, setExpired] = useState(() => loading && !left());
  useEffect(() => {
    if (!loading) return;
    const wait = left();
    setExpired(!wait);
    if (!wait) return;
    const timer = setTimeout(() => setExpired(true), wait);
    return () => clearTimeout(timer);
  }, [loading, createdAt]);
  return loading && expired;
}

/** Stops the player that is on, if any: only one plays at a time. */
let stopCurrent: (() => void) | null = null;

/** The video's cover, which becomes the player once clicked: nothing from the site loads before that. */
function Player({ preview, src, title }: { preview: LinkPreview; src: string; title: string }) {
  const t = useT(chat);
  const [playing, setPlaying] = useState(false);
  const frame = useRef<HTMLIFrameElement>(null);
  useEffect(() => {
    if (!playing) return;
    const stop = () => setPlaying(false);
    stopCurrent?.();
    stopCurrent = stop;
    // The button that had the focus is gone.
    frame.current?.focus({ preventScroll: true });
    return () => { if (stopCurrent === stop) stopCurrent = null; };
  }, [playing]);
  if (playing) {
    // `allow-same-origin` is what the sites' own players need to run; without
    // `allow-popups` and `allow-top-navigation` they cannot leave the card.
    return <div className={styles.media}>
      <iframe ref={frame} src={src} title={t("linkPlayer", { site: preview.site, title })} sandbox="allow-scripts allow-same-origin"
        allow="autoplay; encrypted-media; fullscreen; picture-in-picture" allowFullScreen />
    </div>;
  }
  return <button type="button" className={styles.media} aria-label={t("linkPlay", { title })} onClick={() => setPlaying(true)}>
    <PreviewImage preview={preview} />
    <span className={styles.inApp}><i />{t("linkInApp")}</span>
    <span className={styles.play}><Play size={26} fill="currentColor" aria-hidden="true" /></span>
    {!!preview.duration && <span className={styles.duration}>{durationLabel(preview.duration)}</span>}
  </button>;
}

/** What opens the page in the browser. */
function PageLink({ preview, className, children }: { preview: LinkPreview; className: string; children: ReactNode }) {
  const t = useT(chat);
  const safe = /^https?:\/\//i.test(preview.url);
  return <a className={className} href={safe ? preview.url : undefined} title={t("linkOpen", { site: preview.site })} target="_blank" rel="noopener noreferrer"
    onClick={(event: MouseEvent) => { event.preventDefault(); if (safe) void openExternal(preview.url); }}>{children}</a>;
}

function postDate(iso?: string) {
  return iso && !Number.isNaN(new Date(iso).getTime()) ? formatDate(iso, { day: "numeric", month: "short", year: "numeric" }) : "";
}

/**
 * The preview of a message's link. Videos from trusted sites play inside the
 * card; posts and pages open in the browser. `createdAt`: when it began loading.
 */
export function LinkPreviewCard({ preview, createdAt }: { preview: LinkPreview; createdAt: string }) {
  const t = useT(chat);
  const expired = useLoadingExpired(preview.kind === "loading", createdAt);
  if (preview.kind === "loading" && !expired) {
    return <div className={`${styles.card} ${styles.minimal}`} role="status" aria-label={t("linkLoading")}>
      <span className={styles.skeletonIcon} /><span className={styles.skeletonLines}><span /><span /></span>
    </div>;
  }

  const site = <span className={styles.site}><SiteIcon preview={preview} />{preview.site}</span>;
  const image = previewImage(preview.image?.url);

  if (preview.kind === "post" && (preview.description || preview.title)) {
    const handle = preview.author?.handle.replace(/^@/, "");
    const name = preview.author?.name || handle || preview.site;
    return <PageLink preview={preview} className={styles.card}>
      <span className={styles.post}>
        <span className={styles.author}>
          <span className={styles.initial} aria-hidden="true">{Array.from(name)[0]?.toUpperCase()}</span>
          <span className={styles.names}><strong>{name}</strong>{handle && <small>@{handle}</small>}</span>
          <SiteIcon preview={preview} />
        </span>
        <span className={styles.postText}>{preview.description || preview.title}</span>
        <small className={styles.footer}>{[postDate(preview.publishedAt), preview.site].filter(Boolean).join(" · ")}</small>
      </span>
      {image && <span className={styles.media}><PreviewImage preview={preview} /></span>}
    </PageLink>;
  }

  // Who made the video says more than its description, usually a list of links.
  const byline = preview.author?.name || preview.description;
  const player = playerUrl(preview.player);
  if (player && (preview.kind === "video" || preview.kind === "reel")) {
    return <div className={`${styles.card} ${preview.kind === "reel" ? styles.reel : ""}`}>
      <Player key={player} preview={preview} src={player} title={preview.title || preview.site} />
      <PageLink preview={preview} className={styles.body}>
        {site}
        {preview.title && <strong className={styles.title}>{preview.title}</strong>}
        {byline && <span className={styles.description}>{byline}</span>}
      </PageLink>
    </div>;
  }

  if (preview.kind === "loading" || preview.kind === "none" || !(preview.title || preview.description || image)) {
    return <PageLink preview={preview} className={`${styles.card} ${styles.minimal}`}>
      <SiteIcon preview={preview} large />
      <span className={styles.names}><strong>{preview.site}</strong><small>{t("linkNone")}</small></span>
      <ExternalLink size={16} aria-hidden="true" />
    </PageLink>;
  }

  return <PageLink preview={preview} className={styles.card}>
    {image && <span className={styles.media}><PreviewImage preview={preview} /></span>}
    <span className={styles.body}>
      {site}
      {preview.title && <strong className={styles.title}>{preview.title}</strong>}
      {preview.description && <span className={styles.description}>{preview.description}</span>}
    </span>
  </PageLink>;
}
