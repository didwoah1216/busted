import { useState } from "react";
import type { AccountsResponse, CandidateAccount, TeamMemberInfo } from "../api/types";

const PROVIDER_META: Record<string, { label: string; short: string }> = {
  KAKAO: { label: "카카오톡", short: "카톡" },
  DISCORD: { label: "디스코드", short: "디코" },
  GITHUB: { label: "깃허브", short: "깃허브" },
  GOOGLE: { label: "구글 드라이브", short: "드라이브" },
};

const ALL_PROVIDERS = ["KAKAO", "DISCORD", "GITHUB", "GOOGLE"] as const;

export function VisualAccountMapper({
  accounts,
  members,
  isLeader,
  onLink,
  onUnlink,
  onAddMember,
  onDeleteMember,
  onCreateAndLink,
  busy,
}: {
  accounts: AccountsResponse;
  members: TeamMemberInfo[];
  isLeader: boolean;
  onLink: (candidate: CandidateAccount, memberId: number) => void;
  onUnlink: (accountId: number) => void;
  onAddMember: (displayName: string) => void;
  onDeleteMember: (memberId: number) => void;
  onCreateAndLink: (candidate: CandidateAccount) => void;
  busy: boolean;
}) {
  const [filter, setFilter] = useState<string>("ALL");
  const [selected, setSelected] = useState<CandidateAccount | null>(null);
  const [dragged, setDragged] = useState<CandidateAccount | null>(null);
  const [dragOverMid, setDragOverMid] = useState<number | null>(null);
  const [newName, setNewName] = useState("");

  const activeCandidate = dragged ?? selected;
  const filteredCandidates =
    filter === "ALL"
      ? accounts.candidates
      : accounts.candidates.filter((c) => c.provider === filter);

  const handleDropOrClick = (memberId: number) => {
    if (!activeCandidate || busy) return;
    onLink(activeCandidate, memberId);
    setSelected(null);
    setDragged(null);
    setDragOverMid(null);
  };

  return (
    <div className="mapper-board">
      {/* 왼쪽: 미연결 외부 계정 */}
      <div className="card" style={{ marginBottom: 0 }}>
        <div className="space-between" style={{ marginBottom: 10 }}>
          <h3 style={{ margin: 0 }}>발견된 외부 이름 ({accounts.candidates.length})</h3>
        </div>
        <p className="muted" style={{ marginTop: 0 }}>
          카드를 <strong>드래그</strong>하거나 <strong>클릭</strong>한 뒤 오른쪽 같은 사람 카드에 연결하세요.
        </p>

        <div className="row" style={{ gap: 6, marginBottom: 12 }}>
          <button
            className={`btn btn-sm ${filter === "ALL" ? "" : "btn-secondary"}`}
            onClick={() => setFilter("ALL")}
          >
            전체 ({accounts.candidates.length})
          </button>
          {ALL_PROVIDERS.map((p) => {
            const cnt = accounts.candidates.filter((c) => c.provider === p).length;
            return (
              <button
                key={p}
                className={`btn btn-sm ${filter === p ? "" : "btn-secondary"}`}
                onClick={() => setFilter(p)}
              >
                {PROVIDER_META[p].short} ({cnt})
              </button>
            );
          })}
        </div>

        {filteredCandidates.length === 0 ? (
          <div className="banner banner-ok" style={{ marginBottom: 0 }}>
            {accounts.candidates.length === 0
              ? "모든 외부 계정이 팀원에 연결되었습니다!"
              : "선택한 서비스에 미연결 계정이 없습니다."}
          </div>
        ) : (
          <div className="candidate-list">
            {filteredCandidates.map((c) => {
              const key = `${c.provider}:${c.external_key}`;
              const isSelected =
                selected?.provider === c.provider && selected?.external_key === c.external_key;
              return (
                <div
                  key={key}
                  draggable
                  onDragStart={() => setDragged(c)}
                  onDragEnd={() => {
                    setDragged(null);
                    setDragOverMid(null);
                  }}
                  onClick={() => setSelected(isSelected ? null : c)}
                  className={`candidate-card border-${c.provider} ${isSelected ? "selected" : ""}`}
                >
                  <div className="space-between">
                    <span className={`badge prov-${c.provider}`}>
                      {PROVIDER_META[c.provider]?.label ?? c.provider}
                    </span>
                    {isLeader && (
                      <button
                        className="btn btn-secondary btn-sm"
                        disabled={busy}
                        onClick={(e) => {
                          e.stopPropagation();
                          onCreateAndLink(c);
                        }}
                      >
                        + 새 인물로 등록
                      </button>
                    )}
                  </div>
                  <div style={{ fontWeight: 700, fontSize: 15, marginTop: 6 }}>
                    {c.external_name ?? c.external_key}
                  </div>
                  {c.hint && <div className="muted">{c.hint}</div>}
                </div>
              );
            })}
          </div>
        )}
      </div>

      {/* 오른쪽: 인물(팀원) 카드 보드 */}
      <div>
        {isLeader && (
          <div className="card" style={{ padding: 14 }}>
            <form
              className="row"
              onSubmit={(e) => {
                e.preventDefault();
                if (!newName.trim()) return;
                onAddMember(newName.trim());
                setNewName("");
              }}
            >
              <input
                className="input"
                style={{ flex: 1, minWidth: 200 }}
                placeholder="평가할 팀원 이름 추가 (회원가입 없이 바로 생성, 예: 홍길동)"
                value={newName}
                onChange={(e) => setNewName(e.target.value)}
              />
              <button className="btn" disabled={busy || !newName.trim()}>
                + 팀원 추가
              </button>
            </form>
          </div>
        )}

        {selected && (
          <div className="banner banner-info">
            <strong>{selected.external_name ?? selected.external_key}</strong> (
            {PROVIDER_META[selected.provider]?.label ?? selected.provider}) 선택됨 — 연결할 아래 팀원 카드를 클릭하세요!
            <button
              className="btn btn-secondary btn-sm"
              style={{ marginLeft: 10 }}
              onClick={() => setSelected(null)}
            >
              취소
            </button>
          </div>
        )}

        <div className="person-grid">
          {members.map((m) => {
            const linked = accounts.mapped.filter((a) => a.member_id === m.member_id);
            const linkedProviders = new Set(linked.map((a) => a.provider));
            const isDropReady = Boolean(activeCandidate);
            const isDropOver = dragOverMid === m.member_id;

            return (
              <div
                key={m.member_id}
                className={`person-card ${isDropReady ? "drop-ready" : ""} ${isDropOver ? "drop-over" : ""}`}
                onDragOver={(e) => {
                  e.preventDefault();
                  setDragOverMid(m.member_id);
                }}
                onDragLeave={() => setDragOverMid(null)}
                onDrop={(e) => {
                  e.preventDefault();
                  handleDropOrClick(m.member_id);
                }}
                onClick={() => {
                  if (selected) handleDropOrClick(m.member_id);
                }}
              >
                <div className="space-between">
                  <div className="row" style={{ gap: 10 }}>
                    <div className="person-avatar">{m.display_name.slice(0, 1)}</div>
                    <div>
                      <div style={{ fontWeight: 700, fontSize: 16 }}>{m.display_name}</div>
                      <div className="muted" style={{ fontSize: 12 }}>
                        {m.role === "LEADER" ? "프로젝트 소유자" : "평가 대상 팀원"}
                      </div>
                    </div>
                  </div>
                  {isLeader && m.role !== "LEADER" && (
                    <button
                      className="btn btn-secondary btn-sm"
                      title="팀원 삭제"
                      onClick={(e) => {
                        e.stopPropagation();
                        if (confirm(`"${m.display_name}" 팀원을 삭제할까요?`)) {
                          onDeleteMember(m.member_id);
                        }
                      }}
                    >
                      삭제
                    </button>
                  )}
                </div>

                <div className="platform-dots">
                  {ALL_PROVIDERS.map((p) => (
                    <span
                      key={p}
                      className={`platform-dot ${linkedProviders.has(p) ? "linked" : ""}`}
                    >
                      {PROVIDER_META[p].short}
                    </span>
                  ))}
                </div>

                <div className="account-chips">
                  {linked.length === 0 ? (
                    <span className="muted" style={{ fontSize: 12 }}>
                      {isDropReady ? "여기에 드롭하거나 클릭해서 연결" : "연결된 외부 계정 없음"}
                    </span>
                  ) : (
                    linked.map((a) => (
                      <span key={a.account_id} className={`account-chip prov-${a.provider}`}>
                        <span>
                          {PROVIDER_META[a.provider]?.short}: {a.external_name ?? a.external_key}
                        </span>
                        <button
                          className="chip-remove"
                          title="연결 해제"
                          onClick={(e) => {
                            e.stopPropagation();
                            onUnlink(a.account_id);
                          }}
                        >
                          ×
                        </button>
                      </span>
                    ))
                  )}
                </div>
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}
