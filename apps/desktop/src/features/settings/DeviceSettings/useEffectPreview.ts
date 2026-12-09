import { useEffect, useState } from "react";
import type { EffectStatus } from "@/lib/cameraEffect/compositor";
import { effectTrack, NativeEffectLoop } from "@/lib/cameraEffect/pipelines";
import type { FramePull } from "@/lib/frames";
import { nativeCamera } from "@/lib/nativeCamera";

/**
 * The test camera's stream with the background effect while `on`, else the
 * stream itself. The effect runs on a copy of the track, so turning it off
 * leaves the camera running.
 */
export function useEffectStream(stream: MediaStream | null, on: boolean) {
  const [result, setResult] = useState<{ stream: MediaStream; status: EffectStatus } | null>(null);
  useEffect(() => {
    const source = on ? stream?.getVideoTracks()[0]?.clone() : undefined;
    if (!source) {
      setResult(null);
      return;
    }
    const effect = effectTrack(source);
    const report = (status: EffectStatus) => setResult({ stream: effect.stream, status });
    effect.compositor.onStatus = report;
    report(effect.compositor.status);
    return () => effect.stop();
  }, [stream, on]);
  return { stream: result?.stream ?? stream, status: result?.status };
}

/** The native test camera's frames, with the background effect while `on`. */
export function useEffectPull(active: boolean, on: boolean, onError: (message?: string) => void) {
  const [result, setResult] = useState<{ pull: FramePull; status: EffectStatus } | null>(null);
  useEffect(() => {
    if (!active || !on) {
      setResult(null);
      return;
    }
    const loop = new NativeEffectLoop(nativeCamera.frame, { onError });
    const report = (status: EffectStatus) => setResult({ pull: loop.pull, status });
    loop.compositor.onStatus = report;
    report(loop.compositor.status);
    return () => loop.stop();
  }, [active, on, onError]);
  return { pull: result?.pull ?? nativeCamera.frame, status: result?.status };
}
