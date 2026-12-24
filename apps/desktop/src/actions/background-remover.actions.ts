import { invoke } from "@tauri-apps/api/core";
import { openPath, revealItemInDir } from "@tauri-apps/plugin-opener";
import {
  getBackgroundRemoverSidecar,
  type BackgroundRemoverJobKind,
  type BackgroundRemoverJobSnapshot,
} from "../sidecars";
import { toErrorMessage } from "../sidecars/sidecar.utils";
import {
  DEFAULT_IMAGE_BACKGROUND_COLOR,
  DEFAULT_VIDEO_BACKGROUND_COLOR,
  isBackgroundRemoverJobActive,
  type BackgroundRemoverState,
} from "../state/background-remover.state";
import { getAppState, produceAppState } from "../store";
import { showErrorSnackbar, showSnackbar } from "./app.actions";

const PICK_IMAGE_COMMAND = "background_remover_pick_image";
const PICK_VIDEO_COMMAND = "background_remover_pick_video";
const CREATE_OUTPUT_COMMAND = "background_remover_create_output";
const CLEAR_OUTPUTS_COMMAND = "background_remover_clear_outputs";
const SAVE_OUTPUT_COMMAND = "background_remover_save_output";

const getBackgroundRemoverState = (): BackgroundRemoverState =>
  getAppState().backgroundRemover;

const formatHexColor = (value: string, fallback: string): string => {
  const trimmed = value.trim();
  return /^#[0-9a-fA-F]{6}$/.test(trimmed) ? trimmed.toUpperCase() : fallback;
};

export const refreshBackgroundRemoverState = async ({
  showErrors = false,
}: {
  showErrors?: boolean;
} = {}): Promise<void> => {
  produceAppState((draft) => {
    draft.backgroundRemover.modelStatusLoading = true;
  });

  try {
    const status = await getBackgroundRemoverSidecar().getModelStatus();
    produceAppState((draft) => {
      draft.backgroundRemover.modelStatus = status;
      draft.backgroundRemover.modelStatusLoaded = true;
      draft.backgroundRemover.error = null;
    });
  } catch (error) {
    const message = toErrorMessage(error);
    produceAppState((draft) => {
      draft.backgroundRemover.modelStatus = null;
      draft.backgroundRemover.modelStatusLoaded = true;
      draft.backgroundRemover.error = message;
    });
    if (showErrors) {
      showErrorSnackbar(`Unable to check background remover model: ${message}`);
    }
  } finally {
    produceAppState((draft) => {
      draft.backgroundRemover.modelStatusLoading = false;
    });
  }
};

export const downloadBackgroundRemoverModel = async (): Promise<void> => {
  if (getBackgroundRemoverState().modelDownloading) {
    return;
  }

  produceAppState((draft) => {
    draft.backgroundRemover.modelDownloading = true;
    draft.backgroundRemover.download = null;
    draft.backgroundRemover.error = null;
  });

  try {
    const result = await getBackgroundRemoverSidecar().downloadModel(
      (snapshot) => {
        produceAppState((draft) => {
          draft.backgroundRemover.download = snapshot;
        });
      },
    );

    produceAppState((draft) => {
      draft.backgroundRemover.modelStatus = result.status;
      draft.backgroundRemover.modelStatusLoaded = true;
    });

    if (result.cancelled) {
      showSnackbar("Background remover model download cancelled.");
      return;
    }

    if (!result.status.downloaded || !result.status.valid) {
      throw new Error(
        result.status.validationError ||
          "Downloaded BEN3 FP16 model failed validation.",
      );
    }

    showSnackbar("BEN3 FP16 model downloaded.", { mode: "success" });
  } catch (error) {
    const message = toErrorMessage(error);
    produceAppState((draft) => {
      draft.backgroundRemover.error = message;
    });
    showErrorSnackbar(`Unable to download the BEN3 FP16 model: ${message}`);
  } finally {
    produceAppState((draft) => {
      draft.backgroundRemover.modelDownloading = false;
      draft.backgroundRemover.downloadCancelling = false;
    });
  }
};

export const cancelBackgroundRemoverModelDownload = async (): Promise<void> => {
  const snapshot = getBackgroundRemoverState().download;
  if (!snapshot) {
    return;
  }

  produceAppState((draft) => {
    draft.backgroundRemover.downloadCancelling = true;
  });

  try {
    const updated = await getBackgroundRemoverSidecar().cancelDownload(
      snapshot.jobId,
    );
    produceAppState((draft) => {
      draft.backgroundRemover.download = updated;
    });
  } catch (error) {
    showErrorSnackbar(
      `Unable to cancel model download: ${toErrorMessage(error)}`,
    );
  } finally {
    produceAppState((draft) => {
      draft.backgroundRemover.downloadCancelling = false;
    });
  }
};

