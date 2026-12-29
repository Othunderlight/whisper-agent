import {
  Alert,
  Box,
  Button,
  CircularProgress,
  Divider,
  FormControl,
  InputLabel,
  MenuItem,
  Paper,
  Select,
  Stack,
  Typography,
} from "@mui/material";
import { useEffect, useMemo, useState } from "react";
import { FormattedMessage, useIntl } from "react-intl";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import {
  clearCohereTranscriptionError,
  exportCohereTranscript,
  pickCohereMediaFile,
  refreshCohereModels,
  selectCohereMediaFile,
  setCohereLanguage,
  setCohereModel,
  setCohereTranscriptStyle,
  setCohereWordsPerCue,
  transcribeCohereMedia,
} from "../../actions/cohere-transcription.actions";
import { useAsyncEffect } from "../../hooks/async.hooks";
import { useAppStore } from "../../store";
import {
  COHERE_LANGUAGE_OPTIONS,
  COHERE_WORDS_PER_CUE_OPTIONS,
  type CohereTranscriptStyle,
  calculateRealtimeMultiplier,
  formatCohereModelLabel,
  formatDisplayTimestamp,
  formatElapsedDuration,
  formatMediaDuration,
  formatRealtimeMultiplier,
  groupTranscriptWords,
} from "../../utils/cohere-transcription.utils";
import { formatSize } from "../../utils/format.utils";
import {
  LOCAL_COHERE_MODELS,
  type LocalCohereModel,
} from "../../utils/local-transcription.utils";
import { SegmentedControl } from "../common/SegmentedControl";
import { DashboardEntryLayout } from "../dashboard/DashboardEntryLayout";

const SectionHeader = ({ children }: { children: React.ReactNode }) => (
  <Typography variant="subtitle1" fontWeight={700} sx={{ mt: 2, mb: 1 }}>
    {children}
  </Typography>
);

