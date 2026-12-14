import { limited } from "@/lib/limits";
import { redirectToDownload } from "@/lib/releases";

// Signed link to releases/latest/noxxie_x64.dmg (src/lib/releases.ts), or the
// file in the GitHub release while the bucket has none.
export const dynamic = "force-dynamic";

export function GET(request: Request) {
  return limited("download", request, () => redirectToDownload("mac"));
}
