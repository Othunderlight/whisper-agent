import { appDataDir, join } from "@tauri-apps/api/path";
import { getLogger } from "../utils/log.utils";
import type { ShellChildProcess } from "../utils/tauri-shell.utils";
import { BaseSidecar, type SidecarRuntime } from "./base.sidecar";
import {
  isSidecarRetriableError,
  requestSidecarJson,
  SidecarRequestError,
  sleep,
  toErrorMessage,
} from "./sidecar.utils";

const SIDECAR_HOST = "127.0.0.1";
const SIDECAR_BOUND_PORT_PREFIX = "RUST_BACKGROUND_REMOVER_BOUND_PORT=";
const SIDECAR_REQUEST_TIMEOUT_MS = 60_000;
const SIDECAR_REQUEST_RETRIES = 2;
const SIDECAR_REQUEST_RETRY_DELAY_MS = 250;
const MODEL_DOWNLOAD_TIMEOUT_MS = 45 * 60 * 1_000;
const MODEL_DOWNLOAD_POLL_INTERVAL_MS = 500;
const JOB_POLL_INTERVAL_MS = 400;
const JOB_TIMEOUT_MS = 12 * 60 * 60 * 1_000;
const SIDECAR_IDLE_DISPOSE_MS = 60_000;
const MODEL_SLUG = "ben3";

type SidecarHealthResponse = {
  status: string;
  mode: string;
};

export type BackgroundRemoverModelStatus = {
  model: typeof MODEL_SLUG;
  downloaded: boolean;
  valid: boolean;
  fileBytes: number | null;
  validationError: string | null;
};

export type BackgroundRemoverDownloadStatus =
  | "pending"
  | "running"
  | "completed"
  | "failed"
  | "cancelled";

export type BackgroundRemoverDownloadSnapshot = {
  jobId: string;
  model: typeof MODEL_SLUG;
  status: BackgroundRemoverDownloadStatus;
  stage: string;
  bytesDownloaded: number;
  totalBytes: number | null;
  progress: number | null;
  error: string | null;
};

export type BackgroundRemoverJobKind = "image" | "video";

export type BackgroundRemoverJobStatus =
  | "pending"
  | "running"
  | "completed"
  | "failed"
  | "cancelled";

export type BackgroundRemoverJobSnapshot = {
  jobId: string;
  kind: BackgroundRemoverJobKind;
  status: BackgroundRemoverJobStatus;
  stage: string;
  progress: number | null;
  frame: number | null;
  totalFrames: number | null;
  outputPath: string | null;
  error: string | null;
};

export type BackgroundRemoverJobInput = {
  kind: BackgroundRemoverJobKind;
  inputPath: string;
  outputPath: string;
  backgroundColor?: string;
};

const isTerminalDownloadStatus = (
  status: BackgroundRemoverDownloadStatus,
): boolean =>
  status === "completed" || status === "failed" || status === "cancelled";

const isTerminalJobStatus = (status: BackgroundRemoverJobStatus): boolean =>
  status === "completed" || status === "failed" || status === "cancelled";

export class BackgroundRemoverSidecar extends BaseSidecar {
  private modelsDirPromise: Promise<string> | null = null;

  constructor() {
    super({
      binaryName: "binaries/rust-background-remover",
      host: SIDECAR_HOST,
      startupTimeoutMs: 20_000,
      healthTimeoutMs: 2_000,
      healthPollIntervalMs: 150,
      logPrefix: "background-remover-sidecar",
      idleDisposeMs: SIDECAR_IDLE_DISPOSE_MS,
    });
  }

  protected async buildSpawnEnv(): Promise<Record<string, string>> {
    const modelsDir = await this.resolveModelsDir();
    return {
      RUST_BACKGROUND_REMOVER_HOST: SIDECAR_HOST,
      RUST_BACKGROUND_REMOVER_PORT: "0",
      RUST_BACKGROUND_REMOVER_MODELS_DIR: modelsDir,
    };
  }

  protected parsePortFromLine(line: string): number | null {
    if (!line.startsWith(SIDECAR_BOUND_PORT_PREFIX)) {
      return null;
    }

    const portValue = line.slice(SIDECAR_BOUND_PORT_PREFIX.length).trim();
    const port = Number.parseInt(portValue, 10);
    if (!Number.isInteger(port) || port <= 0 || port > 65_535) {
      return null;
    }
    return port;
  }

  protected handleStdoutLine(line: string, _child: ShellChildProcess): void {
    getLogger().verbose(`[${this.config.logPrefix}] stdout: ${line}`);
  }

  protected onStarted(_runtime: SidecarRuntime): void {}

  protected onStopped(): void {}

  protected onError(_message: string): void {}

  protected async checkHealthResponse(response: Response): Promise<boolean> {
    const payload = (await response.json()) as SidecarHealthResponse;
    return payload.status === "ok" && payload.mode === "gpu";
  }

  async getModelStatus(): Promise<BackgroundRemoverModelStatus> {
    return await this.requestJson<BackgroundRemoverModelStatus>(
      `/v1/models/${MODEL_SLUG}/status`,
    );
  }

