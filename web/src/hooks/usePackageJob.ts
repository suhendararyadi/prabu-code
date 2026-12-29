import { useCallback, useState } from "react";
import type { PkgJob } from "../components/ToolsPanel";

/** The install that is running or ran last, whichever page started it. */
export function usePackageJob() {
  const [pkgLogs, setPkgLogs] = useState<string[]>([]);
  const [pkgJob, setPkgJob] = useState<PkgJob | null>(null);
  const [pkgDoneTick, setPkgDoneTick] = useState(0);

  const runPkgJob = async (label: string, start: () => Promise<unknown>) => {
    setPkgLogs([]);
    setPkgJob({ label, line: "Starting…", running: true, error: null });
    try {
      await start();
    } catch (e: unknown) {
      const error = e instanceof Error ? e.message : "Could not start the install";
      setPkgJob({ label, line: "", running: false, error });
    }
  };

  const addPkgLog = useCallback((line: string, done: boolean, error: string | null) => {
    setPkgLogs((prev) => [...prev.slice(-200), line]);
    setPkgJob((job) => ({ label: job?.label ?? "", line, running: !done, error }));
    if (done) setPkgDoneTick((t) => t + 1);
  }, []);

  /** After a lost connection, the end of the job may be among what was missed. */
  const forgetRunningPkgJob = useCallback(() => {
    setPkgJob((job) => (job ? { ...job, running: false } : job));
    setPkgDoneTick((t) => t + 1);
  }, []);

  return { pkgLogs, pkgJob, pkgDoneTick, runPkgJob, addPkgLog, forgetRunningPkgJob };
}
