import type { JobInfo } from "../api/types";

const STATUS_CLASS: Record<string, string> = {
  QUEUED: "badge-muted",
  RUNNING: "badge-leader",
  DONE: "badge-contributor",
  FAILED: "badge-freerider",
};

export function JobProgress({
  job,
  onCancel,
  cancelling,
}: {
  job: JobInfo;
  onCancel?: (jobId: number) => void;
  cancelling?: boolean;
}) {
  const isActive = job.status === "QUEUED" || job.status === "RUNNING";

  return (
    <div className="card" style={{ marginBottom: 10, padding: 14 }}>
      <div className="space-between">
        <div className="row">
          <strong>#{job.job_id}</strong>
          <span className="badge badge-muted">{job.provider}</span>
          <span className={`badge ${STATUS_CLASS[job.status] ?? "badge-muted"}`}>
            {job.status}
          </span>
        </div>
        <div className="row">
          <div>
            <strong>{job.fetched_count.toLocaleString()}건</strong> 처리
            {job.failed_lines > 0 && (
              <span className="muted"> (파싱 실패 {job.failed_lines}줄)</span>
            )}
          </div>
          {isActive && onCancel && (
            <button
              className="btn btn-danger btn-sm"
              disabled={cancelling}
              onClick={() => onCancel(job.job_id)}
            >
              중단
            </button>
          )}
        </div>
      </div>
      {job.message && (
        <div
          className={`banner ${
            job.status === "FAILED"
              ? "banner-error"
              : job.status === "RUNNING"
                ? "banner-info"
                : "banner-warn"
          }`}
          style={{ marginTop: 10, marginBottom: 0 }}
        >
          {job.message}
        </div>
      )}
      <div className="muted" style={{ marginTop: 6 }}>
        시작: {job.started_at ?? "-"} / 종료: {job.finished_at ?? "-"}
      </div>
    </div>
  );
}
