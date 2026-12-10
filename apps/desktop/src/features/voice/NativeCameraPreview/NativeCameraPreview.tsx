import { useT } from "@/i18n";
import { nativeCamera } from "@/lib/nativeCamera";
import { devices } from "@/locales/devices";
import { NativeFramePreview } from "@/features/voice/NativeFramePreview";
import type { FramePull } from "@/lib/frames";

/** Live preview of the native camera (Linux). */
export function NativeCameraPreview({ active, mirrored, onError, pull = nativeCamera.frame }: {
  active: boolean;
  mirrored: boolean;
  onError: (message?: string) => void;
  /** Frames to draw (the camera with a background effect); the camera's own by default. */
  pull?: FramePull;
}) {
  const t = useT(devices);
  return (
    <NativeFramePreview
      active={active}
      pull={pull}
      label={t("webcamPreview")}
      mirrored={mirrored}
      onError={onError}
    />
  );
}
