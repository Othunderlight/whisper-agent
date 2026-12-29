import type { LocalSidecarModelStatus } from "../sidecars";
import type {
  CohereLanguage,
  CohereTranscriptStyle,
  CohereTranscriptWord,
} from "../utils/cohere-transcription.utils";
import { DEFAULT_COHERE_WORDS_PER_CUE } from "../utils/cohere-transcription.utils";
import type { LocalCohereModel } from "../utils/local-transcription.utils";

export type CohereMediaFile = {
  path: string;
  fileName: string;
  sizeBytes: number;
  durationMs: number;
};

export type CohereTranscriptionResult = {
  fileName: string;
  text: string;
  words: CohereTranscriptWord[];
  model: LocalCohereModel;
  inferenceDevice: string;
  mediaDurationMs: number;
  elapsedMs: number;
  language: CohereLanguage;
  transcriptStyle: CohereTranscriptStyle;
};

export type CohereTranscriptionState = {
  modelStatuses: Partial<Record<LocalCohereModel, LocalSidecarModelStatus>>;
  modelStatusesLoading: boolean;
  modelStatusesLoaded: boolean;
  selectedModel: LocalCohereModel | null;
  selectedMedia: CohereMediaFile | null;
  mediaLoading: boolean;
  language: CohereLanguage;
  transcriptStyle: CohereTranscriptStyle;
  wordsPerCue: number;
  transcribing: boolean;
  transcribeStartedAtMs: number | null;
  exporting: "srt" | "md" | null;
  result: CohereTranscriptionResult | null;
  error: string | null;
};

export const INITIAL_COHERE_TRANSCRIPTION_STATE: CohereTranscriptionState = {
  modelStatuses: {},
  modelStatusesLoading: false,
  modelStatusesLoaded: false,
  selectedModel: null,
  selectedMedia: null,
  mediaLoading: false,
  language: "auto",
  transcriptStyle: "clean",
  wordsPerCue: DEFAULT_COHERE_WORDS_PER_CUE,
  transcribing: false,
  transcribeStartedAtMs: null,
  exporting: null,
  result: null,
  error: null,
};
