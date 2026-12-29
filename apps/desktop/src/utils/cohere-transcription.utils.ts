import type { LocalCohereModel } from "./local-transcription.utils";

export const COHERE_LANGUAGE_OPTIONS = [
  { value: "auto", label: "Auto-detect" },
  { value: "en", label: "English" },
  { value: "es", label: "Spanish" },
  { value: "fr", label: "French" },
  { value: "de", label: "German" },
  { value: "it", label: "Italian" },
  { value: "pt", label: "Portuguese" },
  { value: "nl", label: "Dutch" },
  { value: "pl", label: "Polish" },
  { value: "el", label: "Greek" },
  { value: "ar", label: "Arabic" },
  { value: "zh", label: "Chinese" },
  { value: "ja", label: "Japanese" },
  { value: "ko", label: "Korean" },
  { value: "vi", label: "Vietnamese" },
] as const;

export type CohereLanguage = (typeof COHERE_LANGUAGE_OPTIONS)[number]["value"];

export type CohereTranscriptStyle = "clean" | "verbatim";

export const COHERE_MODEL_LABELS: Record<LocalCohereModel, string> = {
  "cohere-nano-q4-k-m": "Cohere Transcribe 2.0 Nano · Q4_K_M",
  "cohere-nano-q5-k-m": "Cohere Transcribe 2.0 Nano · Q5_K_M",
  "cohere-nano-q6-k": "Cohere Transcribe 2.0 Nano · Q6_K",
  "cohere-nano-q8-0": "Cohere Transcribe 2.0 Nano · Q8_0",
  "cohere-nano-bf16": "Cohere Transcribe 2.0 Nano · BF16",
  "cohere-2b-q4-k-m": "Cohere Transcribe 2.0 2B · Q4_K_M",
  "cohere-2b-q5-k-m": "Cohere Transcribe 2.0 2B · Q5_K_M",
  "cohere-2b-q6-k": "Cohere Transcribe 2.0 2B · Q6_K",
  "cohere-2b-q8-0": "Cohere Transcribe 2.0 2B · Q8_0",
  "cohere-2b-bf16": "Cohere Transcribe 2.0 2B · BF16",
};

export const COHERE_WORDS_PER_CUE_OPTIONS = [1, 2, 3, 4, 5, 6, 8, 10] as const;

export const DEFAULT_COHERE_WORDS_PER_CUE = 3;

export const formatCohereModelLabel = (model: LocalCohereModel): string =>
  COHERE_MODEL_LABELS[model];

export const formatCohereLanguageLabel = (language: string): string =>
  COHERE_LANGUAGE_OPTIONS.find((option) => option.value === language)?.label ??
  language;

export type CohereTranscriptWord = {
  text: string;
  startMs: number;
  endMs: number;
};

export type CohereTranscriptCue = {
  startMs: number;
  endMs: number;
  text: string;
};

const CJK_CHARACTER_PATTERN = /[\u3040-\u30ff\u3400-\u9fff]/;

export const groupTranscriptWords = (
  words: readonly CohereTranscriptWord[],
  wordsPerCue: number,
  language: string,
): CohereTranscriptCue[] => {
  const cueSize = Math.max(1, Math.floor(wordsPerCue));
  const cleanedWords = words
    .map((word) => ({
      ...word,
      text: word.text.trim(),
    }))
    .filter((word) => word.text.length > 0);

  if (cleanedWords.length === 0) {
    return [];
  }

  const noSpace =
    language === "zh" ||
    language === "ja" ||
    (language === "auto" &&
      cleanedWords.some((word) => CJK_CHARACTER_PATTERN.test(word.text)));

  const cues: CohereTranscriptCue[] = [];
  for (let index = 0; index < cleanedWords.length; index += cueSize) {
    const chunk = cleanedWords.slice(index, index + cueSize);
    const startMs = Math.max(0, Math.round(chunk[0]?.startMs ?? 0));
    const endMs = Math.max(
      startMs + 1,
      Math.round(chunk[chunk.length - 1]?.endMs ?? startMs),
    );
    cues.push({
      startMs,
      endMs,
      text: chunk.map((word) => word.text).join(noSpace ? "" : " "),
    });
  }

  return cues;
};

const padNumber = (value: number, length: number): string =>
  value.toString().padStart(length, "0");

export const formatSrtTimestamp = (timestampMs: number): string => {
  const totalMs = Math.max(0, Math.round(timestampMs));
  const hours = Math.floor(totalMs / 3_600_000);
  const minutes = Math.floor((totalMs % 3_600_000) / 60_000);
  const seconds = Math.floor((totalMs % 60_000) / 1_000);
  const milliseconds = totalMs % 1_000;

  return `${padNumber(hours, 2)}:${padNumber(minutes, 2)}:${padNumber(seconds, 2)},${padNumber(milliseconds, 3)}`;
};