export const deleteBackgroundRemoverModel = async (): Promise<void> => {
  if (getBackgroundRemoverState().deletingModel) {
    return;
  }

  produceAppState((draft) => {
    draft.backgroundRemover.deletingModel = true;
  });

  try {
    const status = await getBackgroundRemoverSidecar().deleteModel();
    produceAppState((draft) => {
      draft.backgroundRemover.modelStatus = status;
      draft.backgroundRemover.modelStatusLoaded = true;
      draft.backgroundRemover.error = null;
    });
    showSnackbar("BEN3 FP16 model deleted.", { mode: "success" });
  } catch (error) {
    const message = toErrorMessage(error);
    produceAppState((draft) => {
      draft.backgroundRemover.error = message;
    });
    showErrorSnackbar(`Unable to delete the BEN3 FP16 model: ${message}`);
  } finally {
    produceAppState((draft) => {
      draft.backgroundRemover.deletingModel = false;
    });
  }
};

export const pickBackgroundRemoverInput = async (
  kind?: BackgroundRemoverJobKind,
): Promise<void> => {
  const targetKind = kind ?? getBackgroundRemoverState().kind;
  if (getBackgroundRemoverState().inputPicking) {
    return;
  }

  produceAppState((draft) => {
    draft.backgroundRemover.inputPicking = true;
  });

  try {
    const command =
      targetKind === "image" ? PICK_IMAGE_COMMAND : PICK_VIDEO_COMMAND;
    const path = await invoke<string | null>(command);
    if (!path) {
      return;
    }

    produceAppState((draft) => {
      draft.backgroundRemover.kind = targetKind;
      draft.backgroundRemover.inputPath = path;
      draft.backgroundRemover.job = null;
      draft.backgroundRemover.outputPath = null;
      draft.backgroundRemover.error = null;
    });
    await invoke(CLEAR_OUTPUTS_COMMAND).catch(() => undefined);
  } catch (error) {
    const message = toErrorMessage(error);
    produceAppState((draft) => {
      draft.backgroundRemover.error = message;
    });
    showErrorSnackbar(`Unable to choose input file: ${message}`);
  } finally {
    produceAppState((draft) => {
      draft.backgroundRemover.inputPicking = false;
    });
  }
};

export const setBackgroundRemoverKind = async (
  kind: BackgroundRemoverJobKind,
): Promise<void> => {
  const current = getBackgroundRemoverState();
  if (current.kind === kind) {
    return;
  }

  produceAppState((draft) => {
    draft.backgroundRemover.kind = kind;
    draft.backgroundRemover.inputPath = null;
    draft.backgroundRemover.job = null;
    draft.backgroundRemover.outputPath = null;
    draft.backgroundRemover.error = null;
  });
  await invoke(CLEAR_OUTPUTS_COMMAND).catch(() => undefined);
};

export const setBackgroundRemoverImageTransparent = (
  transparent: boolean,
): void => {
  produceAppState((draft) => {
    draft.backgroundRemover.imageTransparent = transparent;
  });
};

export const setBackgroundRemoverImageColor = (color: string): void => {
  produceAppState((draft) => {
    draft.backgroundRemover.imageColor = formatHexColor(
      color,
      DEFAULT_IMAGE_BACKGROUND_COLOR,
    );
  });
};

export const setBackgroundRemoverVideoColor = (color: string): void => {
  produceAppState((draft) => {
    draft.backgroundRemover.videoColor = formatHexColor(
      color,
      DEFAULT_VIDEO_BACKGROUND_COLOR,
    );
  });
};

