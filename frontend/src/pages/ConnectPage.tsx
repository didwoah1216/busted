import { useState } from "react";
import { Link, useNavigate, useParams, useSearchParams } from "react-router-dom";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, ApiError } from "../api/client";
import type { DiscordChannel, SourceItem, TeamDetail } from "../api/types";

export function ConnectPage() {
  const { id } = useParams();
  const teamId = Number(id);
  const navigate = useNavigate();
  const [searchParams] = useSearchParams();
  const qc = useQueryClient();

  const [kakaoFile, setKakaoFile] = useState<File | null>(null);
  const [kakaoMode, setKakaoMode] = useState<"replace" | "new">("replace");
  const [kakaoSince, setKakaoSince] = useState("");
  const [kakaoUntil, setKakaoUntil] = useState("");
  const [selectedChannels, setSelectedChannels] = useState<string[]>([]);
  const [discordSince, setDiscordSince] = useState("");
  const [discordUntil, setDiscordUntil] = useState("");
  const [discordPasteText, setDiscordPasteText] = useState("");
  const [showDiscordPaste, setShowDiscordPaste] = useState(false);
  const [githubRepo, setGithubRepo] = useState("");
  const [driveFolderId, setDriveFolderId] = useState("");
  const [msg, setMsg] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);

  const discordStatus = searchParams.get("discord");
  const googleStatus = searchParams.get("google");

  const { data: team } = useQuery({
    queryKey: ["team", teamId],
    queryFn: () => api.get<TeamDetail>(`/teams/${teamId}`),
  });

  const { data: sources = [] } = useQuery({
    queryKey: ["sources", teamId],
    queryFn: () => api.get<SourceItem[]>(`/teams/${teamId}/sources`),
  });

  const { data: channels = [], refetch: refetchChannels } = useQuery({
    queryKey: ["discord-channels", teamId],
    queryFn: () => api.get<DiscordChannel[]>(`/teams/${teamId}/discord/channels`),
    enabled: Boolean(team?.settings.discord_guild_id),
    retry: false,
  });

  const kakaoMut = useMutation({
    mutationFn: () => {
      if (!kakaoFile) throw new Error("파일을 선택해 주세요");
      const fd = new FormData();
      fd.append("file", kakaoFile);
      fd.append("mode", kakaoMode);
      if (kakaoSince) fd.append("since", kakaoSince);
      if (kakaoUntil) fd.append("until", kakaoUntil);
      return api.upload<{ job_id: number }>(`/teams/${teamId}/kakao/upload`, fd);
    },
    onSuccess: (res) => {
      setMsg(`카카오톡 대화 파싱을 시작했습니다 (작업 #${res.job_id}).`);
      setErr(null);
      qc.invalidateQueries({ queryKey: ["sources", teamId] });
    },
    onError: (e) => setErr(e instanceof ApiError ? e.message : String(e)),
  });

  const discordFetchMut = useMutation({
    mutationFn: () =>
      api.post<{ job_ids: number[] }>(`/teams/${teamId}/discord/fetch`, {
        channel_ids: selectedChannels,
        mode: "FULL",
        since: discordSince || null,
        until: discordUntil || null,
      }),
    onSuccess: (res) => {
      setMsg(`디스코드 대화 수집을 시작했습니다 (${res.job_ids.length}개 채널).`);
      setErr(null);
      qc.invalidateQueries({ queryKey: ["sources", teamId] });
    },
    onError: (e) => setErr(e instanceof ApiError ? e.message : "디스코드 수집 실패"),
  });

  const discordPasteMut = useMutation({
    mutationFn: () =>
      api.post<{ job_id: number; parsed_count: number }>(`/teams/${teamId}/discord/paste`, {
        text: discordPasteText,
        since: discordSince || null,
        until: discordUntil || null,
      }),
    onSuccess: (res) => {
      setMsg(`디스코드 복붙 대화 ${res.parsed_count}건 분석을 시작했습니다 (작업 #${res.job_id}).`);
      setDiscordPasteText("");
      setShowDiscordPaste(false);
      setErr(null);
      qc.invalidateQueries({ queryKey: ["sources", teamId] });
    },
    onError: (e) => setErr(e instanceof ApiError ? e.message : "디스코드 붙여넣기 실패"),
  });

  const githubMut = useMutation({
    mutationFn: () =>
      api.post<{ job_id: number }>(`/teams/${teamId}/github/sync`, {
        repo: githubRepo || undefined,
        mode: "FULL",
      }),
    onSuccess: (res) => {
      setMsg(`GitHub 전체 커밋·PR·이슈 수집을 시작했습니다 (작업 #${res.job_id}).`);
      setErr(null);
      qc.invalidateQueries({ queryKey: ["sources", teamId] });
    },
    onError: (e) => setErr(e instanceof ApiError ? e.message : "GitHub 수집 실패"),
  });

  const driveMut = useMutation({
    mutationFn: () =>
      api.post<{ job_id: number }>(`/teams/${teamId}/drive/sync`, {
        folder_id: driveFolderId,
        mode: "FULL",
      }),
    onSuccess: (res) => {
      setMsg(`Google Drive 전체 활동 수집을 시작했습니다 (작업 #${res.job_id}).`);
      setErr(null);
      qc.invalidateQueries({ queryKey: ["sources", teamId] });
    },
    onError: (e) => setErr(e instanceof ApiError ? e.message : "Drive 수집 실패"),
  });

  const recalcMut = useMutation({
    mutationFn: () => api.post(`/teams/${teamId}/scores/recalc`),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: ["dashboard", teamId] });
      navigate(`/teams/${teamId}`);
    },
    onError: (e) => setErr(e instanceof ApiError ? e.message : "평가 계산 실패"),
  });

  const analyzeMut = useMutation({
    mutationFn: () => api.post<{ job_id: number }>(`/teams/${teamId}/chat/analyze`),
    onSuccess: (res) => {
      setMsg(`미분류/실패 대화 재분류 작업을 시작했습니다 (작업 #${res.job_id}).`);
      setErr(null);
    },
    onError: (e) => setErr(e instanceof ApiError ? e.message : "재분류 시작 실패"),
  });

  const deleteSourceMut = useMutation({
    mutationFn: (sid: number) => api.delete(`/teams/${teamId}/sources/${sid}`),
    onSuccess: () => {
      setMsg("데이터 소스를 삭제했습니다.");
      qc.invalidateQueries({ queryKey: ["sources", teamId] });
    },
    onError: (e) => setErr(e instanceof ApiError ? e.message : "삭제 실패"),
  });

  const handleDiscordInvite = async () => {
    try {
      const res = await api.get<{ url: string }>(`/discord/invite-url?team=${teamId}`);
      window.location.href = res.url;
    } catch (e) {
      setErr(e instanceof ApiError ? e.message : "초대 링크 생성 실패");
    }
  };

  const isLeader = team?.my_role === "LEADER";

  const hasKakao = sources.some((s) => s.provider === "KAKAO");
  const hasGithub = sources.some((s) => s.provider === "GITHUB");
  const hasDiscord = Boolean(team?.settings.discord_guild_id) || sources.some((s) => s.provider === "DISCORD");
  const hasDrive = sources.some((s) => s.provider === "GOOGLE_DRIVE");

  const kakaoCard = (
    <div className="card" key="kakao">
      <div className="space-between" style={{ marginBottom: 6 }}>
        <h3 style={{ margin: 0 }}>카카오톡 대화 파일</h3>
        <span className={`badge ${hasKakao ? "badge-contributor" : "badge-muted"}`}>
          {hasKakao ? "연결됨" : "미연결"}
        </span>
      </div>
      <p className="muted">안드로이드/아이폰/윈도우 .txt 또는 맥/PC .csv 파일 (최대 30MB)</p>
      <div className="field">
        <label>업로드 방식</label>
        <select value={kakaoMode} onChange={(e) => setKakaoMode(e.target.value as "replace" | "new")}>
          <option value="replace">기본 단톡방에 합치기 (중복 자동 제외)</option>
          <option value="new">별도 단톡방 소스로 추가</option>
        </select>
      </div>
      <div className="field">
        <label>수집 기간 (선택 — 비워두면 전체)</label>
        <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 8 }}>
          <input type="date" className="input" value={kakaoSince} onChange={(e) => setKakaoSince(e.target.value)} />
          <input type="date" className="input" value={kakaoUntil} onChange={(e) => setKakaoUntil(e.target.value)} />
        </div>
      </div>
      <div className="field">
        <input
          type="file"
          accept=".txt,.csv"
          onChange={(e) => setKakaoFile(e.target.files?.[0] ?? null)}
        />
      </div>
      <button
        className="btn"
        disabled={!kakaoFile || kakaoMut.isPending}
        onClick={() => kakaoMut.mutate()}
      >
        {kakaoMut.isPending ? "업로드 중..." : "카톡 파일 업로드"}
      </button>
    </div>
  );

  const githubCard = (
    <div className="card" key="github">
      <div className="space-between" style={{ marginBottom: 6 }}>
        <h3 style={{ margin: 0 }}>GitHub 저장소 링크</h3>
        <span className={`badge ${hasGithub ? "badge-contributor" : "badge-muted"}`}>
          {hasGithub ? "연결됨" : "미연결"}
        </span>
      </div>
      <p className="muted">전체 커밋·PR·리뷰·이슈 기록을 날짜 제한 없이 모두 불러옵니다.</p>
      <div className="field">
        <label>GitHub 링크 또는 owner/repo</label>
        <input
          className="input"
          placeholder="예: https://github.com/owner/repo 또는 owner/repo"
          value={githubRepo}
          onChange={(e) => setGithubRepo(e.target.value)}
        />
      </div>
      <button
        className="btn"
        disabled={!githubRepo.trim() || githubMut.isPending}
        onClick={() => githubMut.mutate()}
      >
        {githubMut.isPending ? "요청 중..." : "GitHub 전체 불러오기"}
      </button>
    </div>
  );

  const discordCard = (
    <div className="card" key="discord">
      <div className="space-between" style={{ marginBottom: 6 }}>
        <h3 style={{ margin: 0 }}>디스코드 봇 연결</h3>
        <span className={`badge ${hasDiscord ? "badge-contributor" : "badge-muted"}`}>
          {hasDiscord ? "연결됨" : "미연결"}
        </span>
      </div>
      <p className="muted">
        {team?.settings.discord_guild_id
          ? `연결된 서버 ID: ${team.settings.discord_guild_id}`
          : "봇을 초대하면 선택한 채널의 대화를 한 번에 가져옵니다."}
      </p>
      <div className="row" style={{ marginBottom: 12 }}>
        {isLeader && (
          <button className="btn btn-secondary" onClick={handleDiscordInvite}>
            🤖 디스코드 봇 추가
          </button>
        )}
        <button
          className="btn btn-secondary"
          disabled={Boolean(team?.settings.discord_guild_id)}
          title={team?.settings.discord_guild_id ? "디스코드 봇이 연결되어 있어 비활성화됨" : undefined}
          onClick={() => setShowDiscordPaste(true)}
        >
          📋 대화 직접 붙여넣기
        </button>
        {team?.settings.discord_guild_id && (
          <button className="btn btn-secondary btn-sm" onClick={() => refetchChannels()}>
            채널 새로고침
          </button>
        )}
      </div>
      {channels.length > 0 && (
        <div>
          <div style={{ maxHeight: 140, overflowY: "auto", marginBottom: 10 }}>
            {channels.map((ch) => (
              <label key={ch.channel_id} className="row" style={{ marginBottom: 4 }}>
                <input
                  type="checkbox"
                  checked={selectedChannels.includes(ch.channel_id)}
                  onChange={(e) =>
                    setSelectedChannels((prev) =>
                      e.target.checked
                        ? [...prev, ch.channel_id]
                        : prev.filter((x) => x !== ch.channel_id),
                    )
                  }
                />
                <span>#{ch.name}</span>
              </label>
            ))}
          </div>
          <div className="field">
            <label>수집 기간 (선택 — 비워두면 전체)</label>
            <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 8 }}>
              <input type="date" className="input" value={discordSince} onChange={(e) => setDiscordSince(e.target.value)} />
              <input type="date" className="input" value={discordUntil} onChange={(e) => setDiscordUntil(e.target.value)} />
            </div>
          </div>
          <button
            className="btn"
            disabled={selectedChannels.length === 0 || discordFetchMut.isPending}
            onClick={() => discordFetchMut.mutate()}
          >
            선택 채널 불러오기
          </button>
        </div>
      )}
    </div>
  );

  const driveCard = (
    <div className="card" key="drive">
      <div className="space-between" style={{ marginBottom: 6 }}>
        <h3 style={{ margin: 0 }}>Google Drive 폴더</h3>
        <span className={`badge ${hasDrive ? "badge-contributor" : "badge-muted"}`}>
          {hasDrive ? "연결됨" : "미연결"}
        </span>
      </div>
      <div className="row" style={{ marginBottom: 12 }}>
        <a className="btn btn-secondary" href={`/api/google/auth?team=${teamId}`}>
          구글 로그인 연결
        </a>
      </div>
      <div className="field">
        <label>공유 폴더 링크 또는 폴더 ID</label>
        <input
          className="input"
          placeholder="예: https://drive.google.com/drive/folders/..."
          value={driveFolderId}
          onChange={(e) => setDriveFolderId(e.target.value)}
        />
      </div>
      <button
        className="btn"
        disabled={!driveFolderId.trim() || driveMut.isPending}
        onClick={() => driveMut.mutate()}
      >
        드라이브 전체 불러오기
      </button>
    </div>
  );

  const connectedCards = [
    hasKakao ? kakaoCard : null,
    hasDiscord ? discordCard : null,
    hasGithub ? githubCard : null,
    hasDrive ? driveCard : null,
  ].filter(Boolean);

  const unconnectedCards = [
    !hasKakao ? kakaoCard : null,
    !hasDiscord ? discordCard : null,
    !hasGithub ? githubCard : null,
    !hasDrive ? driveCard : null,
  ].filter(Boolean);

  return (
    <div>
      <div className="space-between" style={{ marginBottom: 12 }}>
        <div>
          <h2 style={{ margin: 0 }}>프로젝트 자료 연결</h2>
          <p className="muted" style={{ margin: "4px 0 0" }}>
            연결된 자료는 위쪽에, 아직 연결되지 않은 자료는 아래쪽에 표시됩니다.
          </p>
        </div>
        <div className="row">
          <Link to={`/teams/${teamId}/mapping`} className="btn btn-secondary">
            1. 인물 매핑하기 →
          </Link>
          <button
            className="btn"
            onClick={() => recalcMut.mutate()}
            disabled={recalcMut.isPending}
          >
            {recalcMut.isPending ? "평가 계산 중..." : "2. 전체 자료로 한 번에 평가 →"}
          </button>
        </div>
      </div>

      {discordStatus === "ok" && <div className="banner banner-ok">디스코드 봇이 서버에 연결되었습니다! 아래에서 채널을 선택해 불러오세요.</div>}
      {discordStatus === "error" && <div className="banner banner-error">디스코드 봇 연결에 실패했습니다.</div>}
      {googleStatus === "ok" && <div className="banner banner-ok">구글 계정이 연결되었습니다!</div>}
      {googleStatus === "error" && <div className="banner banner-error">구글 계정 연결에 실패했습니다.</div>}
      {msg && (
        <div className="banner banner-ok">
          {msg} <Link to={`/teams/${teamId}/jobs`}>진행률 보기 →</Link>
        </div>
      )}
      {err && <div className="banner banner-error">{err}</div>}

      {/* 상단: 연결된 자료 목록 + 연결된 서비스 카드 */}
      <div className="card">
        <div className="space-between" style={{ marginBottom: 12 }}>
          <h3 style={{ margin: 0 }}>연결된 링크 · 자료 ({sources.length})</h3>
          {isLeader && sources.length > 0 && (
            <button className="btn btn-secondary btn-sm" onClick={() => analyzeMut.mutate()} disabled={analyzeMut.isPending}>
              LLM 미분류/실패 건 재분석
            </button>
          )}
        </div>
        {sources.length === 0 ? (
          <p className="muted" style={{ marginBottom: 0 }}>아직 연결된 자료가 없습니다. 아래에서 자료를 연결해 주세요.</p>
        ) : (
          <table className="table">
            <thead>
              <tr>
                <th>서비스</th>
                <th>이름 / 링크</th>
                <th>수집 상태</th>
                <th>관리</th>
              </tr>
            </thead>
            <tbody>
              {sources.map((s) => (
                <tr key={s.source_id}>
                  <td><span className="badge badge-contributor">{s.provider}</span></td>
                  <td><strong>{s.display_name ?? s.external_ref}</strong></td>
                  <td className="muted">
                    {s.last_job ? `#${s.last_job.job_id} ${s.last_job.status} (${s.last_job.fetched_count.toLocaleString()}건)` : "-"}
                  </td>
                  <td>
                    {isLeader && (
                      <button
                        className="btn btn-danger btn-sm"
                        onClick={() => {
                          if (confirm("이 자료와 수집된 데이터를 삭제할까요?")) {
                            deleteSourceMut.mutate(s.source_id);
                          }
                        }}
                      >
                        삭제
                      </button>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>

      {connectedCards.length > 0 && (
        <div style={{ marginBottom: 24 }}>
          <h3 style={{ margin: "0 0 10px" }}>연결된 서비스 ({connectedCards.length})</h3>
          <div className="grid-2-fixed">{connectedCards}</div>
        </div>
      )}

      {/* 하단: 미연결 자료 */}
      {unconnectedCards.length > 0 && (
        <div style={{ paddingTop: 12, borderTop: "1px solid var(--border)" }}>
          <h3 style={{ margin: "0 0 10px", color: "var(--muted)" }}>
            미연결 자료 ({unconnectedCards.length})
          </h3>
          <div className="grid-2-fixed">{unconnectedCards}</div>
        </div>
      )}

      {showDiscordPaste && (
        <div
          className="submodal-backdrop"
          onClick={(e) => e.target === e.currentTarget && setShowDiscordPaste(false)}
        >
          <div className="submodal-card">
            <div className="modal-header" style={{ padding: "14px 18px" }}>
              <h4 style={{ margin: 0 }}>디스코드 대화 직접 붙여넣기</h4>
              <button
                className="btn btn-secondary btn-sm"
                onClick={() => setShowDiscordPaste(false)}
              >
                ✕
              </button>
            </div>
            <div style={{ padding: "16px 18px" }}>
              <div className="field">
                <label>복사한 대화 붙여넣기 (Ctrl+V)</label>
                <textarea
                  className="input"
                  autoFocus
                  rows={7}
                  placeholder={"홍길동 — 2026-11-19 오후 5:36\nERD 초안 올렸어요"}
                  value={discordPasteText}
                  onChange={(e) => setDiscordPasteText(e.target.value)}
                />
              </div>
              <div className="field" style={{ marginBottom: 0 }}>
                <label>수집 기간 (선택 — 비워두면 전체)</label>
                <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 8 }}>
                  <input type="date" className="input" value={discordSince} onChange={(e) => setDiscordSince(e.target.value)} />
                  <input type="date" className="input" value={discordUntil} onChange={(e) => setDiscordUntil(e.target.value)} />
                </div>
              </div>
            </div>
            <div className="modal-footer" style={{ padding: "12px 18px" }}>
              <button
                className="btn btn-secondary btn-sm"
                onClick={() => setShowDiscordPaste(false)}
              >
                취소
              </button>
              <button
                className="btn btn-sm"
                disabled={!discordPasteText.trim() || discordPasteMut.isPending}
                onClick={() => discordPasteMut.mutate()}
              >
                {discordPasteMut.isPending ? "분석 중..." : "붙여넣은 대화 분석하기"}
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
