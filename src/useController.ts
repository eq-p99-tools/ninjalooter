import { useEffect, useRef, useState, useCallback } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { Snapshot, Controller, View, Options } from "./raid";

export function useController() {
  const [data, set] = useState<Snapshot>();
  const revision = useRef<number | null>(null);
  const [failure, fail] = useState("");
  const [alert, notify] = useState("");
  const timer = useRef<number>(0);
  const error = useCallback((e: unknown) => fail(String(e)), []);
  const notice = useCallback((s: string) => {
    notify(s);
    clearTimeout(timer.current);
    timer.current = window.setTimeout(() => notify(""), 6000);
  }, []);
  const refresh = useCallback(async () => {
    try {
      const next = await invoke<Snapshot | null>("snapshot", {
        since: revision.current,
      });
      if (
        next &&
        (revision.current === null || next.revision > revision.current)
      ) {
        revision.current = next.revision;
        set(next);
      }
    } catch (e) {
      error(e);
    }
  }, [error]);
  const view = useCallback(
    (changes: View) => {
      set((prev) =>
        prev ? { ...prev, view: { ...prev.view, ...changes } } : prev,
      );
      void invoke("view", { changes }).catch(error);
    },
    [error],
  );

  useEffect(() => {
    void refresh();
    const interval = setInterval(refresh, 500);
    return () => {
      clearInterval(interval);
      clearTimeout(timer.current);
    };
  }, [refresh]);
  async function config(changes: Options) {
    try {
      await invoke("configure", { changes });
      return true;
    } catch (e) {
      error(e);
      return false;
    } finally {
      await refresh();
    }
  }
  const controller: Controller | undefined = data && {
    data,
    view,
    config,
    notice,
    error,
    act: async (type, args) => {
      try {
        const text = await invoke<string | null>("act", {
          action: { type, ...args },
        });
        if (text) notice("Copied · " + text);
        return true;
      } catch (e) {
        error(e);
        return false;
      } finally {
        await refresh();
      }
    },
  };
  return {
    controller,
    failure,
    fail,
    alert,
    refresh,
    error,
    notice,
    view,
    data,
    config,
  };
}
