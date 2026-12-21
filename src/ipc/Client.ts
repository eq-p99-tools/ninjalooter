import type { LogSnapshot } from "./schemas";

export interface DesktopClient {
  getRecentLogs(limit?: number, minLevel?: string): Promise<LogSnapshot>;
  clearLogs(): Promise<void>;
}
