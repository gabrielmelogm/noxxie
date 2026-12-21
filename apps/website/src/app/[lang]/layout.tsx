import type { Metadata, Viewport } from "next";
import localFont from "next/font/local";
import { notFound } from "next/navigation";
import { Analytics } from "@vercel/analytics/next";
import { LOCALES, alternates, isLocale, ogLocales } from "@/i18n/config";
import { COMMON } from "@/i18n/dictionaries/common";
import { DETECT_PLATFORM_SCRIPT } from "@/lib/platform";
import "../globals.css";

const jakarta = localFont({
  src: "../fonts/PlusJakartaSans-latin.woff2",
  weight: "200 800",
  variable: "--font-jakarta",
  display: "swap",
});

// Every language is built ahead; any other first segment is a 404.
export const dynamicParams = false;

export function generateStaticParams() {
  return LOCALES.map(lang => ({ lang }));
}

export async function generateMetadata({ params }: LayoutProps<"/[lang]">): Promise<Metadata> {
  const { lang } = await params;
  if (!isLocale(lang)) return {};
  const { meta } = COMMON[lang];
  return {
    // Absolute links for the share image (opengraph-image.tsx).
    metadataBase: new URL("https://noxxie.io"),
    title: meta.title,
    description: meta.description,
    alternates: alternates(lang),
    openGraph: {
      title: "Noxxie",
      description: meta.ogDescription,
      type: "website",
      ...ogLocales(lang),
    },
  };
}

export const viewport: Viewport = {
  themeColor: [
    { media: "(prefers-color-scheme: dark)", color: "#1b1b1b" },
    { media: "(prefers-color-scheme: light)", color: "#f5f5f4" },
  ],
  colorScheme: "dark light",
};

export default async function RootLayout({ children, params }: LayoutProps<"/[lang]">) {
  const { lang } = await params;
  if (!isLocale(lang)) notFound();
  return (
    // data-os is set by the script below before React hydrates.
    <html lang={lang} className={jakarta.variable} suppressHydrationWarning>
      <head>
        <script dangerouslySetInnerHTML={{ __html: DETECT_PLATFORM_SCRIPT }} />
        <noscript>
          <style>{".reveal{opacity:1!important;transform:none!important}"}</style>
        </noscript>
      </head>
      <body>
        {children}
        <Analytics />
      </body>
    </html>
  );
}
