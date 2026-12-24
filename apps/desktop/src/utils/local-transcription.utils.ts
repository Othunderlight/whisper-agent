import { CPU_DEVICE_VALUE } from "../types/ai.types";

export type LocalWhisperModel =
  | "tiny"
  | "base"
  | "small"
  | "medium"
  | "large"
  | "turbo"
  | "hindi2hinglish";

export type LocalTinyAsrModel =
  | "tinyasr-en-ru-uk"
  | "tinyasr-en-es-it-pt"
  | "tinyasr-uz"
  | "tinyasr-en-fa"
  | "tinyasr-en-km"
  | "tinyasr-ar"
  | "tinyasr-id-ms"
  | "tinyasr-fr-de"
  | "tinyasr-zh"
  | "tinyasr-tr-az"
  | "tinyasr-hi-mr-ur";

export type LocalTranscriptionModel = LocalWhisperModel | LocalTinyAsrModel;

export const LOCAL_WHISPER_MODELS: LocalWhisperModel[] = [
  "tiny",
  "base",
  "small",
  "medium",
  "turbo",
  "large",
  "hindi2hinglish",
];

export const LOCAL_TINYASR_MODELS: LocalTinyAsrModel[] = [
  "tinyasr-en-ru-uk",
  "tinyasr-en-es-it-pt",
  "tinyasr-uz",
  "tinyasr-en-fa",
  "tinyasr-en-km",
  "tinyasr-ar",
  "tinyasr-id-ms",
  "tinyasr-fr-de",
  "tinyasr-zh",
  "tinyasr-tr-az",
  "tinyasr-hi-mr-ur",
];

export const LOCAL_TRANSCRIPTION_MODELS: LocalTranscriptionModel[] = [
  ...LOCAL_WHISPER_MODELS,
  ...LOCAL_TINYASR_MODELS,
];

export const DEFAULT_LOCAL_WHISPER_MODEL: LocalTranscriptionModel = "tiny";

export const isTinyAsrModel = (
  model: LocalTranscriptionModel,
): model is LocalTinyAsrModel => model.startsWith("tinyasr-");

export const normalizeLocalWhisperModel = (
  value: string | null | undefined,
): LocalTranscriptionModel => {
  const normalized = value?.trim().toLowerCase();

  if (normalized === "tiny" || normalized === "tiny.en") {
    return "tiny";
  }

  if (normalized === "base" || normalized === "base.en") {
    return "base";
  }

  if (normalized === "small" || normalized === "small.en") {
    return "small";
  }

  if (normalized === "medium" || normalized === "medium.en") {
    return "medium";
  }

  if (normalized === "large" || normalized === "large-v3") {
    return "large";
  }

  if (
    normalized === "turbo" ||
    normalized === "large-turbo" ||
    normalized === "large_v3_turbo" ||
    normalized === "large-v3-turbo"
  ) {
    return "turbo";
  }

  if (
    normalized === "hindi2hinglish" ||
    normalized === "hindi-hinglish" ||
    normalized === "hindi2hinglish-apex" ||
    normalized === "whisper-hindi2hinglish-apex"
  ) {
    return "hindi2hinglish";
  }

  if (
    normalized &&
    (LOCAL_TINYASR_MODELS as string[]).includes(normalized)
  ) {
    return normalized as LocalTinyAsrModel;
  }

  return DEFAULT_LOCAL_WHISPER_MODEL;
};

export const isGpuPreferredTranscriptionDevice = (
  device: string | null | undefined,
): boolean => {
  const normalized = device?.trim().toLowerCase();
  if (!normalized) {
    return false;
  }

  return (
    normalized === "gpu" ||
    normalized.startsWith("gpu:") ||
    normalized.startsWith("gpu-")
  );
};

export const supportsGpuTranscriptionDevice = (): boolean => true;

export const normalizeTranscriptionDevice = (
  device: string | null | undefined,
): string => {
  const normalized = device?.trim().toLowerCase();
  if (!normalized) {
    return CPU_DEVICE_VALUE;
  }

  const normalizedLegacyGpu = normalized.replace(/^gpu-(\d+)$/, "gpu:$1");
  const normalizedLegacyCpu = normalizedLegacyGpu.replace(
    /^cpu-(\d+)$/,
    "cpu:$1",
  );

  if (
    normalizedLegacyCpu === CPU_DEVICE_VALUE ||
    normalizedLegacyCpu.startsWith("cpu:")
  ) {
    return normalizedLegacyCpu;
  }

  if (normalizedLegacyCpu === "gpu" || normalizedLegacyCpu.startsWith("gpu:")) {
    return normalizedLegacyCpu;
  }

  return CPU_DEVICE_VALUE;
};

export const getTranscriptionSidecarDeviceId = (
  device: string | null | undefined,
): string | undefined => {
  const normalized = normalizeTranscriptionDevice(device);
  return normalized.includes(":") ? normalized : undefined;
};
