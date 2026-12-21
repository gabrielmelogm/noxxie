import type { Locale } from "@/i18n/config";
import type { LinuxPackageId, Platform, PlatformStatus } from "@/lib/platform";

// Texts of the download buttons and cards (components/Download.tsx and
// LinuxPackages.tsx). English is the reference: the other languages must have
// the same keys. `{name}` is replaced by the platform's name.

const en = {
  /** Badge next to a platform; nothing is shown for stable ones. */
  status: { alpha: "Alpha", beta: "Beta", soon: "Coming soon" } satisfies Record<Exclude<PlatformStatus, "stable">, string>,
  /** Under each platform's name. */
  detail: {
    windows: "Windows 10 and 11 · .exe installer",
    mac: "macOS 14 or later · .dmg disk image",
    linux: "AppImage, .deb, .rpm or Flatpak · x86_64",
  } satisfies Record<Platform, string>,
  /** Under each Linux package. */
  linuxHint: {
    appimage: "Any distro · nothing to install",
    deb: "Ubuntu, Debian, Mint, Pop!_OS",
    rpm: "Fedora, RHEL, openSUSE",
    flatpak: "Silverblue, Bazzite, SteamOS · sandboxed",
  } satisfies Record<LinuxPackageId, string>,
  downloadFor: "Download for {name}",
  downloadApp: "Download Noxxie",
  mobile: "Noxxie is a desktop app. Open this page on your computer to download it.",
  alsoAvailable: "Also available for",
  available: "Available for",
  detected: "We detected your system",
  download: "Download",
  /** Screen readers only, right after "Download". */
  downloadForSr: " for {name}",
};

export type DownloadDictionary = typeof en;

const ptBR: DownloadDictionary = {
  status: { alpha: "Alpha", beta: "Beta", soon: "Em breve" },
  detail: {
    windows: "Windows 10 e 11 · instalador .exe",
    mac: "macOS 14 ou mais novo · imagem .dmg",
    linux: "AppImage, .deb, .rpm ou Flatpak · x86_64",
  },
  linuxHint: {
    appimage: "Qualquer distro · sem instalação",
    deb: "Ubuntu, Debian, Mint, Pop!_OS",
    rpm: "Fedora, RHEL, openSUSE",
    flatpak: "Silverblue, Bazzite, SteamOS · isolado",
  },
  downloadFor: "Baixar para {name}",
  downloadApp: "Baixar o Noxxie",
  mobile: "O Noxxie é um app para computador. Abra esta página no seu PC para baixar.",
  alsoAvailable: "Também disponível para",
  available: "Disponível para",
  detected: "Detectamos seu sistema",
  download: "Baixar",
  downloadForSr: " para {name}",
};

const es: DownloadDictionary = {
  status: { alpha: "Alpha", beta: "Beta", soon: "Próximamente" },
  detail: {
    windows: "Windows 10 y 11 · instalador .exe",
    mac: "macOS 14 o posterior · imagen .dmg",
    linux: "AppImage, .deb, .rpm o Flatpak · x86_64",
  },
  linuxHint: {
    appimage: "Cualquier distro · sin instalación",
    deb: "Ubuntu, Debian, Mint, Pop!_OS",
    rpm: "Fedora, RHEL, openSUSE",
    flatpak: "Silverblue, Bazzite, SteamOS · aislado",
  },
  downloadFor: "Descargar para {name}",
  downloadApp: "Descargar Noxxie",
  mobile: "Noxxie es una app para computadora. Abre esta página en tu PC para descargarla.",
  alsoAvailable: "También disponible para",
  available: "Disponible para",
  detected: "Detectamos tu sistema",
  download: "Descargar",
  downloadForSr: " para {name}",
};

export const DOWNLOAD: Record<Locale, DownloadDictionary> = { en, "pt-BR": ptBR, es };

/** Puts the platform's name in a text with `{name}`. */
export const withName = (text: string, name: string) => text.replace("{name}", name);