export const startBackgroundRemoverJob = async (): Promise<void> => {
  const state = getBackgroundRemoverState();
  if (state.jobRunning) {
    return;
  }

  if (!state.inputPath) {
    showErrorSnackbar("Choose an input file before processing.");
    return;
  }

  if (!state.modelStatus?.downloaded || !state.modelStatus.valid) {
    showErrorSnackbar("Download the BEN3 FP16 model before processing.");
    return;
  }

  const backgroundColor =
    state.kind === "image"
      ? state.imageTransparent
        ? "transparent"
        : state.imageColor
      : state.videoColor;

  produceAppState((draft) => {
    draft.backgroundRemover.jobRunning = true;
    draft.backgroundRemover.job = null;
    draft.backgroundRemover.outputPath = null;
    draft.backgroundRemover.error = null;
  });

  let createdOutputPath: string | null = null;
  try {
    const outputPath = await invoke<string>(CREATE_OUTPUT_COMMAND, {
      kind: state.kind,
    });
    createdOutputPath = outputPath;

    const finalSnapshot = await getBackgroundRemoverSidecar().createJob(
      {
        kind: state.kind,
        inputPath: state.inputPath,
        outputPath,
        backgroundColor,
      },
      (snapshot) => {
        produceAppState((draft) => {
          draft.backgroundRemover.job = snapshot;
          if (snapshot.status === "completed") {
            draft.backgroundRemover.outputPath =
              snapshot.outputPath ?? outputPath;
          }
        });
      },
    );

    if (finalSnapshot.status === "completed") {
      produceAppState((draft) => {
        draft.backgroundRemover.outputPath =
          finalSnapshot.outputPath ?? outputPath;
        draft.backgroundRemover.error = null;
      });
      showSnackbar("Background removed successfully.", { mode: "success" });
    } else if (finalSnapshot.status === "cancelled") {
      showSnackbar("Background removal cancelled.");
    } else {
      const message =
        finalSnapshot.error || "Background removal failed unexpectedly.";
      produceAppState((draft) => {
        draft.backgroundRemover.outputPath = null;
        draft.backgroundRemover.error = message;
      });
      showErrorSnackbar(message);
    }
  } catch (error) {
    const message = toErrorMessage(error);
    produceAppState((draft) => {
      draft.backgroundRemover.outputPath = null;
      draft.backgroundRemover.error = message;
    });
    showErrorSnackbar(message);
    if (createdOutputPath) {
      await invoke(CLEAR_OUTPUTS_COMMAND).catch(() => undefined);
    }
  } finally {
    produceAppState((draft) => {
      draft.backgroundRemover.jobRunning = false;
      draft.backgroundRemover.jobCancelling = false;
    });
  }
};

export const cancelBackgroundRemoverJob = async (): Promise<void> => {
  const state = getBackgroundRemoverState();
  const job = state.job;
  if (!job || !isBackgroundRemoverJobActive(job)) {
    return;
  }

  produceAppState((draft) => {
    draft.backgroundRemover.jobCancelling = true;
  });

  try {
    const updated: BackgroundRemoverJobSnapshot =
      await getBackgroundRemoverSidecar().cancelJob(job.jobId);
    produceAppState((draft) => {
      draft.backgroundRemover.job = updated;
    });
  } catch (error) {
    showErrorSnackbar(
      `Unable to cancel background removal: ${toErrorMessage(error)}`,
    );
  } finally {
    produceAppState((draft) => {
      draft.backgroundRemover.jobCancelling = false;
    });
  }
};

export const saveBackgroundRemoverOutput = async (): Promise<void> => {
  const state = getBackgroundRemoverState();
  if (!state.outputPath || state.savingOutput) {
    return;
  }

  const inputName = state.inputPath
    ?.split(/[\\/]/)
    .pop()
    ?.replace(/\.[^.]+$/, "");
  const extension = state.kind === "image" ? "png" : "mp4";
  const suggestedName = `${inputName || "output"}-background-removed.${extension}`;

  produceAppState((draft) => {
    draft.backgroundRemover.savingOutput = true;
  });

  try {
    const savedPath = await invoke<string | null>(SAVE_OUTPUT_COMMAND, {
      sourcePath: state.outputPath,
      suggestedName,
    });
    if (savedPath) {
      showSnackbar(`Saved to ${savedPath}`, { mode: "success" });
    }
  } catch (error) {
    showErrorSnackbar(
      `Unable to save background remover output: ${toErrorMessage(error)}`,
    );
  } finally {
    produceAppState((draft) => {
      draft.backgroundRemover.savingOutput = false;
    });
  }
};

export const openBackgroundRemoverOutput = async (): Promise<void> => {
  const outputPath = getBackgroundRemoverState().outputPath;
  if (!outputPath) {
    return;
  }

  try {
    await openPath(outputPath);
  } catch (error) {
    showErrorSnackbar(
      `Unable to open background remover output: ${toErrorMessage(error)}`,
    );
  }
};

export const revealBackgroundRemoverOutput = async (): Promise<void> => {
  const outputPath = getBackgroundRemoverState().outputPath;
  if (!outputPath) {
    return;
  }

  try {
    await revealItemInDir(outputPath);
  } catch (error) {
    showErrorSnackbar(
      `Unable to reveal background remover output: ${toErrorMessage(error)}`,
    );
  }
};

export const clearBackgroundRemoverError = (): void => {
  produceAppState((draft) => {
    draft.backgroundRemover.error = null;
  });
};
