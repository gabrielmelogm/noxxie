import { limited } from "@/lib/limits";
import { redirectToDownload } from "@/lib/releases";

// Signed link to the latest macOS DMG (src/lib/releases.ts), or the
// file in the GitHub release while the bucket has none.
export const dynamic = "force-dynamic";

export function GET(request: Request) {
  return limited("download", request, () => redirectToDownload("mac"));
}
