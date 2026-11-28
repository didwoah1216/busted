import { useState } from "react";
import type { EvidenceResponse } from "../api/types";

export function EvidenceList({ evidence }: { evidence: EvidenceResponse }) {
  const [tab, setTab] = useState<"git" | "chat" | "drive">("git");

  return (
    <div>
      <div className="nav-tabs">
        <button
          className="btn btn-secondary"
          style={{ borderColor: tab === "git" ? "var(--primary)" : undefined }}
          onClick={() => setTab("git")}
        >
          코드 ({evidence.git.commits.length})
        </button>
        <button
          className="btn btn-secondary"
          style={{ borderColor: tab === "chat" ? "var(--primary)" : undefined }}
          onClick={() => setTab("chat")}
        >
          대화 요약 ({evidence.chat.summaries.length})
        </button>
        <button
          className="btn btn-secondary"
          style={{ borderColor: tab === "drive" ? "var(--primary)" : undefined }}
          onClick={() => setTab("drive")}
        >
          드라이브 ({evidence.drive.activities.length})
        </button>
      </div>

      {tab === "git" && (
        <table className="table">
          <thead>
            <tr>
              <th>SHA</th>
              <th>시각</th>
              <th>메시지</th>
              <th>변경</th>
              <th>상태</th>
            </tr>
          </thead>
          <tbody>
            {evidence.git.commits.length === 0 ? (
              <tr><td colSpan={5} className="muted">수집된 커밋이 없습니다.</td></tr>
            ) : (
              evidence.git.commits.map((c) => (
                <tr key={c.sha + c.at}>
                  <td><code>{c.sha}</code></td>
                  <td className="muted">{c.at.slice(0, 16).replace("T", " ")}</td>
                  <td>{c.message}</td>
                  <td>+{c.added} / -{c.deleted}</td>
                  <td>
                    {c.excluded ? (
                      <span className="badge badge-passive">제외 ({c.exclude_reason})</span>
                    ) : (
                      <span className="badge badge-contributor">반영</span>
                    )}
                  </td>
                </tr>
              ))
            )}
          </tbody>
        </table>
      )}

      {tab === "chat" && (
        <div>
          <div className="row" style={{ marginBottom: 14 }}>
            {Object.entries(evidence.chat.by_category).map(([cat, cnt]) => (
              <span key={cat} className="badge badge-muted">
                {cat}: {cnt}건
              </span>
            ))}
            <span className="muted">
              평균 응답: {evidence.chat.avg_reply_min !== null ? `${evidence.chat.avg_reply_min}분` : "-"} / 미응답: {evidence.chat.unanswered}건
            </span>
          </div>
          {evidence.chat.summaries.length === 0 ? (
            <p className="muted">아직 생성된 주간 대화 요약이 없습니다. (원문 메시지는 개인정보 보호를 위해 표시하지 않습니다.)</p>
          ) : (
            evidence.chat.summaries.map((s) => (
              <div key={s.week_start} className="card" style={{ padding: 12 }}>
                <strong>{s.week_start} 주간 요약</strong>
                <p style={{ margin: "6px 0 0" }}>{s.text}</p>
              </div>
            ))
          )}
        </div>
      )}

      {tab === "drive" && (
        <table className="table">
          <thead>
            <tr>
              <th>시각</th>
              <th>활동</th>
              <th>파일명</th>
            </tr>
          </thead>
          <tbody>
            {evidence.drive.activities.length === 0 ? (
              <tr><td colSpan={3} className="muted">수집된 드라이브 활동이 없습니다.</td></tr>
            ) : (
              evidence.drive.activities.map((a, idx) => (
                <tr key={idx}>
                  <td className="muted">{a.at.slice(0, 16).replace("T", " ")}</td>
                  <td><span className="badge badge-muted">{a.action}</span></td>
                  <td>{a.title}</td>
                </tr>
              ))
            )}
          </tbody>
        </table>
      )}
    </div>
  );
}
