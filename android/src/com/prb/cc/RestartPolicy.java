package com.prb.cc;

/** Decides how long to wait before the daemon is started again. It never gives up. */
final class RestartPolicy {
    static final long HEALTHY_UPTIME_MS = 60_000L;
    /** From this many failures in a row on, the user is told. */
    static final int FAILING_AFTER = 4;
    private static final long[] DELAYS_MS = {1_500L, 3_000L, 6_000L, 10_000L, 30_000L, 60_000L, 120_000L, 300_000L};

    private int failures = 0;

    /** Counts an exit of the daemon, or a start that failed, and returns the wait before the next try. */
    synchronized long onExit(long uptimeMs) {
        if (uptimeMs >= HEALTHY_UPTIME_MS) {
            failures = 0;
            return DELAYS_MS[0];
        }
        failures++;
        return DELAYS_MS[Math.min(failures, DELAYS_MS.length) - 1];
    }

    synchronized boolean isFailing() {
        return failures >= FAILING_AFTER;
    }

    static String describe(long delayMs) {
        long seconds = Math.max(1, (delayMs + 999) / 1000);
        return seconds < 60 ? seconds + " s" : (seconds + 59) / 60 + " min";
    }
}
