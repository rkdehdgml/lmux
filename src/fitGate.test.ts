import { describe, expect, it, vi } from "vitest";
import { fitHeld, holdFit, onFitRelease, releaseFit } from "./fitGate";

describe("fitGate", () => {
  it("잡고 있는 동안은 멈추고, 마지막 해제 때 한 번만 알린다", () => {
    const fit = vi.fn();
    const stop = onFitRelease(fit);
    holdFit();
    holdFit();
    expect(fitHeld()).toBe(true);
    releaseFit();
    expect(fit).not.toHaveBeenCalled();
    releaseFit();
    expect(fitHeld()).toBe(false);
    expect(fit).toHaveBeenCalledTimes(1);
    stop();
    holdFit();
    releaseFit();
    expect(fit).toHaveBeenCalledTimes(1);
  });

  it("짝이 맞지 않는 해제는 음수가 되지 않는다", () => {
    releaseFit();
    expect(fitHeld()).toBe(false);
  });
});
