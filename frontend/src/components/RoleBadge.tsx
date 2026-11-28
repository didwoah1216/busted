const LABELS: Record<string, { text: string; cls: string }> = {
  LEADER: { text: "리더", cls: "badge-leader" },
  CONTRIBUTOR: { text: "기여자", cls: "badge-contributor" },
  PASSIVE: { text: "소극적", cls: "badge-passive" },
  FREE_RIDER: { text: "무임승차 의심 ⚠️", cls: "badge-freerider" },
};

export function RoleBadge({ label }: { label: string }) {
  const info = LABELS[label] ?? { text: label, cls: "badge-muted" };
  return <span className={`badge ${info.cls}`}>{info.text}</span>;
}
