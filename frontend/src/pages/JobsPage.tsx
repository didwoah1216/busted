import { useParams } from "react-router-dom";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "../api/client";
import type { JobInfo } from "../api/types";
import { JobProgress } from "../components/JobProgress";

export function JobsPage() {
  const { id } = useParams();
  const teamId = Number(id);
  const qc = useQueryClient();

  const { data: jobs = [], isLoading } = useQuery({
    queryKey: ["jobs", teamId],
    queryFn: () => api.get<JobInfo[]>(`/teams/${teamId}/jobs?limit=30`),
    refetchInterval: (query) => {
      const list = query.state.data;
      if (list?.some((j) => j.status === "QUEUED" || j.status === "RUNNING")) {
        return 2000;
      }
      return false;
    },
  });

  const cancelMut = useMutation({
    mutationFn: (jobId: number) => api.post(`/jobs/${jobId}/cancel`),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: ["jobs", teamId] });
    },
  });

  return (
    <div>
      <h2>수집 진행 상황</h2>
      <p className="muted">실행 중인 작업이 있으면 2초마다 자동으로 갱신됩니다.</p>
      {isLoading ? (
        <p className="muted">불러오는 중...</p>
      ) : jobs.length === 0 ? (
        <div className="card">
          <p className="muted">아직 실행된 수집 작업이 없습니다.</p>
        </div>
      ) : (
        jobs.map((job) => (
          <JobProgress
            key={job.job_id}
            job={job}
            onCancel={(jid) => cancelMut.mutate(jid)}
            cancelling={cancelMut.isPending}
          />
        ))
      )}
    </div>
  );
}
