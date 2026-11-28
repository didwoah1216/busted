import {
  Bar,
  BarChart,
  CartesianGrid,
  Legend,
  ResponsiveContainer,
  Tooltip,
  XAxis,
  YAxis,
} from "recharts";
import type { DashboardMember } from "../api/types";

export function AreaBarChart({ members }: { members: DashboardMember[] }) {
  const data = members.map((m) => ({
    name: m.display_name,
    대화: m.areas.chat,
    "결과물 (코드·문서)": m.areas.deliverable,
  }));

  return (
    <div style={{ width: "100%", height: 280 }}>
      <ResponsiveContainer>
        <BarChart data={data}>
          <CartesianGrid strokeDasharray="3 3" />
          <XAxis dataKey="name" />
          <YAxis domain={[0, 100]} />
          <Tooltip />
          <Legend />
          <Bar dataKey="대화" fill="#2563eb" radius={[4, 4, 0, 0]} />
          <Bar dataKey="결과물 (코드·문서)" fill="#16a34a" radius={[4, 4, 0, 0]} />
        </BarChart>
      </ResponsiveContainer>
    </div>
  );
}
