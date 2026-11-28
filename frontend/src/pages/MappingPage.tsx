import { useState } from "react";
import { useParams } from "react-router-dom";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, ApiError } from "../api/client";
import type { AccountsResponse, CandidateAccount, TeamDetail } from "../api/types";
import { VisualAccountMapper } from "../components/VisualAccountMapper";

export function MappingPage() {
  const { id } = useParams();
  const teamId = Number(id);
  const qc = useQueryClient();
  const [msg, setMsg] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);

  const { data: team, isLoading: loadingTeam } = useQuery({
    queryKey: ["team", teamId],
    queryFn: () => api.get<TeamDetail>(`/teams/${teamId}`),
  });

  const { data: accounts, isLoading: loadingAccounts } = useQuery({
    queryKey: ["accounts", teamId],
    queryFn: () => api.get<AccountsResponse>(`/teams/${teamId}/accounts`),
  });

  const refreshAll = () => {
    qc.invalidateQueries({ queryKey: ["team", teamId] });
    qc.invalidateQueries({ queryKey: ["accounts", teamId] });
    qc.invalidateQueries({ queryKey: ["teams"] });
    qc.invalidateQueries({ queryKey: ["dashboard", teamId] });
  };

  const linkMut = useMutation({
    mutationFn: ({ candidate, memberId }: { candidate: CandidateAccount; memberId: number }) =>
      api.put(`/teams/${teamId}/accounts`, {
        links: [
          {
            provider: candidate.provider,
            external_key: candidate.external_key,
            external_name: candidate.external_name,
            member_id: memberId,
          },
        ],
      }),
    onSuccess: () => {
      setMsg("외부 계정을 연결하고 기여도 점수를 자동 갱신했습니다.");
      setErr(null);
      refreshAll();
    },
    onError: (e) => setErr(e instanceof ApiError ? e.message : "계정 연결 실패"),
  });

  const unlinkMut = useMutation({
    mutationFn: (accountId: number) => api.delete(`/teams/${teamId}/accounts/${accountId}`),
    onSuccess: () => {
      setMsg("연결을 해제하고 미연결 목록으로 되돌렸습니다.");
      setErr(null);
      refreshAll();
    },
    onError: (e) => setErr(e instanceof ApiError ? e.message : "연결 해제 실패"),
  });

  const addMemberMut = useMutation({
    mutationFn: (displayName: string) =>
      api.post<{ member_id: number }>(`/teams/${teamId}/members`, { display_name: displayName }),
    onSuccess: () => {
      setMsg("새 팀원을 추가했습니다.");
      setErr(null);
      refreshAll();
    },
    onError: (e) => setErr(e instanceof ApiError ? e.message : "팀원 추가 실패"),
  });

  const delMemberMut = useMutation({
    mutationFn: (memberId: number) => api.delete(`/teams/${teamId}/members/${memberId}`),
    onSuccess: () => {
      setMsg("팀원을 삭제했습니다.");
      setErr(null);
      refreshAll();
    },
    onError: (e) => setErr(e instanceof ApiError ? e.message : "팀원 삭제 실패"),
  });

  const createAndLinkMut = useMutation({
    mutationFn: async (candidate: CandidateAccount) => {
      const displayName = candidate.external_name?.trim() || candidate.external_key.slice(0, 20);
      const created = await api.post<{ member_id: number }>(`/teams/${teamId}/members`, {
        display_name: displayName,
      });
      await api.put(`/teams/${teamId}/accounts`, {
        links: [
          {
            provider: candidate.provider,
            external_key: candidate.external_key,
            external_name: candidate.external_name,
            member_id: created.member_id,
          },
        ],
      });
    },
    onSuccess: () => {
      setMsg("새 팀원을 생성하고 바로 연결했습니다.");
      setErr(null);
      refreshAll();
    },
    onError: (e) => setErr(e instanceof ApiError ? e.message : "생성 및 연결 실패"),
  });

  if (loadingTeam || loadingAccounts || !team || !accounts) {
    return <p className="muted">매핑 보드를 불러오는 중...</p>;
  }

  const busy =
    linkMut.isPending ||
    unlinkMut.isPending ||
    addMemberMut.isPending ||
    delMemberMut.isPending ||
    createAndLinkMut.isPending;

  return (
    <div>
      <div className="space-between" style={{ marginBottom: 12 }}>
        <div>
          <h2 style={{ margin: 0 }}>시각적 인물 매핑</h2>
          <p className="muted" style={{ margin: "4px 0 0" }}>
            카톡·디스코드·깃허브·드라이브에서 수집된 서로 다른 이름을 같은 사람 카드로 드래그하거나 클릭해 이어주세요.
          </p>
        </div>
      </div>

      {msg && <div className="banner banner-ok">{msg}</div>}
      {err && <div className="banner banner-error">{err}</div>}

      <VisualAccountMapper
        accounts={accounts}
        members={team.members}
        isLeader={team.my_role === "LEADER"}
        onLink={(candidate, memberId) => linkMut.mutate({ candidate, memberId })}
        onUnlink={(accountId) => unlinkMut.mutate(accountId)}
        onAddMember={(displayName) => addMemberMut.mutate(displayName)}
        onDeleteMember={(memberId) => delMemberMut.mutate(memberId)}
        onCreateAndLink={(candidate) => createAndLinkMut.mutate(candidate)}
        busy={busy}
      />
    </div>
  );
}