export default function CohereTranscriptionPage() {
  const intl = useIntl();
  const state = useAppStore((store) => store.cohereTranscription);
  const [isDragging, setIsDragging] = useState(false);
  const [elapsedMs, setElapsedMs] = useState(0);

  useAsyncEffect(async () => {
    await refreshCohereModels({ showErrors: true });
  }, []);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let cancelled = false;

    void getCurrentWebview()
      .onDragDropEvent((event) => {
        if (event.payload.type === "enter" || event.payload.type === "over") {
          setIsDragging(true);
          return;
        }
        if (event.payload.type === "leave") {
          setIsDragging(false);
          return;
        }
        if (event.payload.type === "drop") {
          setIsDragging(false);
          const path = event.payload.paths[0];
          if (path) {
            void selectCohereMediaFile(path);
          }
        }
      })
      .then((cleanup) => {
        if (cancelled) {
          cleanup();
        } else {
          unlisten = cleanup;
        }
      });

    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    const startedAtMs = state.transcribeStartedAtMs;
    if (!state.transcribing || startedAtMs === null) {
      setElapsedMs(0);
      return;
    }

    const updateElapsed = () => {
      setElapsedMs(Date.now() - startedAtMs);
    };
    updateElapsed();
    const intervalId = window.setInterval(updateElapsed, 100);
    return () => window.clearInterval(intervalId);
  }, [state.transcribing, state.transcribeStartedAtMs]);

  const selectableModels = useMemo(
    () =>
      LOCAL_COHERE_MODELS.filter((model) => {
        const status = state.modelStatuses[model];
        return status?.downloaded && status?.valid;
      }),
    [state.modelStatuses],
  );
  const result = state.result;
  const selectedMedia = state.selectedMedia;
  const cues = useMemo(
    () =>
      result
        ? groupTranscriptWords(result.words, state.wordsPerCue, result.language)
        : [],
    [result, state.wordsPerCue],
  );
  const realtimeRatioLabel = result
    ? formatRealtimeMultiplier(
        calculateRealtimeMultiplier(result.mediaDurationMs, result.elapsedMs),
      )
    : "";

  const handleModelChange = (value: string) => {
    setCohereModel(value as LocalCohereModel);
  };

  const canTranscribe = Boolean(
    selectedMedia &&
    state.selectedModel &&
    !state.transcribing &&
    !state.mediaLoading,
  );

  return (
    <DashboardEntryLayout maxWidth="md">
      <Typography variant="h5" fontWeight={700} sx={{ mb: 0.5 }}>
        <FormattedMessage defaultMessage="Timestamped Transcription" />
      </Typography>
      <Typography variant="body2" color="text.secondary" sx={{ mb: 2 }}>
        <FormattedMessage defaultMessage="Upload or drop an audio or video file and transcribe it with Cohere Transcribe 2.0 word-level timestamps." />
      </Typography>

      {state.error ? (
        <Alert
          severity="error"
          onClose={clearCohereTranscriptionError}
          sx={{ mb: 2 }}
        >
          {state.error}
        </Alert>
      ) : null}

      <Stack direction="row" alignItems="center" spacing={1}>
        <SectionHeader>
          <FormattedMessage defaultMessage="Model" />
        </SectionHeader>
        <Button
          size="small"
          variant="text"
          disabled={state.modelStatusesLoading}
          onClick={() => void refreshCohereModels({ showErrors: true })}
          sx={{ ml: "auto" }}
        >
          <FormattedMessage defaultMessage="Refresh" />
        </Button>
      </Stack>

      {state.modelStatusesLoading && !state.modelStatusesLoaded ? (
        <Stack direction="row" spacing={1} alignItems="center">
          <CircularProgress size={18} />
          <Typography variant="body2" color="text.secondary">
            <FormattedMessage defaultMessage="Checking Cohere models…" />
          </Typography>
        </Stack>
      ) : selectableModels.length === 0 ? (
        <Alert severity="info">
          <FormattedMessage defaultMessage="No Cohere Transcribe 2.0 model is downloaded. Download one from Settings → Local to use this feature." />
        </Alert>
      ) : (
        <FormControl fullWidth size="small">
          <InputLabel id="cohere-model-label">
            <FormattedMessage defaultMessage="Cohere model" />
          </InputLabel>
          <Select
            labelId="cohere-model-label"
            label={<FormattedMessage defaultMessage="Cohere model" />}
            value={state.selectedModel ?? ""}
            disabled={state.transcribing}
            onChange={(event) => handleModelChange(String(event.target.value))}
          >
            {selectableModels.map((model) => (
              <MenuItem key={model} value={model}>
                {formatCohereModelLabel(model)}
              </MenuItem>
            ))}
          </Select>
        </FormControl>
      )}

      <SectionHeader>
        <FormattedMessage defaultMessage="Audio or video file" />
      </SectionHeader>
      <Box
        sx={{
          border: "1px dashed",
          borderColor: isDragging ? "primary.main" : "divider",
          borderRadius: 1,
          p: 2,
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          gap: 1,
          bgcolor: isDragging ? "action.hover" : "transparent",
          transition: "border-color 150ms ease, background-color 150ms ease",
        }}
      >
        <Typography variant="body2" color="text.secondary">
          <FormattedMessage defaultMessage="Drag and drop an audio or video file here" />
        </Typography>
        <Button
          variant="outlined"
          disabled={state.transcribing || state.mediaLoading}
          onClick={() => void pickCohereMediaFile()}
        >
          {state.mediaLoading ? (
            <FormattedMessage defaultMessage="Reading file…" />
          ) : (
            <FormattedMessage defaultMessage="Choose audio or video" />
          )}
        </Button>
        {selectedMedia ? (
          <Typography
            variant="body2"
            color="text.secondary"
            sx={{ textAlign: "center" }}
          >
            {selectedMedia.fileName} · {formatSize(selectedMedia.sizeBytes)} ·{" "}
            {formatMediaDuration(selectedMedia.durationMs)}
          </Typography>
        ) : (
          <Typography
            variant="caption"
            color="text.secondary"
            sx={{ textAlign: "center" }}
          >
            <FormattedMessage defaultMessage="Supports WAV, MP3, M4A, FLAC, OGG, MP4, MOV, MKV, and WEBM files." />
          </Typography>
        )}
      </Box>

      <SectionHeader>
        <FormattedMessage defaultMessage="Settings" />
      </SectionHeader>
      <Stack spacing={2}>
        <FormControl fullWidth size="small">
          <InputLabel id="cohere-language-label">
            <FormattedMessage defaultMessage="Language" />
          </InputLabel>
          <Select
            labelId="cohere-language-label"
            label={<FormattedMessage defaultMessage="Language" />}
            value={state.language}
            disabled={state.transcribing}
            onChange={(event) =>
              setCohereLanguage(
                event.target
                  .value as (typeof COHERE_LANGUAGE_OPTIONS)[number]["value"],
              )
            }
          >
            {COHERE_LANGUAGE_OPTIONS.map((option) => (
              <MenuItem key={option.value} value={option.value}>
                {option.label}
              </MenuItem>
            ))}
          </Select>
        </FormControl>

        <Stack spacing={1} alignItems="flex-start">
          <Typography variant="body2" fontWeight={600}>
            <FormattedMessage defaultMessage="Transcript mode" />
          </Typography>
          <SegmentedControl<CohereTranscriptStyle>
            value={state.transcriptStyle}
            onChange={(value) => setCohereTranscriptStyle(value)}
            options={[
              {
                value: "clean",
                label: intl.formatMessage({ defaultMessage: "Clean" }),
                disabled: state.transcribing,
              },
              {
                value: "verbatim",
                label: intl.formatMessage({ defaultMessage: "Verbatim" }),
                disabled: state.transcribing,
              },
            ]}
            ariaLabel={intl.formatMessage({
              defaultMessage: "Transcript mode",
            })}
          />
          <Typography variant="caption" color="text.secondary">
            <FormattedMessage defaultMessage="Clean removes fillers and repetitions; verbatim keeps them." />
          </Typography>
        </Stack>

        <FormControl fullWidth size="small">
          <InputLabel id="cohere-words-label">
            <FormattedMessage defaultMessage="Words per timestamp" />
          </InputLabel>
          <Select
            labelId="cohere-words-label"
            label={<FormattedMessage defaultMessage="Words per timestamp" />}
            value={state.wordsPerCue}
            disabled={state.transcribing}
            onChange={(event) =>
              setCohereWordsPerCue(Number(event.target.value))
            }
          >
            {COHERE_WORDS_PER_CUE_OPTIONS.map((count) => (
              <MenuItem key={count} value={count}>
                {count === 1
                  ? intl.formatMessage({ defaultMessage: "1 word" })
                  : intl.formatMessage(
                      { defaultMessage: "{count} words" },
                      { count },
                    )}
              </MenuItem>
            ))}
          </Select>
        </FormControl>
      </Stack>

      <Stack direction="row" spacing={1.5} alignItems="center" sx={{ mt: 3 }}>
        <Button
          variant="contained"
          disabled={!canTranscribe}
          startIcon={
            state.transcribing ? (
              <CircularProgress size={16} color="inherit" />
            ) : undefined
          }
          onClick={() => void transcribeCohereMedia()}
        >
          {state.transcribing ? (
            <FormattedMessage defaultMessage="Transcribing…" />
          ) : (
            <FormattedMessage defaultMessage="Transcribe" />
          )}
        </Button>
        {state.transcribing ? (
          <Typography
            variant="body2"
            color="text.secondary"
            sx={{ fontFamily: "monospace" }}
          >
            {intl.formatMessage(
              { defaultMessage: "Elapsed {elapsed}" },
              { elapsed: formatElapsedDuration(elapsedMs) },
            )}
          </Typography>
        ) : result ? (
          <Typography
            variant="body2"
            color="text.secondary"
            sx={{ fontFamily: "monospace" }}
          >
            {formatElapsedDuration(result.elapsedMs)}
            {realtimeRatioLabel ? ` · ${realtimeRatioLabel} real-time` : ""}
          </Typography>
        ) : null}
      </Stack>

      {result ? (
        <>
          <Divider sx={{ my: 2 }} />
          <SectionHeader>
            <FormattedMessage defaultMessage="Result" />
          </SectionHeader>
          <Stack spacing={1.5}>
            <Stack
              direction="row"
              spacing={1}
              useFlexGap
              flexWrap="wrap"
              alignItems="center"
            >
              <Typography variant="body2" fontWeight={600}>
                {result.fileName}
              </Typography>
              <Typography variant="caption" color="text.secondary">
                {formatCohereModelLabel(result.model)}
              </Typography>
              <Typography variant="caption" color="text.secondary">
                · {result.inferenceDevice}
              </Typography>
              <Typography variant="caption" color="text.secondary">
                · {formatMediaDuration(result.mediaDurationMs)} source ·{" "}
                {formatElapsedDuration(result.elapsedMs)}
                {realtimeRatioLabel ? ` · ${realtimeRatioLabel} real-time` : ""}
              </Typography>
            </Stack>

            <Paper variant="outlined" sx={{ p: 2 }}>
              <Typography
                dir="auto"
                variant="body2"
                sx={{ whiteSpace: "pre-wrap" }}
              >
                {result.text.trim() || "No speech detected."}
              </Typography>
            </Paper>

            {result.words.length === 0 ? (
              <Alert severity="warning">
                <FormattedMessage defaultMessage="Word timestamps were not returned for this audio; only the transcript is available." />
              </Alert>
            ) : (
              <>
                <Typography variant="body2" fontWeight={600}>
                  <FormattedMessage defaultMessage="Timestamped segments" />
                </Typography>
                <Box
                  sx={{
                    border: 1,
                    borderColor: "divider",
                    borderRadius: 1,
                    maxHeight: 360,
                    overflowY: "auto",
                  }}
                >
                  {cues.map((cue, index) => (
                    <Stack
                      key={`${cue.startMs}-${cue.endMs}-${index}`}
                      direction="row"
                      spacing={1.5}
                      sx={{
                        px: 1.5,
                        py: 1,
                        borderBottom: index < cues.length - 1 ? 1 : 0,
                        borderColor: "divider",
                      }}
                    >
                      <Typography
                        variant="caption"
                        sx={{
                          fontFamily: "monospace",
                          color: "text.secondary",
                          whiteSpace: "nowrap",
                          pt: 0.25,
                        }}
                      >
                        {formatDisplayTimestamp(cue.startMs)} →{" "}
                        {formatDisplayTimestamp(cue.endMs)}
                      </Typography>
                      <Typography dir="auto" variant="body2">
                        {cue.text}
                      </Typography>
                    </Stack>
                  ))}
                </Box>
              </>
            )}

            <Stack direction="row" spacing={1}>
              <Button
                variant="outlined"
                disabled={
                  !result || cues.length === 0 || state.exporting !== null
                }
                onClick={() => void exportCohereTranscript("srt")}
              >
                {state.exporting === "srt" ? (
                  <FormattedMessage defaultMessage="Saving…" />
                ) : (
                  <FormattedMessage defaultMessage="Export SRT" />
                )}
              </Button>
              <Button
                variant="outlined"
                disabled={!result || state.exporting !== null}
                onClick={() => void exportCohereTranscript("md")}
              >
                {state.exporting === "md" ? (
                  <FormattedMessage defaultMessage="Saving…" />
                ) : (
                  <FormattedMessage defaultMessage="Export Markdown" />
                )}
              </Button>
            </Stack>
          </Stack>
        </>
      ) : null}
    </DashboardEntryLayout>
  );
}
