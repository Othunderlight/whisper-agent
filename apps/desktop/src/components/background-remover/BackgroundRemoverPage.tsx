import { convertFileSrc } from "@tauri-apps/api/core";
import {
  Alert,
  Box,
  Button,
  Chip,
  CircularProgress,
  Divider,
  FormControlLabel,
  LinearProgress,
  Stack,
  Switch,
  Typography,
} from "@mui/material";
import { FormattedMessage, useIntl } from "react-intl";
import { useAsyncEffect } from "../../hooks/async.hooks";
import {
  cancelBackgroundRemoverJob,
  cancelBackgroundRemoverModelDownload,
  clearBackgroundRemoverError,
  deleteBackgroundRemoverModel,
  downloadBackgroundRemoverModel,
  openBackgroundRemoverOutput,
  pickBackgroundRemoverInput,
  refreshBackgroundRemoverState,
  revealBackgroundRemoverOutput,
  saveBackgroundRemoverOutput,
  setBackgroundRemoverImageColor,
  setBackgroundRemoverImageTransparent,
  setBackgroundRemoverKind,
  setBackgroundRemoverVideoColor,
  startBackgroundRemoverJob,
} from "../../actions/background-remover.actions";
import {
  DEFAULT_VIDEO_BACKGROUND_COLOR,
  isBackgroundRemoverJobActive,
} from "../../state/background-remover.state";
import { useAppStore } from "../../store";
import type { BackgroundRemoverJobKind } from "../../sidecars";
import { formatSize } from "../../utils/format.utils";
import { SegmentedControl } from "../common/SegmentedControl";
import { DashboardEntryLayout } from "../dashboard/DashboardEntryLayout";

const SectionHeader = ({ children }: { children: React.ReactNode }) => (
  <Typography variant="subtitle1" fontWeight={700} sx={{ mt: 2, mb: 1 }}>
    {children}
  </Typography>
);

const fileNameFromPath = (path: string | null): string => {
  if (!path) {
    return "";
  }
  return path.split(/[\\/]/).pop() ?? path;
};

