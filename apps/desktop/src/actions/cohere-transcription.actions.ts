import { invoke } from "@tauri-apps/api/core";
import { getLocalTranscriptionSidecarManager } from "../sidecars";
import type { LocalSidecarModelStatus } from "../sidecars";
import { toErrorMessage } from "../sidecars/sidecar.utils";
import {
  type CohereLanguage,
  type CohereTranscriptStyle,
  buildMarkdownTranscript,
  buildSrt,
  buildTranscriptExportFileName,
  groupTranscriptWords,
} from "../utils/cohere-transcription.utils";
import type { CohereMediaFile } from "../state/cohere-transcription.state";
import {
  getTranscriptionSidecarDeviceId,
  isCohereModel,
  isGpuPreferredTranscriptionDevice,
  LOCAL_COHERE_MODELS,
  type LocalCohereModel,
} from "../utils/local-transcription.utils";
import { getAppState, produceAppState } from "../store";
import { showErrorSnackbar, showSnackbar } from "./app.actions";

const SAVE_TEXT_FILE_COMMAND = "save_text_file";
const PICK_MEDIA_FILE_COMMAND = "pick_media_file";
const PROBE_MEDIA_FILE_COMMAND = "probe_media_file";
const EXTRACT_MEDIA_AUDIO_COMMAND = "extract_media_audio";

const isModelSelectable = (
  status: LocalSidecarModelStatus | undefined,
): boolean => Boolean(status?.downloaded && status?.valid);

export const refreshCohereModels = async ({
  showErrors = false,
}: {
  showErrors?: boolean;
} = {}): Promise<void> => {
  produceAppState((draft) => {
    draft.cohereTranscription.modelStatusesLoading = true;
  });

  try {
    const state = getAppState();
    const preferGpu = isGpuPreferredTranscriptionDevice(
      state.settings.aiTranscription.device,
    );
    const sidecarManager = getLocalTranscriptionSidecarManager();
    const statuses = await sidecarManager.listModelStatuses({
      preferGpu,
      validate: true,
      models: [...LOCAL_COHERE_MODELS],
    });
    const modelStatuses: Partial<
      Record<LocalCohereModel, LocalSidecarModelStatus>
    > = {};
    for (const model of LOCAL_COHERE_MODELS) {
      const status = statuses[model];
      if (status) {
        modelStatuses[model] = status;
      }
    }

    produceAppState((draft) => {
      const previousSelection = draft.cohereTranscription.selectedModel;
      const settingsModel = draft.settings.aiTranscription.modelSize;
      const selectable = LOCAL_COHERE_MODELS.filter((model) =>
        isModelSelectable(modelStatuses[model]),
      );
      const selectedModel =
        previousSelection && selectable.includes(previousSelection)
          ? previousSelection
          : isCohereModel(settingsModel) && selectable.includes(settingsModel)
            ? settingsModel
            : (selectable[0] ?? null);

      draft.cohereTranscription.modelStatuses = modelStatuses;
      draft.cohereTranscription.modelStatusesLoaded = true;
      draft.cohereTranscription.selectedModel = selectedModel;
      draft.cohereTranscription.error = null;
    });
  } catch (error) {
    const message = toErrorMessage(error);
    produceAppState((draft) => {
      draft.cohereTranscription.modelStatusesLoaded = true;
      draft.cohereTranscription.error = message;
    });
    if (showErrors) {
      showErrorSnackbar(`Unable to check Cohere models: ${message}`);
    }
  } finally {
    produceAppState((draft) => {
      draft.cohereTranscription.modelStatusesLoading = false;
    });
  }
};

export const setCohereModel = (model: LocalCohereModel): void => {
  produceAppState((draft) => {
    draft.cohereTranscription.selectedModel = model;
    draft.cohereTranscription.error = null;
  });
};

export const setCohereLanguage = (language: CohereLanguage): void => {
  produceAppState((draft) => {
    draft.cohereTranscription.language = language;
  });
};

export const setCohereTranscriptStyle = (
  transcriptStyle: CohereTranscriptStyle,
): void => {
  produceAppState((draft) => {
    draft.cohereTranscription.transcriptStyle = transcriptStyle;
  });
};

export const setCohereWordsPerCue = (wordsPerCue: number): void => {
  produceAppState((draft) => {
    draft.cohereTranscription.wordsPerCue = wordsPerCue;
  });
};

export const selectCohereMediaFile = async (
  path: string | null,
): Promise<void> => {
  const current = getAppState().cohereTranscription;
  if (current.transcribing || current.mediaLoading) {
    return;
  }

  if (!path) {
    produceAppState((draft) => {
      draft.cohereTranscription.selectedMedia = null;
      draft.cohereTranscription.result = null;
      draft.cohereTranscription.error = null;
    });
    return;
  }

  produceAppState((draft) => {
    draft.cohereTranscription.mediaLoading = true;
    draft.cohereTranscription.result = null;
    draft.cohereTranscription.error = null;
  });

  try {
    const media = await invoke<CohereMediaFile>(PROBE_MEDIA_FILE_COMMAND, {
      path,
    });
    produceAppState((draft) => {
      draft.cohereTranscription.selectedMedia = media;
    });
  } catch (error) {
    const message = toErrorMessage(error);
    produceAppState((draft) => {
      draft.cohereTranscription.selectedMedia = null;
      draft.cohereTranscription.error = message;
    });
    showErrorSnackbar(`Unable to load media file: ${message}`);
  } finally {
    produceAppState((draft) => {
      draft.cohereTranscription.mediaLoading = false;
    });
  }
};

