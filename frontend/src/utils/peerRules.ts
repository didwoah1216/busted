export type Grade = "A" | "B" | "C";

export function checkPeer(
  myId: number,
  memberIds: number[],
  picks: Record<number, Grade | undefined>,
): string[] {
  const errors: string[] = [];
  if (memberIds.length < 3) {
    errors.push("동료평가는 팀원이 3명 이상일 때만 제출할 수 있어요");
    return errors;
  }
  const targets = memberIds.filter((id) => id !== myId);
  if (picks[myId]) errors.push("자기 자신은 평가할 수 없어요");
  const missing = targets.filter((id) => !picks[id]);
  if (missing.length) errors.push(`아직 ${missing.length}명을 평가하지 않았어요`);
  const grades = new Set(targets.map((id) => picks[id]).filter(Boolean));
  if (!missing.length && grades.size < 2) {
    errors.push("서로 다른 등급을 2개 이상 써야 해요");
  }
  return errors;
}