export default function BackgroundRemoverPage() {
  const intl = useIntl();
  const state = useAppStore((store) => store.backgroundRemover);

  useAsyncEffect(async () => {
    await refreshBackgroundRemoverState();
  }, []);

  const formatStage = (stage: string): string => {
    switch (stage) {
      case "queued":
        return intl.formatMessage({ defaultMessage: "Queued" });
      case "downloading":
        return intl.formatMessage({ defaultMessage: "Downloading model" });
      case "patching":
        return intl.formatMessage({
          defaultMessage: "Optimizing model for GPU",
        });
      case "loading_model":
        return intl.formatMessage({ defaultMessage: "Loading model on GPU" });
      case "probing":
        return intl.formatMessage({ defaultMessage: "Reading video" });
      case "decoding":
        return intl.formatMessage({ defaultMessage: "Decoding image" });
      case "processing":
        return intl.formatMessage({ defaultMessage: "Removing background" });
      case "compositing":
        return intl.formatMessage({ defaultMessage: "Compositing image" });
      case "finalizing":
        return intl.formatMessage({ defaultMessage: "Finalizing video" });
      case "writing":
        return intl.formatMessage({ defaultMessage: "Writing output" });
      case "completed":
        return intl.formatMessage({ defaultMessage: "Completed" });
      case "failed":
        return intl.formatMessage({ defaultMessage: "Failed" });
      case "cancelled":
        return intl.formatMessage({ defaultMessage: "Cancelled" });
      default:
        return stage.replace(/_/g, " ");
    }
  };

  const modelReady = Boolean(
    state.modelStatus?.downloaded && state.modelStatus.valid,
  );
  const jobActive = state.jobRunning || isBackgroundRemoverJobActive(state.job);
  const downloadSnapshot = state.download;
  const downloadPercent =
    downloadSnapshot?.progress != null
      ? Math.round(Math.max(0, Math.min(1, downloadSnapshot.progress)) * 100)
      : null;
  const jobPercent =
    state.job?.progress != null
      ? Math.round(Math.max(0, Math.min(1, state.job.progress)) * 100)
      : null;
  const inputLabel = state.kind === "image" ? "image" : "video";
  const fileName = fileNameFromPath(state.inputPath);

  return (
    <DashboardEntryLayout maxWidth="md">
      <Typography variant="h5" fontWeight={700} sx={{ mb: 0.5 }}>
        <FormattedMessage defaultMessage="Background Remover" />
      </Typography>
      <Typography variant="body2" color="text.secondary" sx={{ mb: 2 }}>
        <FormattedMessage defaultMessage="Remove image and video backgrounds locally on your GPU with the BEN3 FP16 model." />
      </Typography>

      {state.error ? (
        <Alert
          severity="error"
          onClose={clearBackgroundRemoverError}
          sx={{ mb: 2 }}
        >
          {state.error}
        </Alert>
      ) : null}

      <SectionHeader>
        <FormattedMessage defaultMessage="Model" />
      </SectionHeader>
      <Stack spacing={1} alignItems="flex-start">
        <Stack direction="row" spacing={1} alignItems="center">
          <Typography variant="body2">BEN3 FP16</Typography>
          <Chip
            size="small"
            label={
              modelReady ? (
                <FormattedMessage defaultMessage="Ready" />
              ) : state.modelDownloading ? (
                <FormattedMessage defaultMessage="Downloading" />
              ) : (
                <FormattedMessage defaultMessage="Not downloaded" />
              )
            }
            color={modelReady ? "success" : "default"}
          />
          <Typography variant="caption" color="text.secondary">
            <FormattedMessage defaultMessage="~217 MB · GPU-only inference" />
          </Typography>
        </Stack>

        {state.modelStatusLoading && !state.modelStatusLoaded ? (
          <Stack direction="row" spacing={1} alignItems="center">
            <CircularProgress size={18} />
            <Typography variant="body2" color="text.secondary">
              <FormattedMessage defaultMessage="Checking model status…" />
            </Typography>
          </Stack>
        ) : state.modelDownloading ? (
          <Box sx={{ width: "100%", maxWidth: 480 }}>
            <LinearProgress
              variant={
                downloadPercent != null ? "determinate" : "indeterminate"
              }
              value={downloadPercent ?? undefined}
            />
            <Stack
              direction="row"
              spacing={1}
              alignItems="center"
              justifyContent="space-between"
              sx={{ mt: 0.75 }}
            >
              <Typography variant="caption" color="text.secondary">
                {downloadSnapshot ? formatStage(downloadSnapshot.stage) : null}
                {downloadSnapshot
                  ? ` · ${formatSize(downloadSnapshot.bytesDownloaded)}`
                  : ""}
                {downloadSnapshot?.totalBytes
                  ? ` / ${formatSize(downloadSnapshot.totalBytes)}`
                  : ""}
                {downloadPercent != null ? ` · ${downloadPercent}%` : ""}
              </Typography>
              <Button
                size="small"
                color="error"
                variant="outlined"
                disabled={!downloadSnapshot?.jobId || state.downloadCancelling}
                onClick={() => void cancelBackgroundRemoverModelDownload()}
              >
                <FormattedMessage defaultMessage="Cancel" />
              </Button>
            </Stack>
          </Box>
        ) : modelReady ? (
          <Stack direction="row" spacing={1} alignItems="center">
            <Typography variant="caption" color="text.secondary">
              {state.modelStatus?.fileBytes
                ? formatSize(state.modelStatus.fileBytes)
                : null}
            </Typography>
            <Button
              size="small"
              color="error"
              variant="outlined"
              disabled={state.deletingModel || jobActive}
              onClick={() => void deleteBackgroundRemoverModel()}
            >
              <FormattedMessage defaultMessage="Delete model" />
            </Button>
          </Stack>
        ) : (
          <Button
            variant="contained"
            disabled={state.modelDownloading}
            onClick={() => void downloadBackgroundRemoverModel()}
          >
            <FormattedMessage defaultMessage="Download model" />
          </Button>
        )}
      </Stack>
      <Typography
        variant="caption"
        color="text.secondary"
        sx={{ mt: 1, display: "block" }}
      >
        <FormattedMessage defaultMessage="BEN3 by Prama LLC (MIT License) with a DINOv3 encoder by Meta (DINOv3 License)." />
      </Typography>

      <Divider sx={{ my: 2 }} />

      <SectionHeader>
        <FormattedMessage defaultMessage="Mode" />
      </SectionHeader>
      <SegmentedControl<BackgroundRemoverJobKind>
        value={state.kind}
        onChange={(kind) => void setBackgroundRemoverKind(kind)}
        options={[
          {
            value: "image",
            label: intl.formatMessage({ defaultMessage: "Image" }),
            disabled: jobActive,
          },
          {
            value: "video",
            label: intl.formatMessage({ defaultMessage: "Video" }),
            disabled: jobActive,
          },
        ]}
        ariaLabel={intl.formatMessage({ defaultMessage: "Media type" })}
      />

      <SectionHeader>
        <FormattedMessage defaultMessage="Input" />
      </SectionHeader>
      <Stack spacing={1} alignItems="flex-start">
        <Button
          variant="outlined"
          disabled={state.inputPicking || jobActive}
          onClick={() => void pickBackgroundRemoverInput()}
        >
          {state.inputPicking ? (
            <FormattedMessage defaultMessage="Opening file picker…" />
          ) : state.kind === "image" ? (
            <FormattedMessage defaultMessage="Choose image" />
          ) : (
            <FormattedMessage defaultMessage="Choose video" />
          )}
        </Button>
        <Typography variant="body2" color="text.secondary">
          {state.inputPath ? (
            <FormattedMessage
              defaultMessage="Selected {kind}: {fileName}"
              values={{ kind: inputLabel, fileName }}
            />
          ) : (
            <FormattedMessage
              defaultMessage="Pick an {kind} file to remove its background."
              values={{ kind: inputLabel }}
            />
          )}
        </Typography>
      </Stack>

      <SectionHeader>
        <FormattedMessage defaultMessage="Background" />
      </SectionHeader>
      {state.kind === "image" ? (
        <Stack spacing={1} alignItems="flex-start">
          <FormControlLabel
            control={
              <Switch
                checked={state.imageTransparent}
                onChange={(event) =>
                  setBackgroundRemoverImageTransparent(event.target.checked)
                }
                disabled={jobActive}
              />
            }
            label={<FormattedMessage defaultMessage="Transparent background" />}
          />
          {!state.imageTransparent ? (
            <Stack direction="row" spacing={1} alignItems="center">
              <input
                type="color"
                value={state.imageColor}
                disabled={jobActive}
                onChange={(event) =>
                  setBackgroundRemoverImageColor(event.target.value)
                }
                style={{
                  width: 40,
                  height: 32,
                  padding: 0,
                  border: "none",
                  background: "transparent",
                  cursor: "pointer",
                }}
                aria-label={intl.formatMessage({
                  defaultMessage: "Image background color",
                })}
              />
              <Typography variant="body2" sx={{ fontFamily: "monospace" }}>
                {state.imageColor}
              </Typography>
            </Stack>
          ) : (
            <Typography variant="caption" color="text.secondary">
              <FormattedMessage defaultMessage="The result will be a transparent PNG." />
            </Typography>
          )}
        </Stack>
      ) : (
        <Stack spacing={1} alignItems="flex-start">
          <Stack direction="row" spacing={1} alignItems="center">
            <input
              type="color"
              value={state.videoColor}
              disabled={jobActive}
              onChange={(event) =>
                setBackgroundRemoverVideoColor(event.target.value)
              }
              style={{
                width: 40,
                height: 32,
                padding: 0,
                border: "none",
                background: "transparent",
                cursor: "pointer",
              }}
              aria-label={intl.formatMessage({
                defaultMessage: "Video background color",
              })}
            />
            <Typography variant="body2" sx={{ fontFamily: "monospace" }}>
              {state.videoColor}
            </Typography>
            {state.videoColor !== DEFAULT_VIDEO_BACKGROUND_COLOR ? (
              <Button
                size="small"
                onClick={() =>
                  setBackgroundRemoverVideoColor(DEFAULT_VIDEO_BACKGROUND_COLOR)
                }
                disabled={jobActive}
              >
                <FormattedMessage defaultMessage="Reset to green" />
              </Button>
            ) : null}
          </Stack>
          <Typography variant="caption" color="text.secondary">
            <FormattedMessage defaultMessage="Videos are exported as H.264 MP4 with the original audio preserved." />
          </Typography>
        </Stack>
      )}

      <Divider sx={{ my: 2 }} />

      <Stack direction="row" spacing={1} alignItems="center" sx={{ mb: 1 }}>
        <Button
          variant="contained"
          disabled={!state.inputPath || !modelReady || jobActive}
          onClick={() => void startBackgroundRemoverJob()}
        >
          {jobActive ? (
            <FormattedMessage defaultMessage="Processing…" />
          ) : (
            <FormattedMessage defaultMessage="Remove background" />
          )}
        </Button>
        {jobActive ? (
          <Button
            variant="outlined"
            color="error"
            disabled={!state.job?.jobId || state.jobCancelling}
            onClick={() => void cancelBackgroundRemoverJob()}
          >
            <FormattedMessage defaultMessage="Cancel" />
          </Button>
        ) : null}
      </Stack>

      {jobActive || state.job ? (
        <Box sx={{ width: "100%", maxWidth: 560 }}>
          <LinearProgress
            variant={jobPercent != null ? "determinate" : "indeterminate"}
            value={jobPercent ?? undefined}
          />
          <Typography variant="caption" color="text.secondary">
            {state.job
              ? formatStage(state.job.stage)
              : intl.formatMessage({ defaultMessage: "Starting…" })}
            {jobPercent != null ? ` · ${jobPercent}%` : ""}
            {state.job?.frame != null && state.job.totalFrames != null
              ? ` · ${intl.formatMessage(
                  { defaultMessage: "frame {frame} of {total}" },
                  {
                    frame: state.job.frame,
                    total: state.job.totalFrames,
                  },
                )}`
              : ""}
          </Typography>
        </Box>
      ) : null}

      {state.outputPath ? (
        <>
          <Divider sx={{ my: 2 }} />
          <SectionHeader>
            <FormattedMessage defaultMessage="Result" />
          </SectionHeader>
          <Box sx={{ mb: 1.5 }}>
            {state.kind === "image" ? (
              <img
                key={state.outputPath}
                src={convertFileSrc(state.outputPath)}
                alt={intl.formatMessage({
                  defaultMessage: "Background removed result",
                })}
                style={{
                  maxWidth: "100%",
                  maxHeight: 420,
                  borderRadius: 8,
                  backgroundColor: "rgba(0,0,0,0.06)",
                }}
              />
            ) : (
              <video
                key={state.outputPath}
                src={convertFileSrc(state.outputPath)}
                controls
                style={{
                  maxWidth: "100%",
                  maxHeight: 420,
                  borderRadius: 8,
                  backgroundColor: "#000",
                }}
              />
            )}
          </Box>
          <Stack direction="row" spacing={1}>
            <Button
              variant="outlined"
              onClick={() => void openBackgroundRemoverOutput()}
            >
              <FormattedMessage defaultMessage="Open" />
            </Button>
            <Button
              variant="outlined"
              onClick={() => void revealBackgroundRemoverOutput()}
            >
              <FormattedMessage defaultMessage="Show in folder" />
            </Button>
            <Button
              variant="contained"
              disabled={state.savingOutput}
              onClick={() => void saveBackgroundRemoverOutput()}
            >
              {state.savingOutput ? (
                <FormattedMessage defaultMessage="Saving…" />
              ) : (
                <FormattedMessage defaultMessage="Save as…" />
              )}
            </Button>
          </Stack>
        </>
      ) : null}
    </DashboardEntryLayout>
  );
}
