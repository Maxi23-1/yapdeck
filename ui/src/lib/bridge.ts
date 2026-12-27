import type { AppError, Commands, Events } from "./api";

type Arguments<K extends keyof Commands> = Commands[K][0];
type Result<K extends keyof Commands> = Commands[K][1];

export const inApp = "__TAURI_INTERNALS__" in window;

/** Runs a command on the Rust side. Rejects with an {@link AppError}. */
export async function call<K extends keyof Commands>(
  command: K,
  args: Arguments<K> = {} as Arguments<K>,
): Promise<Result<K>> {
  if (inApp) {
    const { invoke } = await import("@tauri-apps/api/core");
    try {
      return await invoke(command, args as Record<string, unknown>);
    } catch (error) {
      throw toAppError(error);
    }
  }
  if (import.meta.env.DEV) {
    const { mock } = await import("./mock");
    return (await mock(command, args)) as Result<K>;
  }
  throw { kind: "other" } satisfies AppError;
}

export async function listen<K extends keyof Events>(
  event: K,
  handle: (payload: Events[K]) => void,
): Promise<() => void> {
  if (inApp) {
    const { listen } = await import("@tauri-apps/api/event");
    return listen<Events[K]>(event, ({ payload }) => handle(payload));
  }
  if (import.meta.env.DEV) {
    const { onMock } = await import("./mock");
    return onMock(event, handle);
  }
  return () => {};
}

function toAppError(error: unknown): AppError {
  if (error && typeof error === "object" && "kind" in error) return error as AppError;
  return { kind: "other", detail: String(error) };
}

export type WindowAction = "minimize" | "toggleMaximize" | "close";

export async function windowAction(action: WindowAction) {
  if (!inApp) return;
  const { getCurrentWindow } = await import("@tauri-apps/api/window");
  await getCurrentWindow()[action]();
}

export async function pickFiles(
  options: { folder?: boolean; many?: boolean; filters?: { name: string; extensions: string[] }[] } = {},
): Promise<string[]> {
  if (!inApp) return [];
  const { open } = await import("@tauri-apps/plugin-dialog");
  const picked = await open({
    directory: options.folder ?? false,
    multiple: options.many ?? false,
    filters: options.filters,
  });
  return picked === null ? [] : Array.isArray(picked) ? picked : [picked];
}

export async function pickSavePath(name: string, extension: string): Promise<string | null> {
  if (!inApp) return null;
  const { save } = await import("@tauri-apps/plugin-dialog");
  return save({ defaultPath: name, filters: [{ name: extension, extensions: [extension] }] });
}

/** Files dragged onto the window. The webview hides their paths, so the shell reports them. */
export type FileDrop = { type: "leave" } | { type: "over"; x: number; y: number } | { type: "drop"; x: number; y: number; paths: string[] };

export async function onFileDrop(handle: (event: FileDrop) => void) {
  if (!inApp) return;
  const { getCurrentWebview } = await import("@tauri-apps/api/webview");
  await getCurrentWebview().onDragDropEvent(({ payload }) => {
    if (payload.type === "leave") return handle({ type: "leave" });
    const [x, y] = [payload.position.x / devicePixelRatio, payload.position.y / devicePixelRatio];
    if (payload.type === "drop") handle({ type: "drop", x, y, paths: payload.paths });
    else handle({ type: "over", x, y });
  });
}
