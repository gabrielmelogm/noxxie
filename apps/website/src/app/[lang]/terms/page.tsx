import type { Metadata, ResolvingMetadata } from "next";
import { notFound } from "next/navigation";
import { alternates, isLocale, ogLocales } from "@/i18n/config";
import { TERMS, TERMS_UPDATED } from "@/i18n/dictionaries/terms";
import { LegalPage } from "@/components/LegalPage";

export async function generateMetadata(
  { params }: PageProps<"/[lang]/terms">,
  parent: ResolvingMetadata,
): Promise<Metadata> {
  const { lang } = await params;
  if (!isLocale(lang)) return {};
  const { openGraph } = await parent;
  const { meta } = TERMS[lang];
  return {
    title: meta.title,
    description: meta.description,
    alternates: alternates(lang, "/terms"),
    // Setting openGraph replaces the layout's, so keep its image (opengraph-image).
    openGraph: { title: meta.title, description: meta.description, type: "website", images: openGraph?.images, ...ogLocales(lang) },
  };
}

export default async function TermsPage({ params }: PageProps<"/[lang]/terms">) {
  const { lang } = await params;
  if (!isLocale(lang)) notFound();
  const { title, intro, sections } = TERMS[lang];
  return <LegalPage locale={lang} title={title} updated={TERMS_UPDATED} intro={intro} sections={sections} />;
}
