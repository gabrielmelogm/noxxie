/** ID of the camera's heading in Settings → Voz e vídeo. */
export const VIDEO_SECTION_ID = "video-title";

/** How long to wait for the settings (loaded on demand) to show the section. */
const REVEAL_TIMEOUT_MS = 3000;
const REVEAL_STEP_MS = 50;

/**
 * Scrolls the settings that are opening to the camera section, once it is
 * on the page.
 */
export function revealVideoSettings() {
  const started = Date.now();
  const attempt = () => {
    const heading = document.getElementById(VIDEO_SECTION_ID);
    if (heading) {
      heading.scrollIntoView({ block: "start" });
      return;
    }
    if (Date.now() - started < REVEAL_TIMEOUT_MS) setTimeout(attempt, REVEAL_STEP_MS);
  };
  setTimeout(attempt, 0);
}
