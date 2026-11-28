import { Link } from "react-router-dom";
import type { DashboardMember } from "../api/types";
import { RoleBadge } from "./RoleBadge";

export function ScoreTable({
  teamId,
  members,
}: {
  teamId: number;
  members: DashboardMember[];
}) {
  return (
    <div style={{ overflowX: "auto" }}>
      <table className="table">
        <thead>
          <tr>
            <th>순위</th>
            <th>팀원</th>
            <th>총점</th>
            <th>평균 대비</th>
            <th>분류</th>
            <th>대화</th>
            <th>결과물 (코드·문서)</th>
            <th>근거</th>
          </tr>
        </thead>
        <tbody>
          {members.map((m) => (
            <tr key={m.member_id}>
              <td>{m.rank}</td>
              <td><strong>{m.display_name}</strong></td>
              <td>{m.total.toFixed(1)}</td>
              <td>{m.ratio_to_avg.toFixed(1)}%</td>
              <td><RoleBadge label={m.label} /></td>
              <td>{m.areas.chat.toFixed(1)}</td>
              <td>{m.areas.deliverable.toFixed(1)}</td>
              <td>
                <Link to={`/teams/${teamId}/members/${m.member_id}`}>근거 보기</Link>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
