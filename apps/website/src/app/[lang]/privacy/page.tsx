import type { Metadata, ResolvingMetadata } from "next";
import { notFound } from "next/navigation";
import { alternates, isLocale, ogLocales } from "@/i18n/config";
import { PRIVACY, PRIVACY_UPDATED } from "@/i18n/dictionaries/privacy";
import { LegalPage } from "@/components/LegalPage";

export async function generateMetadata(
  { params }: PageProps<"/[lang]/privacy">,
  parent: ResolvingMetadata,
): Promise<Metadata> {
  const { lang } = await params;
  if (!isLocale(lang)) return {};
  const { openGraph } = await parent;
  const { meta } = PRIVACY[lang];
  return {
    title: meta.title,
    description: meta.description,
    alternates: alternates(lang, "/privacy"),
    // Setting openGraph replaces the layout's, so keep its image (opengraph-image).
    openGraph: { title: meta.title, description: meta.description, type: "website", images: openGraph?.images, ...ogLocales(lang) },
  };
}

export default async function PrivacyPage({ params }: PageProps<"/[lang]/privacy">) {
  const { lang } = await params;
  if (!isLocale(lang)) notFound();
  const { title, intro, sections } = PRIVACY[lang];
  return <LegalPage locale={lang} title={title} updated={PRIVACY_UPDATED} intro={intro} sections={sections} />;
}
