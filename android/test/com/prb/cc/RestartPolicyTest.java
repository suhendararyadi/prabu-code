package com.prb.cc;

/** Plain main program, so that it runs in CI without a test library. */
public final class RestartPolicyTest {
    public static void main(String[] args) {
        RestartPolicy policy = new RestartPolicy();
        long previous = 0;
        for (int i = 1; i <= 50; i++) {
            long delay = policy.onExit(100);
            check(delay >= previous && delay > 0, "waits grow, try " + i);
            check(delay <= 300_000L, "waits stay at five minutes or less, try " + i);
            check(policy.isFailing() == (i >= RestartPolicy.FAILING_AFTER), "told from the fourth failure on, try " + i);
            previous = delay;
        }
        check(previous == 300_000L, "longest wait is reached");

        check(policy.onExit(RestartPolicy.HEALTHY_UPTIME_MS) == 1_500L, "a healthy run starts over");
        check(!policy.isFailing(), "a healthy run is no failure");
        check(policy.onExit(100) == 1_500L, "first failure after a healthy run");

        check("2 s".equals(RestartPolicy.describe(1_500L)), "seconds are rounded up");
        check("30 s".equals(RestartPolicy.describe(30_000L)), "seconds");
        check("1 min".equals(RestartPolicy.describe(60_000L)), "one minute");
        check("5 min".equals(RestartPolicy.describe(300_000L)), "minutes");
        System.out.println("RestartPolicy ok");
    }

    private static void check(boolean ok, String what) {
        if (!ok) throw new AssertionError(what);
    }
}
