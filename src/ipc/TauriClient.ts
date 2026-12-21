import { invoke } from "@tauri-apps/api/core";
import type { DesktopClient } from "./Client";
import { LogSnapshotSchema, type LogSnapshot } from "./schemas";

export class TauriClient implements DesktopClient {
  async getRecentLogs(limit = 200, minLevel = "DEBUG"): Promise<LogSnapshot> {
    return LogSnapshotSchema.parse(
      await invoke("get_recent_logs", { limit, minLevel }),
    );
  }

  async clearLogs(): Promise<void> {
    await invoke("clear_logs");
  }
}
