import { useState } from "react";
import { Link, useNavigate } from "react-router-dom";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, ApiError } from "../api/client";
import type { TeamListItem } from "../api/types";

export function TeamsPage() {
  const qc = useQueryClient();
  const navigate = useNavigate();
  const [inviteCode, setInviteCode] = useState("");
  const [err, setErr] = useState<string | null>(null);

  const { data: teams = [], isLoading } = useQuery({
    queryKey: ["teams"],
    queryFn: () => api.get<TeamListItem[]>("/teams"),
  });

  const joinMut = useMutation({
    mutationFn: () =>
      api.post<{ team_id: number }>("/teams/join", { invite_code: inviteCode }),
    onSuccess: (res) => {
      qc.invalidateQueries({ queryKey: ["teams"] });
      navigate(`/teams/${res.team_id}`);
    },
    onError: (e) => setErr(e instanceof ApiError ? e.message : "프로젝트 참여 실패"),
  });

  return (
    <div>
      <h2>내 프로젝트 개요</h2>
      <p className="muted">
        좌측 사이드바에서 <strong>+ 새 프로젝트</strong>를 만들어 여러 프로젝트의 기여도를 한 계정에서 관리할 수 있습니다.
        한 명만 데이터(카톡·디스코드·깃허브·드라이브)를 연결하고 <strong>인물 매핑</strong>에서 같은 사람끼리 이어주면 바로 기여도 평가가 완료됩니다.
      </p>

      {err && <div className="banner banner-error">{err}</div>}

      <div className="card">
        <h3>진행 중인 프로젝트 ({teams.length})</h3>
        {isLoading ? (
          <p className="muted">불러오는 중...</p>
        ) : teams.length === 0 ? (
          <p className="muted">좌측 바의 "+ 새 프로젝트" 버튼을 눌러 첫 프로젝트를 만들어 보세요.</p>
        ) : (
          <div className="person-grid">
            {teams.map((t) => (
              <div key={t.team_id} className="person-card">
                <div className="space-between">
                  <strong>{t.name}</strong>
                  <span className="badge badge-muted">{t.member_count}명</span>
                </div>
                <div className="muted" style={{ margin: "4px 0 12px" }}>
                  {t.course_code ?? "과목/태그 없음"}
                </div>
                <div className="row">
                  <Link to={`/teams/${t.team_id}`} className="btn btn-sm">
                    대시보드
                  </Link>
                  <Link to={`/teams/${t.team_id}/connect`} className="btn btn-secondary btn-sm">
                    데이터 연결
                  </Link>
                  <Link to={`/teams/${t.team_id}/mapping`} className="btn btn-secondary btn-sm">
                    인물 매핑
                  </Link>
                </div>
              </div>
            ))}
          </div>
        )}
      </div>

      <div className="card" style={{ maxWidth: 460 }}>
        <h3>초대 코드로 프로젝트 합류 (선택)</h3>
        <form
          className="row"
          onSubmit={(e) => {
            e.preventDefault();
            setErr(null);
            joinMut.mutate();
          }}
        >
          <input
            className="input"
            style={{ flex: 1 }}
            required
            placeholder="8자리 초대 코드 입력"
            value={inviteCode}
            onChange={(e) => setInviteCode(e.target.value)}
          />
          <button className="btn btn-secondary" disabled={joinMut.isPending}>
            참여
          </button>
        </form>
      </div>
    </div>
  );
}
