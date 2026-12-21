import { createContext, useContext, useLayoutEffect, type ReactNode } from "react";
import type { DesktopClient } from "../ipc/Client";
import type { ThemeMode } from "../ipc/schemas";
import { TauriClient } from "../ipc/TauriClient";
import { applyAppTheme } from "./theme";
import "../styles/app.css";

const ClientContext = createContext<DesktopClient | null>(null);

const desktop = new TauriClient();

export function AppProviders({ client = desktop, children, theme = "system" }: {
  client?: DesktopClient;
  children: ReactNode;
  theme?: ThemeMode;
}) {
  useLayoutEffect(() => applyAppTheme(theme), [theme]);
  return <ClientContext.Provider value={client}>{children}</ClientContext.Provider>;
}

export function useDesktopClient(): DesktopClient {
  const client = useContext(ClientContext);
  if (!client) throw new Error("Missing AppProviders");
  return client;
}
