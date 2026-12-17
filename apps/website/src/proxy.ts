import { NextResponse, type NextRequest } from "next/server";
import { LOCALE_COOKIE, isLocale, localePath, negotiate } from "@/i18n/config";

/**
 * Pages live under /<locale>. A path without one (old links such as /pro or
 * /privacy, and the bare domain) goes to the language picked before, or the
 * browser's, or English.
 */
export function proxy(request: NextRequest) {
  const { pathname, search } = request.nextUrl;
  const first = pathname.split("/")[1];
  if (isLocale(first)) return;
  const cookie = request.cookies.get(LOCALE_COOKIE)?.value;
  const locale = isLocale(cookie) ? cookie : negotiate(request.headers.get("accept-language"));
  const url = request.nextUrl.clone();
  url.pathname = localePath(locale, pathname === "/" ? "/" : pathname);
  url.search = search;
  const response = NextResponse.redirect(url);
  // The answer depends on the visitor's language: caches must not share it.
  response.headers.set("Vary", "Accept-Language, Cookie");
  return response;
}

export const config = {
  // Not the route handlers (/api, /download), Next's own files, Vercel's
  // analytics, nor files with an extension (icons, images).
  matcher: ["/((?!api/|download/|_next/|_vercel/|\\.well-known/|.*\\.[^/]+$).*)"],
};
