import { fetch } from "@tauri-apps/plugin-http";

export type Deferred<T> = {
  promise: Promise<T>;
  resolve: (value: T) => void;
  reject: (reason?: unknown) => void;
};

export const sleep = async (ms: number): Promise<void> =>
  await new Promise((resolve) => setTimeout(resolve, ms));

export const toErrorMessage = (error: unknown): string =>
  error instanceof Error ? error.message : String(error);

export const createDeferred = <T>(): Deferred<T> => {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((resolvePromise, rejectPromise) => {
    resolve = resolvePromise;
    reject = rejectPromise;
  });

  return { promise, resolve, reject };
};

export class SidecarRequestError extends Error {
  status?: number;
  code?: string;

  constructor(message: string, status?: number, code?: string) {
    super(message);
    this.name = "SidecarRequestError";
    this.status = status;
    this.code = code;
  }
}

export const isSidecarRetriableError = (error: unknown): boolean => {
  if (!(error instanceof SidecarRequestError)) {
    return false;
  }

  return error.status === undefined || error.status >= 500;
};

const buildSidecarHttpError = async (
  response: Response,
): Promise<SidecarRequestError> => {
  const status = response.status;
  const fallbackMessage = `Sidecar request failed (${status})`;

  try {
    const payload = (await response.json()) as {
      error?: { code?: string; message?: string };
    };
    return new SidecarRequestError(
      payload.error?.message || fallbackMessage,
      status,
      payload.error?.code,
    );
  } catch {
    const text = await response.text().catch(() => "");
    return new SidecarRequestError(
      text.trim() || fallbackMessage,
      status,
      undefined,
    );
  }
};

export const requestSidecarJson = async <T>(
  baseUrl: string,
  path: string,
  init?: RequestInit,
  options?: {
    timeoutMs?: number;
    retries?: number;
    retryDelayMs?: number;
  },
): Promise<T> => {
  const retries = options?.retries ?? 2;
  const timeoutMs = options?.timeoutMs ?? 120_000;
  const retryDelayMs = options?.retryDelayMs ?? 250;
  let lastError: unknown = null;

  for (let attempt = 1; attempt <= retries; attempt += 1) {
    try {
      const response = await fetchWithTimeout(
        `${baseUrl}${path}`,
        init,
        timeoutMs,
      );
      if (!response.ok) {
        throw await buildSidecarHttpError(response);
      }
      return (await response.json()) as T;
    } catch (error) {
      lastError =
        error instanceof SidecarRequestError
          ? error
          : new SidecarRequestError(toErrorMessage(error));
      if (attempt < retries && isSidecarRetriableError(lastError)) {
        await sleep(retryDelayMs * attempt);
        continue;
      }
      throw lastError;
    }
  }

  throw lastError instanceof Error
    ? lastError
    : new Error(`Request failed for ${path}`);
};

export const isTauriEnvironment = (): boolean => {
  if (typeof window === "undefined") {
    return false;
  }

  const tauriWindow = window as typeof window & Record<string, unknown>;
  return (
    "__TAURI_INTERNALS__" in tauriWindow ||
    "__TAURI__" in tauriWindow ||
    "__TAURI_IPC__" in tauriWindow
  );
};

export const fetchWithTimeout = async (
  url: string,
  init: RequestInit | undefined,
  timeoutMs: number,
): Promise<Response> => {
  let timeoutHandle: ReturnType<typeof setTimeout> | null = null;

  const timeoutPromise = new Promise<never>((_, reject) => {
    timeoutHandle = setTimeout(() => {
      reject(new Error(`Request timed out: ${url}`));
    }, timeoutMs);
  });

  try {
    return await Promise.race([fetch(url, init), timeoutPromise]);
  } finally {
    if (timeoutHandle) {
      clearTimeout(timeoutHandle);
    }
  }
};
