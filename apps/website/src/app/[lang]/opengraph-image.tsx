import { ImageResponse } from "next/og";
import { DEFAULT_LOCALE, isLocale } from "@/i18n/config";
import { HOME } from "@/i18n/dictionaries/home";

// The preview shown when someone shares the site link, in the page's
// language. A static `alt` can't change with the language, so the alt comes
// from generateImageMetadata; that puts the image at
// /<lang>/opengraph-image/<id>.
const size = { width: 1200, height: 630 };

export async function generateImageMetadata({ params }: { params: { lang: string } | Promise<{ lang: string }> }) {
  const { lang } = await params;
  const locale = isLocale(lang) ? lang : DEFAULT_LOCALE;
  return [{ id: "share", alt: HOME[locale].og.alt, size, contentType: "image/png" }];
}

export default async function OpengraphImage({ params }: { params: Promise<{ lang: string }> }) {
  const { lang } = await params;
  const { tagline } = HOME[isLocale(lang) ? lang : DEFAULT_LOCALE].og;
  return new ImageResponse(
    (
      <div style={{ width: "100%", height: "100%", display: "flex", alignItems: "center", gap: 72, padding: "0 96px", background: "#1b1b1b", color: "#f5f5f2", fontFamily: "sans-serif" }}>
        <svg width="300" height="300" viewBox="0 0 100 100" fill="none" strokeWidth="16" strokeLinecap="round" strokeLinejoin="round">
          <polyline points="22,22 50,50 22,78" stroke="#ffffff" />
          <polyline points="78,22 50,50 78,78" stroke="#d4f542" />
        </svg>
        <div style={{ display: "flex", flexDirection: "column" }}>
          <div style={{ display: "flex", fontSize: 120 }}>
            <span>nox</span>
            {/* The fallback font leaves extra room after "nox"; pull the accent x back. */}
            <span style={{ color: "#d4f542", marginLeft: -16 }}>x</span>
            <span>ie</span>
          </div>
          <div style={{ display: "flex", fontSize: 40, color: "#b4b5b0", marginTop: 8 }}>{tagline}</div>
        </div>
      </div>
    ),
    size,
  );
}
