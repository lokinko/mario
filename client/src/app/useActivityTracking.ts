import { useCallback, useEffect, useRef } from "react";
import { recordActivity, type ActivityPage } from "../api/activity";

const PAGE_CHANGE_DEBOUNCE_MS = 300;

/** Observe foreground use; background sync and idle tabs never generate samples. */
export function useActivityTracking(page: ActivityPage) {
  const lastInteraction = useRef(Date.now());
  const pageRef = useRef<ActivityPage>(page);
  pageRef.current = page;
  const controllerRef = useRef<AbortController | null>(null);
  const pendingRef = useRef(false);
  const lastSentRef = useRef<{ minute: number; page: ActivityPage } | null>(
    null,
  );
  const debounceRef = useRef<ReturnType<typeof window.setTimeout> | null>(null);
  const prevPageRef = useRef<ActivityPage>(page);

  const sample = useCallback((targetPage: ActivityPage = pageRef.current) => {
    const controller = controllerRef.current;
    if (!controller || controller.signal.aborted) return;
    const now = Date.now();
    const minute = Math.floor(now / 60000);
    if (
      document.visibilityState !== "visible" ||
      now - lastInteraction.current >= 300000 ||
      pendingRef.current ||
      (lastSentRef.current?.minute === minute &&
        lastSentRef.current.page === targetPage)
    )
      return;
    pendingRef.current = true;
    void recordActivity(targetPage, controller.signal)
      .then(() => {
        lastSentRef.current = { minute, page: targetPage };
      })
      .catch(() => {
        /* Sampling failure must not interrupt investment work. */
      })
      .finally(() => {
        pendingRef.current = false;
      });
  }, []);

  useEffect(() => {
    const controller = new AbortController();
    controllerRef.current = controller;
    const interact = () => {
      lastInteraction.current = Date.now();
      if (debounceRef.current === null) sample();
    };
    const onVisibility = () => {
      if (debounceRef.current === null) sample();
    };
    const events = ["pointerdown", "keydown", "scroll", "touchstart"] as const;
    events.forEach((event) =>
      window.addEventListener(event, interact, {
        passive: true,
        capture: true,
      }),
    );
    document.addEventListener("visibilitychange", onVisibility);
    sample(pageRef.current);
    const timer = window.setInterval(() => {
      if (debounceRef.current === null) sample();
    }, 30000);
    return () => {
      if (debounceRef.current !== null) {
        window.clearTimeout(debounceRef.current);
        debounceRef.current = null;
      }
      controller.abort();
      controllerRef.current = null;
      clearInterval(timer);
      events.forEach((event) =>
        window.removeEventListener(event, interact, true),
      );
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [sample]);

  useEffect(() => {
    if (prevPageRef.current === page) return;
    prevPageRef.current = page;
    if (debounceRef.current !== null) {
      window.clearTimeout(debounceRef.current);
      debounceRef.current = null;
    }
    const minute = Math.floor(Date.now() / 60000);
    if (
      lastSentRef.current?.minute === minute &&
      lastSentRef.current.page === page
    )
      return;
    debounceRef.current = window.setTimeout(() => {
      debounceRef.current = null;
      sample(page);
    }, PAGE_CHANGE_DEBOUNCE_MS);
    return () => {
      if (debounceRef.current !== null) {
        window.clearTimeout(debounceRef.current);
        debounceRef.current = null;
      }
    };
  }, [page, sample]);
}
