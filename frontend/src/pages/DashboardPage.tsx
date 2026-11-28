import { useState } from "react";
import { useParams } from "react-router-dom";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, ApiError } from "../api/client";
import type { DashboardResponse, TeamDetail } from "../api/types";
import { DisclaimerBanner } from "../components/DisclaimerBanner";
import { ScoreTable } from "../components/ScoreTable";
import { AreaBarChart } from "../components/TrendChart";

export function DashboardPage() {
  const { id } = useParams();
  const teamId = Number(id);
  const qc = useQueryClient();
  const [mask, setMask] = useState(true);
  const [copied, setCopied] = useState(false);
  const [err, setErr] = useState<string | null>(null);

  const { data, isLoading } = useQuery({
    queryKey: ["dashboard", teamId, mask],
    queryFn: () => api.get<DashboardResponse>(`/teams/${teamId}/dashboard?mask=${mask}`),
  });

  const { data: team } = useQuery({
    queryKey: ["team", teamId],
    queryFn: () => api.get<TeamDetail>(`/teams/${teamId}`),
  });

  const recalcMut = useMutation({
    mutationFn: () => api.post(`/teams/${teamId}/scores/recalc`),
    onSuccess: () => {
      setErr(null);
      qc.invalidateQueries({ queryKey: ["dashboard", teamId] });
    },
    onError: (e) => setErr(e instanceof ApiError ? e.message : "재계산 실패"),
  });

  const inviteMut = useMutation({
    mutationFn: () => api.post<{ invite_code: string }>(`/teams/${teamId}/invite`),
    onSuccess: () => {
      setErr(null);
      setCopied(false);
      qc.invalidateQueries({ queryKey: ["team", teamId] });
    },
    onError: (e) => setErr(e instanceof ApiError ? e.message : "열람코드 발급 실패"),
  });

  const copyCode = async () => {
    const code = team?.settings.invite_code;
    if (!code) return;
    try {
      await navigator.clipboard.writeText(code);
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    } catch {
      // ignore clipboard errors on non-HTTPS
    }
  };

  if (isLoading || !data) {
    return <p className="muted">대시보드를 불러오는 중...</p>;
  }

  const isLeader = team?.my_role === "LEADER";
  const inviteCode = team?.settings.invite_code;

  return (
    <div>
      <div className="space-between" style={{ marginBottom: 14 }}>
        <div>
          <h2 style={{ margin: 0 }}>프로젝트 기여도 대시보드</h2>
          <span className="muted">
            계산일: {data.calc_date} · 팀 평균: <strong>{data.team_avg.toFixed(1)}점</strong> · 반영 비율 (대화{" "}
            {Math.round(data.weights.chat * 100)}% / 결과물 {Math.round(data.weights.deliverable * 100)}%)
          </span>
        </div>
        <div className="row">
          <label className="row" style={{ cursor: "pointer" }}>
            <input type="checkbox" checked={mask} onChange={(e) => setMask(e.target.checked)} />
            <span>이름 마스킹</span>
          </label>
          <button className="btn" onClick={() => recalcMut.mutate()} disabled={recalcMut.isPending}>
            {recalcMut.isPending ? "계산 중..." : "다시 계산"}
          </button>
        </div>
      </div>

      <DisclaimerBanner text={data.disclaimer} />
      {err && <div className="banner banner-error">{err}</div>}

      <div className="card">
        <h3>팀원별 점수 및 분류</h3>
        <ScoreTable teamId={teamId} members={data.members} />
      </div>

      <div className="grid-2">
        <div className="card">
          <h3>영역별 점수 비교 (대화 · 결과물)</h3>
          <AreaBarChart members={data.members} />
        </div>

        <div className="card" style={{ display: "flex", flexDirection: "column", justifyContent: "space-between" }}>
          <div>
            <h3>열람코드 공유</h3>
            <p className="muted">
              평가 결과를 다른 팀원이나 교수님과 함께 확인하고 싶을 때 아래 8자리 열람코드를 공유하세요.
              받은 사람은 <strong>내 프로젝트 → 초대 코드로 프로젝트 합류</strong>에 입력하면 바로 대시보드를 볼 수 있습니다.
            </p>
            <div
              style={{
                display: "flex",
                alignItems: "center",
                gap: 12,
                padding: "16px 18px",
                background: "#f8fafc",
                border: "1px dashed #cbd5e1",
                borderRadius: 10,
                marginTop: 14,
              }}
            >
              <code style={{ fontSize: 26, fontWeight: 800, letterSpacing: 2, color: "var(--text)" }}>
                {inviteCode ?? "미발급"}
              </code>
              {inviteCode && (
                <button className="btn btn-secondary btn-sm" onClick={copyCode}>
                  {copied ? "복사됨 ✓" : "복사"}
                </button>
              )}
            </div>
          </div>
          {isLeader && (
            <div style={{ marginTop: 16 }}>
              <button
                className="btn"
                onClick={() => inviteMut.mutate()}
                disabled={inviteMut.isPending}
              >
                {inviteMut.isPending
                  ? "발급 중..."
                  : inviteCode
                    ? "열람코드 재발급"
                    : "열람코드 발급하기"}
              </button>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
