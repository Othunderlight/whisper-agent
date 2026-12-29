import { describe, expect, it } from "vitest";

import {
  buildMarkdownTranscript,
  buildSrt,
  buildTranscriptExportFileName,
  calculateRealtimeMultiplier,
  formatDisplayTimestamp,
  formatElapsedDuration,
  formatMediaDuration,
  formatRealtimeMultiplier,
  formatSrtTimestamp,
  groupTranscriptWords,
} from "./cohere-transcription.utils";

describe("cohere transcription utils", () => {
  const words = [
    { text: " Hello", startMs: 980, endMs: 1140 },
    { text: "world", startMs: 1140, endMs: 1580 },
    { text: "again", startMs: 1580, endMs: 2370 },
    { text: "now", startMs: 2760, endMs: 2920 },
  ];

  it("groups words by the selected word count", () => {
    expect(groupTranscriptWords(words, 1, "en")).toEqual([
      { startMs: 980, endMs: 1140, text: "Hello" },
      { startMs: 1140, endMs: 1580, text: "world" },
      { startMs: 1580, endMs: 2370, text: "again" },
      { startMs: 2760, endMs: 2920, text: "now" },
    ]);

    expect(groupTranscriptWords(words, 3, "en")).toEqual([
      { startMs: 980, endMs: 2370, text: "Hello world again" },
      { startMs: 2760, endMs: 2920, text: "now" },
    ]);
  });

  it("joins Chinese and Japanese words without spaces", () => {
    const cjkWords = [
      { text: "你", startMs: 0, endMs: 100 },
      { text: "好", startMs: 100, endMs: 200 },
    ];
    expect(groupTranscriptWords(cjkWords, 2, "zh")[0]?.text).toBe("你好");
    expect(groupTranscriptWords(cjkWords, 2, "auto")[0]?.text).toBe("你好");
  });

  it("formats timestamps for SRT and display", () => {
    expect(formatSrtTimestamp(0)).toBe("00:00:00,000");
    expect(formatSrtTimestamp(3_723_456)).toBe("01:02:03,456");
    expect(formatDisplayTimestamp(3_723_456)).toBe("01:02:03.456");
  });

  it("builds SRT output", () => {
    const cues = groupTranscriptWords(words, 2, "en");
    expect(buildSrt(cues)).toBe(
      "1\n00:00:00,980 --> 00:00:01,580\nHello world\n\n2\n00:00:01,580 --> 00:00:02,920\nagain now\n",
    );
  });

  it("builds Markdown output with metadata and table", () => {
    const cues = groupTranscriptWords(words, 2, "en");
    const markdown = buildMarkdownTranscript({
      fileName: "sample.wav",
      text: "Hello world again now",
      language: "en",
      transcriptStyle: "clean",
      wordsPerCue: 2,
      cues,
    });

    expect(markdown).toContain("# sample.wav");
    expect(markdown).toContain("- **Language:** English");
    expect(markdown).toContain("- **Transcript mode:** Clean");
    expect(markdown).toContain("| 00:00:00.980 | 00:00:01.580 | Hello world |");
    expect(markdown).toContain("Hello world again now");
  });

  it("suggests export filenames from the source file", () => {
    expect(buildTranscriptExportFileName("/tmp/My Audio.mp3", "srt")).toBe(
      "My Audio.srt",
    );
    expect(buildTranscriptExportFileName(null, "md")).toBe("transcript.md");
  });

  it("formats media lengths and elapsed timers", () => {
    expect(formatMediaDuration(120_000)).toBe("2:00");
    expect(formatMediaDuration(3_723_000)).toBe("1:02:03");
    expect(formatElapsedDuration(5_300)).toBe("0:05.3");
    expect(formatElapsedDuration(62_500)).toBe("1:02.5");
  });

  it("calculates real-time speed ratios", () => {
    const multiplier = calculateRealtimeMultiplier(120_000, 60_000);
    expect(multiplier).toBe(2);
    expect(formatRealtimeMultiplier(multiplier)).toBe("2.00×");
    expect(calculateRealtimeMultiplier(0, 1000)).toBeNull();
    expect(calculateRealtimeMultiplier(1000, 0)).toBeNull();
    expect(formatRealtimeMultiplier(null)).toBe("");
  });
});
