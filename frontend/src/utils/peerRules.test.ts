import { describe, expect, it } from "vitest";
import { checkPeer } from "./peerRules";
import { maskName } from "./mask";

describe("checkPeer", () => {
  it("rejects teams with fewer than 3 members", () => {
    const errs = checkPeer(1, [1, 2], { 2: "A" });
    expect(errs).toHaveLength(1);
    expect(errs[0]).toContain("3명 이상");
  });

  it("rejects self-evaluation", () => {
    const errs = checkPeer(1, [1, 2, 3], { 1: "A", 2: "A", 3: "B" });
    expect(errs.some((e) => e.includes("자기 자신"))).toBe(true);
  });

  it("rejects missing members", () => {
    const errs = checkPeer(1, [1, 2, 3], { 2: "A" });
    expect(errs.some((e) => e.includes("1명"))).toBe(true);
  });

  it("rejects single grade across all targets", () => {
    const errs = checkPeer(1, [1, 2, 3], { 2: "B", 3: "B" });
    expect(errs.some((e) => e.includes("2개 이상"))).toBe(true);
  });

  it("accepts valid peer evaluation", () => {
    const errs = checkPeer(1, [1, 2, 3], { 2: "A", 3: "B" });
    expect(errs).toEqual([]);
  });
});

describe("maskName", () => {
  it("masks 2-char and 3-char names", () => {
    expect(maskName("홍길동")).toBe("홍*동");
    expect(maskName("홍길")).toBe("홍*");
  });
});
