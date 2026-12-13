import { cleanup } from "@testing-library/react";
import { afterEach, vi } from "vitest";
const dom = (globalThis as { jsdom?: { window: Window } }).jsdom;
if (dom) {
  for (const k of ["localStorage", "sessionStorage"] as const)
    Object.defineProperty(globalThis, k, {
      configurable: true,
      value: dom.window[k],
    });
  Object.defineProperty(globalThis, "ResizeObserver", {
    configurable: true,
    value: class {
      observe() {}
      unobserve() {}
      disconnect() {}
    },
  });
}
afterEach(() => {
  if (typeof document !== "undefined") cleanup();
  vi.restoreAllMocks();
  vi.clearAllMocks();
});
