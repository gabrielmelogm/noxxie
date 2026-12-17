import Link from "next/link";
import { NoxxieMark, Wordmark } from "@/components/Brand";

const LINKS = [
  { href: "/#recursos", label: "Recursos" },
  { href: "/pro", label: "Pro" },
  { href: "/#download", label: "Download" },
];

/** The bar at the top of every page. `current` marks the page it is on. */
export function SiteHeader({ current }: { current?: "/pro" }) {
  return (
    <header className="sticky top-0 z-50 border-b border-line/70 bg-page/75 backdrop-blur-xl">
      <nav className="mx-auto flex h-16 max-w-6xl items-center justify-between px-4 sm:px-6">
        <Link href="/" className="flex items-center gap-2.5 text-xl">
          <NoxxieMark className="size-6" />
          <Wordmark />
          <span className="rounded-md bg-brand-soft px-1.5 py-0.5 text-[0.6rem] font-bold uppercase tracking-wider text-brand-text">Beta</span>
        </Link>
        <div className="flex items-center gap-1 text-sm font-semibold sm:gap-2">
          {LINKS.map(link => {
            const active = link.href === current;
            // Pro also shows on phones, where the other links don't fit.
            const visibility = link.href === "/pro" ? "block" : "hidden sm:block";
            return (
              <Link
                key={link.href}
                href={link.href}
                aria-current={active ? "page" : undefined}
                className={`${visibility} rounded-lg px-3 py-2 transition-colors hover:text-ink ${active ? "text-ink" : "text-ink-muted"}`}
              >
                {link.label}
              </Link>
            );
          })}
          <Link href="/#download" className="rounded-xl bg-brand px-4 py-2 text-on-brand transition-colors hover:bg-brand-hover">Baixar</Link>
        </div>
      </nav>
    </header>
  );
}
