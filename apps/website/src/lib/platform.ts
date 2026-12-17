export type Platform = "windows" | "mac" | "linux";
/** What the visitor runs: a desktop platform, a phone/tablet, or not detected (yet). */
export type Visitor = Platform | "mobile" | "unknown";

export const PLATFORM_ORDER: Platform[] = ["windows", "linux", "mac"];

const RELEASES = "https://github.com/gabrielmelogm/noxxie/releases/latest";

/** Redirects to a signed link for the latest installer (src/app/download/windows/route.ts). */
const WINDOWS_INSTALLER = "/download/windows";
/** The same for the macOS disk image (src/app/download/mac/route.ts). */
const MAC_DISK_IMAGE = "/download/mac";

/**
 * stable: ready to download. alpha and beta: downloadable, marked as early
 * versions. soon: no build yet; the download is shown disabled.
 */
export type PlatformStatus = "stable" | "beta" | "alpha" | "soon";

/**
 * Download links. Override them with NEXT_PUBLIC_DOWNLOAD_* at build time.
 * The texts (each platform's detail and the status badge) are in
 * i18n/dictionaries/download.ts.
 */
export const PLATFORMS: Record<Platform, { name: string; href: string; status: PlatformStatus }> = {
  windows: {
    name: "Windows",
    href: process.env.NEXT_PUBLIC_DOWNLOAD_WINDOWS || WINDOWS_INSTALLER,
    status: "stable",
  },
  mac: {
    name: "macOS",
    href: process.env.NEXT_PUBLIC_DOWNLOAD_MAC || MAC_DISK_IMAGE,
    status: "beta",
  },
  linux: {
    name: "Linux",
    // The Linux button opens LINUX_PACKAGES instead of linking here.
    href: process.env.NEXT_PUBLIC_DOWNLOAD_LINUX || RELEASES,
    status: "beta",
  },
};

/**
 * The Linux packages, each redirecting to a signed link
 * (src/app/download/linux/[format]/route.ts). The hint under each one is in
 * i18n/dictionaries/download.ts.
 */
export const LINUX_PACKAGES = [
  { id: "appimage", label: "AppImage", ext: ".AppImage", href: "/download/linux/appimage" },
  { id: "deb", label: "Debian / Ubuntu", ext: ".deb", href: "/download/linux/deb" },
  { id: "rpm", label: "Fedora / RHEL", ext: ".rpm", href: "/download/linux/rpm" },
  { id: "flatpak", label: "Flatpak", ext: ".flatpak", href: "/download/linux/flatpak" },
] as const;

export type LinuxPackageId = (typeof LINUX_PACKAGES)[number]["id"];

export const isAvailable = (platform: Platform) => PLATFORMS[platform].status !== "soon";

/**
 * Runs in <head> before the first paint and stores the visitor's system in
 * <html data-os>, so the right download is highlighted without a flash.
 * iPadOS reports "Macintosh", so touch support tells it apart from a Mac;
 * Android reports "Linux", so phones are checked first.
 */
export const DETECT_PLATFORM_SCRIPT = `(function(){try{var n=navigator,p=((n.userAgentData&&n.userAgentData.platform)||n.platform||"")+" "+n.userAgent,o="unknown";if(/android|iphone|ipad|ipod|mobile/i.test(p)||(/mac/i.test(p)&&n.maxTouchPoints>1))o="mobile";else if(/win/i.test(p))o="windows";else if(/mac/i.test(p))o="mac";else if(/linux|x11|cros|bsd/i.test(p))o="linux";document.documentElement.dataset.os=o}catch(e){}})();`;

export function readVisitor(): Visitor {
  const os = document.documentElement.dataset.os;
  return os === "windows" || os === "mac" || os === "linux" || os === "mobile" ? os : "unknown";
}