export const formatDisplayTimestamp = (timestampMs: number): string =>
  formatSrtTimestamp(timestampMs).replace(",", ".");

export const buildSrt = (cues: readonly CohereTranscriptCue[]): string => {
  if (cues.length === 0) {
    return "";
  }

  return `${cues
    .map(
      (cue, index) =>
        `${index + 1}\n${formatSrtTimestamp(cue.startMs)} --> ${formatSrtTimestamp(cue.endMs)}\n${cue.text}`,
    )
    .join("\n\n")}\n`;
};

const escapeMarkdownTableCell = (text: string): string =>
  text.replace(/\|/g, "\\|").replace(/\r?\n/g, " ");

export type BuildMarkdownTranscriptInput = {
  fileName: string;
  text: string;
  language: string;
  transcriptStyle: CohereTranscriptStyle;
  wordsPerCue: number;
  cues: readonly CohereTranscriptCue[];
};

export const buildMarkdownTranscript = ({
  fileName,
  text,
  language,
  transcriptStyle,
  wordsPerCue,
  cues,
}: BuildMarkdownTranscriptInput): string => {
  const title = fileName.trim() || "Transcript";
  const lines = [
    `# ${title}`,
    "",
    `- **Language:** ${formatCohereLanguageLabel(language)}`,
    `- **Transcript mode:** ${transcriptStyle === "clean" ? "Clean" : "Verbatim"}`,
    `- **Words per timestamp:** ${wordsPerCue}`,
    "",
    "## Transcript",
    "",
    text.trim() || "_No speech detected._",
  ];

  if (cues.length > 0) {
    lines.push(
      "",
      "## Timestamped segments",
      "",
      "| Start | End | Text |",
      "| --- | --- | --- |",
      ...cues.map(
        (cue) =>
          `| ${formatDisplayTimestamp(cue.startMs)} | ${formatDisplayTimestamp(cue.endMs)} | ${escapeMarkdownTableCell(cue.text)} |`,
      ),
    );
  }

  return `${lines.join("\n")}\n`;
};

export const buildTranscriptExportFileName = (
  sourceFileName: string | null,
  extension: "srt" | "md",
): string => {
  const base =
    (sourceFileName ?? "")
      .split(/[\\/]/)
      .pop()
      ?.replace(/\.[^.]+$/, "")
      .trim() || "transcript";

  return `${base}.${extension}`;
};

export const formatMediaDuration = (durationMs: number): string => {
  const totalSeconds = Math.max(0, Math.round(durationMs / 1000));
  const hours = Math.floor(totalSeconds / 3600);
  const minutes = Math.floor((totalSeconds % 3600) / 60);
  const seconds = totalSeconds % 60;

  if (hours > 0) {
    return `${hours}:${padNumber(minutes, 2)}:${padNumber(seconds, 2)}`;
  }

  return `${minutes}:${padNumber(seconds, 2)}`;
};

export const formatElapsedDuration = (elapsedMs: number): string => {
  const totalTenths = Math.max(0, Math.floor(elapsedMs / 100));
  const tenths = totalTenths % 10;
  const totalSeconds = Math.floor(totalTenths / 10);
  const hours = Math.floor(totalSeconds / 3600);
  const minutes = Math.floor((totalSeconds % 3600) / 60);
  const seconds = totalSeconds % 60;

  if (hours > 0) {
    return `${hours}:${padNumber(minutes, 2)}:${padNumber(seconds, 2)}.${tenths}`;
  }

  return `${minutes}:${padNumber(seconds, 2)}.${tenths}`;
};

export const calculateRealtimeMultiplier = (
  mediaDurationMs: number,
  elapsedMs: number,
): number | null => {
  if (
    !Number.isFinite(mediaDurationMs) ||
    !Number.isFinite(elapsedMs) ||
    mediaDurationMs <= 0 ||
    elapsedMs <= 0
  ) {
    return null;
  }

  const multiplier = mediaDurationMs / elapsedMs;
  return Number.isFinite(multiplier) ? multiplier : null;
};

export const formatRealtimeMultiplier = (multiplier: number | null): string => {
  if (multiplier === null) {
    return "";
  }
  if (multiplier >= 100) {
    return `${Math.round(multiplier)}×`;
  }
  if (multiplier >= 10) {
    return `${multiplier.toFixed(1)}×`;
  }
  return `${multiplier.toFixed(2)}×`;
};