  async downloadModel(
    onProgress?: (snapshot: BackgroundRemoverDownloadSnapshot) => void,
  ): Promise<{
    status: BackgroundRemoverModelStatus;
    cancelled: boolean;
  }> {
    const job = await this.requestJson<BackgroundRemoverDownloadSnapshot>(
      `/v1/models/${MODEL_SLUG}/download`,
      { method: "POST" },
      { retries: 1 },
    );
    onProgress?.(job);
    const deadline = Date.now() + MODEL_DOWNLOAD_TIMEOUT_MS;
    let snapshot = job;

    while (!isTerminalDownloadStatus(snapshot.status)) {
      if (Date.now() >= deadline) {
        throw new Error("Model download timed out");
      }

      await sleep(MODEL_DOWNLOAD_POLL_INTERVAL_MS);
      snapshot = await this.requestJson<BackgroundRemoverDownloadSnapshot>(
        `/v1/models/${MODEL_SLUG}/download/${job.jobId}`,
        undefined,
        { retries: 1 },
      );
      onProgress?.(snapshot);
    }

    if (snapshot.status === "completed") {
      return { status: await this.getModelStatus(), cancelled: false };
    }
    if (snapshot.status === "cancelled") {
      return { status: await this.getModelStatus(), cancelled: true };
    }
    throw new Error(snapshot.error || "Model download failed");
  }

  async cancelDownload(
    jobId: string,
  ): Promise<BackgroundRemoverDownloadSnapshot> {
    return await this.requestJson<BackgroundRemoverDownloadSnapshot>(
      `/v1/models/${MODEL_SLUG}/download/${jobId}/cancel`,
      { method: "POST" },
    );
  }

  async deleteModel(): Promise<BackgroundRemoverModelStatus> {
    return await this.requestJson<BackgroundRemoverModelStatus>(
      `/v1/models/${MODEL_SLUG}`,
      { method: "DELETE" },
    );
  }

  async createJob(
    input: BackgroundRemoverJobInput,
    onProgress?: (snapshot: BackgroundRemoverJobSnapshot) => void,
  ): Promise<BackgroundRemoverJobSnapshot> {
    let snapshot = await this.requestJson<BackgroundRemoverJobSnapshot>(
      "/v1/jobs",
      {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(input),
      },
      { retries: 1 },
    );
    onProgress?.(snapshot);

    const deadline = Date.now() + JOB_TIMEOUT_MS;
    while (!isTerminalJobStatus(snapshot.status) && Date.now() < deadline) {
      await sleep(JOB_POLL_INTERVAL_MS);
      snapshot = await this.getJob(snapshot.jobId);
      onProgress?.(snapshot);
    }

    if (!isTerminalJobStatus(snapshot.status)) {
      throw new Error("Background removal timed out");
    }
    return snapshot;
  }

  async getJob(jobId: string): Promise<BackgroundRemoverJobSnapshot> {
    return await this.requestJson<BackgroundRemoverJobSnapshot>(
      `/v1/jobs/${jobId}`,
      undefined,
      { retries: 1 },
    );
  }

  async cancelJob(jobId: string): Promise<BackgroundRemoverJobSnapshot> {
    return await this.requestJson<BackgroundRemoverJobSnapshot>(
      `/v1/jobs/${jobId}/cancel`,
      { method: "POST" },
    );
  }

  private async requestJson<T>(
    path: string,
    init?: RequestInit,
    options?: {
      timeoutMs?: number;
      retries?: number;
    },
  ): Promise<T> {
    const retries = options?.retries ?? SIDECAR_REQUEST_RETRIES;
    const timeoutMs = options?.timeoutMs ?? SIDECAR_REQUEST_TIMEOUT_MS;
    let lastError: unknown = null;

    for (let attempt = 1; attempt <= retries; attempt += 1) {
      const runtime = await this.ensureStarted();
      try {
        const result = await requestSidecarJson<T>(
          runtime.baseUrl,
          path,
          init,
          {
            timeoutMs,
            retries: 1,
            retryDelayMs: SIDECAR_REQUEST_RETRY_DELAY_MS,
          },
        );
        this.markActivity();
        return result;
      } catch (error) {
        lastError = error;
        const isTransport =
          error instanceof SidecarRequestError && error.status === undefined;
        if (isTransport) {
          await this.resetRuntime();
        }

        getLogger().warning(
          `[${this.config.logPrefix}] request failed for ${path} (attempt ${attempt}/${retries}, transport=${isTransport}): ${toErrorMessage(error)}`,
        );

        if (attempt < retries && isSidecarRetriableError(error)) {
          await sleep(SIDECAR_REQUEST_RETRY_DELAY_MS * attempt);
          continue;
        }
        throw error;
      }
    }

    throw lastError instanceof Error
      ? lastError
      : new Error(`Request failed for background remover sidecar at ${path}`);
  }

  private async resolveModelsDir(): Promise<string> {
    if (!this.modelsDirPromise) {
      this.modelsDirPromise = appDataDir().then(
        async (baseDir) => await join(baseDir, "background-remover-models"),
      );
    }
    return await this.modelsDirPromise;
  }
}

let backgroundRemoverSidecar: BackgroundRemoverSidecar | null = null;

export const getBackgroundRemoverSidecar = (): BackgroundRemoverSidecar => {
  backgroundRemoverSidecar ??= new BackgroundRemoverSidecar();
  return backgroundRemoverSidecar;
};
