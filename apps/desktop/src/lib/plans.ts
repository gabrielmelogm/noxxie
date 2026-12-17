import type { PlanLimits, Plans, User } from "@noxxie/shared";

/** The most space a plan may give (100 GB), as the API checks it. */
export const MAX_STORAGE_BYTES = 100 * 1024 ** 3;
/** People in a room: the calls are a P2P mesh, so it stays small. */
export const ROOM_CAPACITY_RANGE = [2, 25] as const;
export const SCREEN_HEIGHTS = [360, 720, 1080] as const satisfies readonly PlanLimits["screenMaxHeight"][];
export const SCREEN_FPS = [30, 60] as const satisfies readonly PlanLimits["screenMaxFps"][];

export type LimitField = keyof PlanLimits;
/** What is wrong with a field, as a key of the `plans` messages. */
export type LimitError = "invalidScreenHeight" | "invalidScreenFps" | "invalidStorage" | "invalidRoomCapacity" | "invalidRoomScreens";

/** The user's plan in effect is Pro (absent from older servers: free). */
export function isPro(user: User) {
  return user.plan === "pro";
}

/** Same rules as the API (`PUT /admin/config/plans`), so mistakes show before saving. */
export function limitErrors(limits: PlanLimits): Partial<Record<LimitField, LimitError>> {
  const errors: Partial<Record<LimitField, LimitError>> = {};
  if (!(SCREEN_HEIGHTS as readonly number[]).includes(limits.screenMaxHeight)) errors.screenMaxHeight = "invalidScreenHeight";
  if (!(SCREEN_FPS as readonly number[]).includes(limits.screenMaxFps)) errors.screenMaxFps = "invalidScreenFps";
  if (!Number.isSafeInteger(limits.storageBytes) || limits.storageBytes <= 0 || limits.storageBytes > MAX_STORAGE_BYTES) {
    errors.storageBytes = "invalidStorage";
  }
  const [min, max] = ROOM_CAPACITY_RANGE;
  const capacity = Number.isInteger(limits.roomCapacity) && limits.roomCapacity >= min && limits.roomCapacity <= max;
  if (!capacity) errors.roomCapacity = "invalidRoomCapacity";
  if (!Number.isInteger(limits.roomScreens) || limits.roomScreens < 1 || (capacity && limits.roomScreens > limits.roomCapacity)) {
    errors.roomScreens = "invalidRoomScreens";
  }
  return errors;
}

export function plansErrors(plans: Plans) {
  return { free: limitErrors(plans.free), pro: limitErrors(plans.pro) };
}

export function plansValid(plans: Plans) {
  const errors = plansErrors(plans);
  return !Object.keys(errors.free).length && !Object.keys(errors.pro).length;
}
