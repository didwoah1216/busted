import { useState } from "react";
import type { AccountsResponse, TeamMemberInfo } from "../api/types";

export function AccountMappingTable({
  accounts,
  members,
  isLeader,
  myMemberId,
  onSave,
  saving,
}: {
  accounts: AccountsResponse;
  members: TeamMemberInfo[];
  isLeader: boolean;
  myMemberId: number;
  onSave: (links: { provider: string; external_key: string; external_name?: string | null; member_id: number }[]) => void;
  saving: boolean;
}) {
  const [picks, setPicks] = useState<Record<string, number>>({});

  const selectableMembers = isLeader
    ? members
    : members.filter((m) => m.member_id === myMemberId);

  const handleSave = () => {
    const links = accounts.candidates
      .map((c) => {
        const key = `${c.provider}:${c.external_key}`;
        const mid = picks[key];
        if (!mid) return null;
        return {
          provider: c.provider,
          external_key: c.external_key,
          external_name: c.external_name,
          member_id: mid,
        };
      })
      .filter((x): x is NonNullable<typeof x> => x !== null);
    if (links.length > 0) {
      onSave(links);
      setPicks({});
    }
  };

  return (
    <div>
      <h3>연결된 외부 계정 ({accounts.mapped.length})</h3>
      {accounts.mapped.length === 0 ? (
        <p className="muted">아직 연결된 외부 계정이 없습니다.</p>
      ) : (
        <table className="table" style={{ marginBottom: 20 }}>
          <thead>
            <tr>
              <th>서비스</th>
              <th>외부 이름 / 키</th>
              <th>팀원</th>
            </tr>
          </thead>
          <tbody>
            {accounts.mapped.map((m) => {
              const member = members.find((x) => x.member_id === m.member_id);
              return (
                <tr key={m.account_id}>
                  <td><span className="badge badge-muted">{m.provider}</span></td>
                  <td>{m.external_name ?? m.external_key}</td>
                  <td>{member?.display_name ?? `#${m.member_id}`}</td>
                </tr>
              );
            })}
          </tbody>
        </table>
      )}

      <h3>매핑 대기 목록 ({accounts.candidates.length})</h3>
      {accounts.candidates.length === 0 ? (
        <p className="muted">매핑 대기 중인 외부 계정이 없습니다.</p>
      ) : (
        <>
          <table className="table">
            <thead>
              <tr>
                <th>서비스</th>
                <th>이름 / 키</th>
                <th>힌트</th>
                <th>팀원 연결</th>
              </tr>
            </thead>
            <tbody>
              {accounts.candidates.map((c) => {
                const key = `${c.provider}:${c.external_key}`;
                return (
                  <tr key={key}>
                    <td><span className="badge badge-muted">{c.provider}</span></td>
                    <td>{c.external_name ?? c.external_key}</td>
                    <td className="muted">{c.hint ?? "-"}</td>
                    <td>
                      <select
                        value={picks[key] ?? ""}
                        onChange={(e) =>
                          setPicks((prev) => ({
                            ...prev,
                            [key]: Number(e.target.value),
                          }))
                        }
                      >
                        <option value="">-- 팀원 선택 --</option>
                        {selectableMembers.map((m) => (
                          <option key={m.member_id} value={m.member_id}>
                            {m.display_name}
                          </option>
                        ))}
                      </select>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
          <div style={{ marginTop: 12 }}>
            <button
              className="btn"
              disabled={saving || Object.values(picks).filter(Boolean).length === 0}
              onClick={handleSave}
            >
              {saving ? "저장 중..." : "선택한 매핑 저장"}
            </button>
          </div>
        </>
      )}
    </div>
  );
}
