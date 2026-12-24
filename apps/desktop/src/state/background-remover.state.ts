import type {
  BackgroundRemoverDownloadSnapshot,
  BackgroundRemoverJobKind,
  BackgroundRemoverJobSnapshot,
  BackgroundRemoverModelStatus,
} from "../sidecars";

export const DEFAULT_VIDEO_BACKGROUND_COLOR = "#00B140";
export const DEFAULT_IMAGE_BACKGROUND_COLOR = "#00B140";

export type BackgroundRemoverState = {
  modelStatus: BackgroundRemoverModelStatus | null;
  modelStatusLoading: boolean;
  modelStatusLoaded: boolean;
  modelDownloading: boolean;
  download: BackgroundRemoverDownloadSnapshot | null;
  downloadCancelling: boolean;
  deletingModel: boolean;
  kind: BackgroundRemoverJobKind;
  inputPath: string | null;
  inputPicking: boolean;
  imageTransparent: boolean;
  imageColor: string;
  videoColor: string;
  job: BackgroundRemoverJobSnapshot | null;
  jobRunning: boolean;
  jobCancelling: boolean;
  savingOutput: boolean;
  outputPath: string | null;
  error: string | null;
};

export const INITIAL_BACKGROUND_REMOVER_STATE: BackgroundRemoverState = {
  modelStatus: null,
  modelStatusLoading: false,
  modelStatusLoaded: false,
  modelDownloading: false,
  download: null,
  downloadCancelling: false,
  deletingModel: false,
  kind: "image",
  inputPath: null,
  inputPicking: false,
  imageTransparent: true,
  imageColor: DEFAULT_IMAGE_BACKGROUND_COLOR,
  videoColor: DEFAULT_VIDEO_BACKGROUND_COLOR,
  job: null,
  jobRunning: false,
  jobCancelling: false,
  savingOutput: false,
  outputPath: null,
  error: null,
};

export const isBackgroundRemoverJobActive = (
  job: BackgroundRemoverJobSnapshot | null,
): boolean => job?.status === "pending" || job?.status === "running";
