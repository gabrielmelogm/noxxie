import type { Metadata, ResolvingMetadata } from "next";
import { notFound } from "next/navigation";
import { alternates, isLocale, ogLocales } from "@/i18n/config";
import { DELETE_ACCOUNT, DELETE_ACCOUNT_UPDATED } from "@/i18n/dictionaries/delete-account";
import { LegalPage } from "@/components/LegalPage";

export async function generateMetadata(
  { params }: PageProps<"/[lang]/delete-account">,
  parent: ResolvingMetadata,
): Promise<Metadata> {
  const { lang } = await params;
  if (!isLocale(lang)) return {};
  const { openGraph } = await parent;
  const { meta } = DELETE_ACCOUNT[lang];
  return {
    title: meta.title,
    description: meta.description,
    alternates: alternates(lang, "/delete-account"),
    // Setting openGraph replaces the layout's, so keep its image (opengraph-image).
    openGraph: { title: meta.title, description: meta.description, type: "website", images: openGraph?.images, ...ogLocales(lang) },
  };
}

export default async function DeleteAccountPage({ params }: PageProps<"/[lang]/delete-account">) {
  const { lang } = await params;
  if (!isLocale(lang)) notFound();
  const { title, intro, sections } = DELETE_ACCOUNT[lang];
  return <LegalPage locale={lang} title={title} updated={DELETE_ACCOUNT_UPDATED} intro={intro} sections={sections} />;
}
