import { Link, useParams } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { api } from "../api/client";
import type { EvidenceResponse } from "../api/types";
import { DisclaimerBanner } from "../components/DisclaimerBanner";
import { EvidenceList } from "../components/EvidenceList";

export function EvidencePage() {
  const { id, mid } = useParams();
  const teamId = Number(id);
  const memberId = Number(mid);

  const { data, isLoading } = useQuery({
    queryKey: ["evidence", teamId, memberId],
    queryFn: () =>
      api.get<EvidenceResponse>(`/teams/${teamId}/members/${memberId}/evidence`),
  });

  if (isLoading || !data) {
    return <p className="muted">근거 자료를 불러오는 중...</p>;
  }

  return (
    <div>
      <div className="space-between" style={{ marginBottom: 12 }}>
        <h2 style={{ margin: 0 }}>{data.display_name} — 개인 활동 근거</h2>
        <Link to={`/teams/${teamId}`} className="btn btn-secondary">
          ← 대시보드로 돌아가기
        </Link>
      </div>

      <DisclaimerBanner />

      <div className="card">
        <h3>영역별 점수 (0~100)</h3>
        <div className="row" style={{ gap: 24 }}>
          <div>대화: <strong>{data.areas.chat.toFixed(1)}</strong></div>
          <div>결과물 (코드·문서): <strong>{data.areas.deliverable.toFixed(1)}</strong></div>
        </div>
      </div>

      <div className="card">
        <EvidenceList evidence={data} />
      </div>
    </div>
  );
}
