import { z } from "zod";

export const ThemeModeSchema = z.enum([
  "dark",
  "light",
  "system",
  "gnomish",
  "iceclad",
  "kelethin",
  "lavastorm",
  "erudin",
  "paineel",
]);

export const LogLineSchema = z.object({
  timestamp: z.string(),
  level: z.string(),
  target: z.string(),
  message: z.string(),
});

export const LogSnapshotSchema = z.object({
  lines: z.array(LogLineSchema),
  file_path: z.string().nullable().optional().transform((v) => v ?? null),
});

export type ThemeMode = z.infer<typeof ThemeModeSchema>;
export type LogSnapshot = z.infer<typeof LogSnapshotSchema>;