export const pickCohereMediaFile = async (): Promise<void> => {
  if (
    getAppState().cohereTranscription.mediaLoading ||
    getAppState().cohereTranscription.transcribing
  ) {
    return;
  }

  try {
    const path = await invoke<string | null>(PICK_MEDIA_FILE_COMMAND);
    if (path) {
      await selectCohereMediaFile(path);
    }
  } catch (error) {
    showErrorSnackbar(`Unable to choose media file: ${toErrorMessage(error)}`);
  }
};

export const transcribeCohereMedia = async (): Promise<void> => {
  const state = getAppState();
  const cohereState = state.cohereTranscription;
  if (cohereState.transcribing) {
    return;
  }

  const model = cohereState.selectedModel;
  if (!model) {
    showErrorSnackbar("Select a downloaded Cohere model before transcribing.");
    return;
  }

  const media = cohereState.selectedMedia;
  if (!media) {
    showErrorSnackbar("Choose an audio or video file before transcribing.");
    return;
  }

  const { device } = state.settings.aiTranscription;
  const preferGpu = isGpuPreferredTranscriptionDevice(device);
  const deviceId = getTranscriptionSidecarDeviceId(device);
  const { language, transcriptStyle } = cohereState;
  const startedAtMs = Date.now();

  produceAppState((draft) => {
    draft.cohereTranscription.transcribing = true;
    draft.cohereTranscription.transcribeStartedAtMs = startedAtMs;
    draft.cohereTranscription.result = null;
    draft.cohereTranscription.error = null;
  });

  try {
    const audioBuffer = await invoke<ArrayBuffer>(EXTRACT_MEDIA_AUDIO_COMMAND, {
      path: media.path,
    });
    if (!(audioBuffer instanceof ArrayBuffer) || audioBuffer.byteLength === 0) {
      throw new Error("The selected file did not produce any audio samples.");
    }
    if (audioBuffer.byteLength % 4 !== 0) {
      throw new Error("Decoded audio data has an unexpected length.");
    }

    const output = await getLocalTranscriptionSidecarManager().transcribe({
      model,
      preferGpu,
      deviceId,
      samples: new Float32Array(audioBuffer),
      sampleRate: 16_000,
      language: language === "auto" ? undefined : language,
      transcriptStyle,
      wordTimestamps: true,
    });

    const elapsedMs = Math.max(1, Date.now() - startedAtMs);
    produceAppState((draft) => {
      draft.cohereTranscription.result = {
        fileName: media.fileName,
        text: output.text,
        words: output.words ?? [],
        model,
        inferenceDevice: output.inferenceDevice,
        mediaDurationMs: media.durationMs,
        elapsedMs,
        language,
        transcriptStyle,
      };
    });
  } catch (error) {
    const message = toErrorMessage(error);
    produceAppState((draft) => {
      draft.cohereTranscription.error = message;
    });
    showErrorSnackbar(`Unable to transcribe file: ${message}`);
  } finally {
    produceAppState((draft) => {
      draft.cohereTranscription.transcribing = false;
      draft.cohereTranscription.transcribeStartedAtMs = null;
    });
  }
};

export const exportCohereTranscript = async (
  format: "srt" | "md",
): Promise<void> => {
  const state = getAppState();
  const cohereState = state.cohereTranscription;
  const result = cohereState.result;
  if (!result || cohereState.exporting) {
    return;
  }

  const cues = groupTranscriptWords(
    result.words,
    cohereState.wordsPerCue,
    result.language,
  );
  if (format === "srt" && cues.length === 0) {
    showErrorSnackbar("No word timestamps are available to export as SRT.");
    return;
  }

  const contents =
    format === "srt"
      ? buildSrt(cues)
      : buildMarkdownTranscript({
          fileName: result.fileName,
          text: result.text,
          language: result.language,
          transcriptStyle: result.transcriptStyle,
          wordsPerCue: cohereState.wordsPerCue,
          cues,
        });
  const suggestedName = buildTranscriptExportFileName(result.fileName, format);

  produceAppState((draft) => {
    draft.cohereTranscription.exporting = format;
  });

  try {
    const savedPath = await invoke<string | null>(SAVE_TEXT_FILE_COMMAND, {
      suggestedName,
      contents,
    });
    if (savedPath) {
      showSnackbar(`Saved to ${savedPath}`, { mode: "success" });
    }
  } catch (error) {
    showErrorSnackbar(`Unable to export transcript: ${toErrorMessage(error)}`);
  } finally {
    produceAppState((draft) => {
      draft.cohereTranscription.exporting = null;
    });
  }
};

export const clearCohereTranscriptionError = (): void => {
  produceAppState((draft) => {
    draft.cohereTranscription.error = null;
  });
};
