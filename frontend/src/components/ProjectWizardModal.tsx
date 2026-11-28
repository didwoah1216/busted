import { useEffect, useRef, useState } from "react";
import { useNavigate } from "react-router-dom";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, ApiError } from "../api/client";
import type { DiscordChannel, TeamDetail } from "../api/types";

export type WizardStep = 0 | 1 | 2 | 3 | 4;
type StepStatusMap = Partial<Record<1 | 2 | 3 | 4, "done" | "skipped">>;

const WIZARD_STORAGE_KEY = "busted_wizard_state";

export function loadSavedWizard(): { teamId: number; step: WizardStep; stepStatus?: StepStatusMap } | null {
  try {
    const raw = localStorage.getItem(WIZARD_STORAGE_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw);
    if (typeof parsed?.teamId === "number" && typeof parsed?.step === "number") {
      return parsed;
    }
  } catch {
    // ignore
  }
  return null;
}

export function clearSavedWizard() {
  try {
    localStorage.removeItem(WIZARD_STORAGE_KEY);
  } catch {
    // ignore
  }
}

export function ProjectWizardModal({
  initialTeamId = null,
  initialStep = 0,
  onClose,
}: {
  initialTeamId?: number | null;
  initialStep?: WizardStep;
  onClose: () => void;
}) {
  const navigate = useNavigate();
  const qc = useQueryClient();
  const fileInputRef = useRef<HTMLInputElement | null>(null);

  const [step, setStep] = useState<WizardStep>(initialStep);
  const [teamId, setTeamId] = useState<number | null>(initialTeamId);
  const [stepStatus, setStepStatus] = useState<StepStatusMap>(
    () => loadSavedWizard()?.stepStatus ?? {},
  );
  const [projectName, setProjectName] = useState("");
  const [err, setErr] = useState<string | null>(null);
  const [info, setInfo] = useState<string | null>(null);

  // Step 1: Kakao
  const [kakaoFile, setKakaoFile] = useState<File | null>(null);
  const [dragging, setDragging] = useState(false);
  const [kakaoSince, setKakaoSince] = useState("");
  const [kakaoUntil, setKakaoUntil] = useState("");

  // Step 2: Discord
  const [selectedChannels, setSelectedChannels] = useState<string[]>([]);
  const [discordSince, setDiscordSince] = useState("");
  const [discordUntil, setDiscordUntil] = useState("");
  const [pasteModalOpen, setPasteModalOpen] = useState(false);
  const [discordPasteText, setDiscordPasteText] = useState("");
  const [draftPasteText, setDraftPasteText] = useState("");
  const [draftPasteSince, setDraftPasteSince] = useState("");
  const [draftPasteUntil, setDraftPasteUntil] = useState("");

  // Step 3: Drive
  const [driveFolder, setDriveFolder] = useState("");

  // Step 4: GitHub
  const [githubRepo, setGithubRepo] = useState("");

  useEffect(() => {
    if (teamId && step >= 1) {
      try {
        localStorage.setItem(
          WIZARD_STORAGE_KEY,
          JSON.stringify({ teamId, step, stepStatus }),
        );
      } catch {
        // ignore
      }
    }
  }, [teamId, step, stepStatus]);

  const { data: team } = useQuery({
    queryKey: ["team", teamId],
    queryFn: () => api.get<TeamDetail>(`/teams/${teamId}`),
    enabled: Boolean(teamId) && step >= 2,
  });

  const { data: channels = [], refetch: refetchChannels } = useQuery({
    queryKey: ["discord-channels", teamId],
    queryFn: () => api.get<DiscordChannel[]>(`/teams/${teamId}/discord/channels`),
    enabled: Boolean(teamId) && step === 2 && Boolean(team?.settings.discord_guild_id),
    retry: false,
  });

  const createProjectMut = useMutation({
    mutationFn: () =>
      api.post<{ team_id: number }>("/teams", {
        name: projectName.trim(),
        course_code: null,
      }),
    onSuccess: (res) => {
      setTeamId(res.team_id);
      setErr(null);
      qc.invalidateQueries({ queryKey: ["teams"] });
      setStep(1);
    },
    onError: (e) => setErr(e instanceof ApiError ? e.message : "프로젝트 생성에 실패했습니다"),
  });

  const kakaoUploadMut = useMutation({
    mutationFn: () => {
      if (!teamId || !kakaoFile) return Promise.resolve(null);
      const fd = new FormData();
      fd.append("file", kakaoFile);
      fd.append("mode", "replace");
      if (kakaoSince) fd.append("since", kakaoSince);
      if (kakaoUntil) fd.append("until", kakaoUntil);
      return api.upload<{ job_id: number }>(`/teams/${teamId}/kakao/upload`, fd);
    },
    onSuccess: () => {
      setErr(null);
      setInfo(null);
      setStepStatus((prev) => ({ ...prev, 1: "done" }));
      qc.invalidateQueries({ queryKey: ["sources", teamId] });
      setStep(2);
    },
    onError: (e) => setErr(e instanceof ApiError ? e.message : "카카오톡 파일 업로드 실패"),
  });

  const discordFetchMut = useMutation({
    mutationFn: () => {
      if (!teamId || selectedChannels.length === 0) return Promise.resolve(null);
      return api.post<{ job_ids: number[] }>(`/teams/${teamId}/discord/fetch`, {
        channel_ids: selectedChannels,
        mode: "FULL",
        since: discordSince || null,
        until: discordUntil || null,
      });
    },
    onSuccess: () => {
      setErr(null);
      setInfo(null);
      setStepStatus((prev) => ({ ...prev, 2: "done" }));
      qc.invalidateQueries({ queryKey: ["sources", teamId] });
      setStep(3);
    },
    onError: (e) => setErr(e instanceof ApiError ? e.message : "디스코드 수집 시작 실패"),
  });

  const discordPasteMut = useMutation({
    mutationFn: () => {
      if (!teamId || !discordPasteText.trim()) return Promise.resolve(null);
      return api.post<{ job_id: number }>(`/teams/${teamId}/discord/paste`, {
        text: discordPasteText,
        since: discordSince || null,
        until: discordUntil || null,
      });
    },
    onSuccess: () => {
      setErr(null);
      setInfo(null);
      setStepStatus((prev) => ({ ...prev, 2: "done" }));
      qc.invalidateQueries({ queryKey: ["sources", teamId] });
      setStep(3);
    },
    onError: (e) => setErr(e instanceof ApiError ? e.message : "디스코드 붙여넣기 파싱 실패"),
  });

  const driveSyncMut = useMutation({
    mutationFn: () => {
      if (!teamId || !driveFolder.trim()) return Promise.resolve(null);
      return api.post<{ job_id: number }>(`/teams/${teamId}/drive/sync`, {
        folder_id: driveFolder.trim(),
        mode: "FULL",
      });
    },
    onSuccess: () => {
      setErr(null);
      setInfo(null);
      setStepStatus((prev) => ({ ...prev, 3: "done" }));
      qc.invalidateQueries({ queryKey: ["sources", teamId] });
      setStep(4);
    },
    onError: (e) => setErr(e instanceof ApiError ? e.message : "드라이브 수집 실패"),
  });

  const githubSyncMut = useMutation({
    mutationFn: () => {
      if (!teamId || !githubRepo.trim()) return Promise.resolve(null);
      return api.post<{ job_id: number }>(`/teams/${teamId}/github/sync`, {
        repo: githubRepo.trim(),
        mode: "FULL",
      });
    },
    onSuccess: () => {
      finishWizard();
    },
    onError: (e) => setErr(e instanceof ApiError ? e.message : "GitHub 수집 실패"),
  });

  const finishWizard = () => {
    clearSavedWizard();
    if (teamId) {
      qc.invalidateQueries({ queryKey: ["sources", teamId] });
      qc.invalidateQueries({ queryKey: ["jobs", teamId] });
      navigate(`/teams/${teamId}/mapping`);
    }
    onClose();
  };

  const handleClose = () => {
    clearSavedWizard();
    if (teamId) {
      navigate(`/teams/${teamId}`);
    }
    onClose();
  };

  const handleDiscordInvite = async () => {
    if (!teamId) return;
    setErr(null);
    try {
      localStorage.setItem(
        WIZARD_STORAGE_KEY,
        JSON.stringify({ teamId, step: 2, stepStatus }),
      );
      const res = await api.get<{ url: string }>(`/discord/invite-url?team=${teamId}`);
      window.location.href = res.url;
    } catch (e) {
      setErr(e instanceof ApiError ? e.message : "디스코드 초대 링크 생성 실패");
    }
  };

  const handleGoogleAuth = () => {
    if (!teamId) return;
    localStorage.setItem(
      WIZARD_STORAGE_KEY,
      JSON.stringify({ teamId, step: 3, stepStatus }),
    );
    window.location.href = `/api/google/auth?team=${teamId}`;
  };

  const busy =
    createProjectMut.isPending ||
    kakaoUploadMut.isPending ||
    discordFetchMut.isPending ||
    discordPasteMut.isPending ||
    driveSyncMut.isPending ||
    githubSyncMut.isPending;

  const hasDiscordBot = Boolean(team?.settings.discord_guild_id);

  const canProceed =
    (step === 1 && Boolean(kakaoFile)) ||
    (step === 2 &&
      (hasDiscordBot
        ? selectedChannels.length > 0
        : Boolean(discordPasteText.trim()))) ||
    (step === 3 && Boolean(driveFolder.trim())) ||
    (step === 4 && Boolean(githubRepo.trim()));

  const stepLabels = ["1. 카카오톡", "2. 디스코드", "3. 드라이브", "4. GitHub"];

  return (
    <div className="modal-backdrop" onClick={(e) => e.target === e.currentTarget && handleClose()}>
      <div className="modal-card">
        <div className="modal-header">
          <h3 style={{ margin: 0 }}>
            {step === 0 && "새 프로젝트 만들기"}
            {step === 1 && "프로젝트 단톡방이 있나요?"}
            {step === 2 && "디스코드 서버를 사용했나요?"}
            {step === 3 && "구글 드라이브를 사용했나요?"}
            {step === 4 && "GitHub 저장소가 있나요?"}
          </h3>
          <button
            className="btn btn-secondary btn-sm"
            onClick={handleClose}
            style={{ padding: "4px 8px" }}
          >
            ✕
          </button>
        </div>

        <div className="modal-body">
          {step >= 1 && (
            <div className="wizard-steps">
              {stepLabels.map((label, idx) => {
                const sNum = (idx + 1) as 1 | 2 | 3 | 4;
                const st = stepStatus[sNum];
                const cls = step === sNum ? "active" : st === "done" ? "done" : st === "skipped" ? "skipped" : "";
                return (
                  <div key={label} className={`wizard-step-pill ${cls}`}>
                    {label}
                  </div>
                );
              })}
            </div>
          )}

          {err && <div className="banner banner-error">{err}</div>}
          {info && <div className="banner banner-ok">{info}</div>}

          {/* STEP 0: 프로젝트 이름 입력 */}
          {step === 0 && (
            <form
              id="create-project-form"
              onSubmit={(e) => {
                e.preventDefault();
                if (!projectName.trim()) return;
                createProjectMut.mutate();
              }}
            >
              <p className="muted" style={{ marginTop: 0 }}>
                평가할 팀 프로젝트 이름을 입력해 주세요. 생성 후 대화·문서·코드 자료를 순서대로 간편하게 연결할 수 있습니다.
              </p>
              <div className="field">
                <label>프로젝트 이름</label>
                <input
                  className="input"
                  autoFocus
                  required
                  maxLength={100}
                  placeholder="예: 데이터베이스 B2 팀플"
                  value={projectName}
                  onChange={(e) => setProjectName(e.target.value)}
                />
              </div>
            </form>
          )}

          {/* STEP 1: 카카오톡 */}
          {step === 1 && (
            <div>
              <input
                ref={fileInputRef}
                type="file"
                accept=".txt,.csv"
                style={{ display: "none" }}
                onChange={(e) => {
                  const f = e.target.files?.[0];
                  if (f) setKakaoFile(f);
                }}
              />
              <div
                className={`dropzone ${dragging ? "dragging" : ""}`}
                onClick={() => fileInputRef.current?.click()}
                onDragOver={(e) => {
                  e.preventDefault();
                  setDragging(true);
                }}
                onDragLeave={() => setDragging(false)}
                onDrop={(e) => {
                  e.preventDefault();
                  setDragging(false);
                  const f = e.dataTransfer.files?.[0];
                  if (f) setKakaoFile(f);
                }}
              >
                {kakaoFile ? (
                  <div>
                    <div style={{ fontSize: 28, marginBottom: 6 }}>📄</div>
                    <div style={{ fontWeight: 700, fontSize: 15 }}>{kakaoFile.name}</div>
                    <div className="muted">
                      {(kakaoFile.size / 1024).toFixed(1)} KB · 클릭하거나 다른 파일을 끌어다 놓아 변경
                    </div>
                  </div>
                ) : (
                  <div>
                    <div style={{ fontSize: 30, marginBottom: 6 }}>💬</div>
                    <div style={{ fontWeight: 700, marginBottom: 4 }}>
                      카카오톡 대화 내보내기 파일(.txt / .csv)을 여기에 끌어다 놓으세요
                    </div>
                    <div className="muted">또는 클릭해서 파일 선택 (최대 30MB)</div>
                  </div>
                )}
              </div>

              <div className="field">
                <label>수집 기간 (선택 — 비워두면 파일 전체)</label>
                <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 8 }}>
                  <input
                    type="date"
                    className="input"
                    value={kakaoSince}
                    onChange={(e) => setKakaoSince(e.target.value)}
                  />
                  <input
                    type="date"
                    className="input"
                    value={kakaoUntil}
                    onChange={(e) => setKakaoUntil(e.target.value)}
                  />
                </div>
              </div>

              <div className="guide-box">
                <h4>카카오톡 대화 내보내기 하는 법</h4>
                <ol className="guide-list">
                  <li>
                    프로젝트 팀 단톡방에 들어가 오른쪽 상단 <strong>메뉴(≡)</strong> 버튼을 누릅니다.
                  </li>
                  <li>
                    아래쪽 <strong>설정(톱니바퀴)</strong> → <strong>대화 내용 내보내기</strong>를 선택합니다.
                  </li>
                  <li>
                    모바일은 <strong>텍스트 메시지만 보내기</strong>를 선택하고, PC(윈도우/맥)는{" "}
                    <strong>.txt</strong> 또는 <strong>.csv</strong> 파일로 저장합니다.
                  </li>
                  <li>
                    저장된 <code>.txt</code>(또는 <code>.csv</code>) 파일을 위 점선 영역에 끌어다 놓은 뒤{" "}
                    <strong>다음</strong> 버튼을 눌러주세요.
                  </li>
                </ol>
              </div>
            </div>
          )}

          {/* STEP 2: 디스코드 */}
          {step === 2 && (
            <div>
              <div className="row" style={{ marginBottom: 12 }}>
                <button className="btn" onClick={handleDiscordInvite} disabled={busy}>
                  🤖 디스코드 봇 추가
                </button>
                <button
                  className="btn btn-secondary"
                  disabled={busy || hasDiscordBot}
                  title={hasDiscordBot ? "디스코드 봇이 연결되어 있어 비활성화됨" : undefined}
                  onClick={() => {
                    setDraftPasteText(discordPasteText);
                    setDraftPasteSince(discordSince);
                    setDraftPasteUntil(discordUntil);
                    setPasteModalOpen(true);
                  }}
                >
                  📋 대화 직접 붙여넣기
                </button>
              </div>

              {!hasDiscordBot && discordPasteText.trim() && (
                <div className="banner banner-ok space-between">
                  <span>
                    ✅ 디스코드 복붙 대화 준비됨 ({discordPasteText.trim().split("\n").length}줄
                    {discordSince || discordUntil ? ` · ${discordSince || "처음"}~${discordUntil || "끝"}` : ""})
                  </span>
                  <button
                    className="btn btn-secondary btn-sm"
                    onClick={() => {
                      setDraftPasteText(discordPasteText);
                      setDraftPasteSince(discordSince);
                      setDraftPasteUntil(discordUntil);
                      setPasteModalOpen(true);
                    }}
                  >
                    수정
                  </button>
                </div>
              )}

              {team?.settings.discord_guild_id ? (
                <div className="card" style={{ padding: 14, background: "#f8fafc" }}>
                  <div className="space-between" style={{ marginBottom: 8 }}>
                    <strong>✅ 서버 연결됨 ({team.settings.discord_guild_id})</strong>
                    <button className="btn btn-secondary btn-sm" onClick={() => refetchChannels()}>
                      채널 새로고침
                    </button>
                  </div>
                  {channels.length === 0 ? (
                    <p className="muted" style={{ margin: 0 }}>
                      읽을 수 있는 텍스트 채널이 없습니다. 봇 권한을 확인한 뒤 새로고침을 눌러주세요.
                    </p>
                  ) : (
                    <>
                      <div style={{ maxHeight: 140, overflowY: "auto", marginBottom: 12 }}>
                        {channels.map((ch) => (
                          <label key={ch.channel_id} className="row" style={{ marginBottom: 6, cursor: "pointer" }}>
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
                      <div className="field" style={{ marginBottom: 0 }}>
                        <label>수집 기간 (선택 — 대형 채널은 기간 지정 권장)</label>
                        <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 8 }}>
                          <input type="date" className="input" value={discordSince} onChange={(e) => setDiscordSince(e.target.value)} />
                          <input type="date" className="input" value={discordUntil} onChange={(e) => setDiscordUntil(e.target.value)} />
                        </div>
                      </div>
                    </>
                  )}
                </div>
              ) : !discordPasteText.trim() ? (
                <div className="banner banner-info" style={{ marginBottom: 0 }}>
                  권한이 있다면 <strong>디스코드 봇 추가</strong>, 권한이 없다면{" "}
                  <strong>대화 직접 붙여넣기</strong>를 이용하세요.
                </div>
              ) : null}

              <div className="guide-box">
                <h4>디스코드 서버에 봇 추가하고 대화 불러오는 법</h4>
                <ol className="guide-list">
                  <li>
                    <strong>서버 관리 권한이 있는 경우:</strong> 위의 <strong>"디스코드 봇 추가"</strong>를 눌러 팀 서버를 선택하고 승인하세요.
                  </li>
                  <li>
                    승인 후 자동으로 이 팝업으로 돌아오면 수집할 채널을 체크하고 기간을 선택할 수 있습니다.
                  </li>
                  <li>
                    <strong>초대 권한이 없는 경우:</strong> <strong>"대화 직접 붙여넣기"</strong>를 눌러 디스코드에서 드래그 복사한 대화를 그대로 붙여넣으세요. (봇 메시지는 자동 제외)
                  </li>
                  <li>
                    채널을 선택하거나 대화를 붙여넣은 뒤 <strong>다음 →</strong>을 누르면 수집이 시작됩니다.
                  </li>
                </ol>
              </div>
            </div>
          )}

          {/* STEP 3: 구글 드라이브 */}
          {step === 3 && (
            <div>
              <div className="row" style={{ marginBottom: 14 }}>
                <button className="btn btn-secondary" onClick={handleGoogleAuth} disabled={busy}>
                  🔐 구글 계정 로그인 연결
                </button>
              </div>
              <div className="field">
                <label>구글 드라이브 공유 폴더 링크 (또는 폴더 ID)</label>
                <input
                  className="input"
                  placeholder="예: https://drive.google.com/drive/folders/1AbCdEf..."
                  value={driveFolder}
                  onChange={(e) => setDriveFolder(e.target.value)}
                />
              </div>

              <div className="guide-box">
                <h4>구글 드라이브 폴더 연결하는 법</h4>
                <ol className="guide-list">
                  <li>
                    위의 <strong>"구글 계정 로그인 연결"</strong> 버튼을 눌러 팀 공유 폴더에 접근할 수 있는 구글 계정으로 로그인합니다.
                  </li>
                  <li>
                    Google Drive 웹에서 팀 프로젝트 문서들이 모여 있는 <strong>공유 폴더</strong>를 엽니다.
                  </li>
                  <li>
                    브라우저 주소창의 URL(<code>https://drive.google.com/drive/folders/...</code>)을 그대로 복사합니다.
                  </li>
                  <li>
                    위 입력칸에 붙여넣고 <strong>다음</strong>을 누르면 폴더 안의 문서 생성·수정·댓글 기록이 수집됩니다.
                  </li>
                </ol>
              </div>
            </div>
          )}

          {/* STEP 4: GitHub */}
          {step === 4 && (
            <div>
              <div className="field">
                <label>GitHub 저장소 링크 (또는 owner/repo)</label>
                <input
                  className="input"
                  placeholder="예: https://github.com/didwoah1216/busted"
                  value={githubRepo}
                  onChange={(e) => setGithubRepo(e.target.value)}
                />
              </div>

              <div className="guide-box">
                <h4>GitHub 저장소 연결하는 법</h4>
                <ol className="guide-list">
                  <li>
                    팀 프로젝트 코드가 올라간 <strong>GitHub 저장소 페이지</strong>로 이동합니다.
                  </li>
                  <li>
                    브라우저 주소창의 링크(예: <code>https://github.com/팀명/레포명</code>)를 복사합니다.
                  </li>
                  <li>
                    위 입력칸에 붙여넣습니다. *(머지 커밋, lock 파일, 봇·포맷팅 커밋은 자동으로 제외되어 공정하게 집계됩니다)*
                  </li>
                  <li>
                    <strong>완료 및 인물 매핑으로 이동</strong>을 누르면 수집이 시작되고, 바로 같은 팀원끼리 이름을 연결할 수 있습니다.
                  </li>
                </ol>
              </div>
            </div>
          )}
        </div>

        <div className="modal-footer">
          {step === 0 ? (
            <>
              <button className="btn btn-secondary" onClick={handleClose} disabled={busy}>
                취소
              </button>
              <button
                type="submit"
                form="create-project-form"
                className="btn"
                disabled={busy || !projectName.trim()}
              >
                {createProjectMut.isPending ? "생성 중..." : "프로젝트 만들기"}
              </button>
            </>
          ) : (
            <>
              <div>
                {step > 1 && (
                  <button
                    className="btn btn-secondary"
                    disabled={busy}
                    onClick={() => {
                      setErr(null);
                      setInfo(null);
                      setStep((step - 1) as WizardStep);
                    }}
                  >
                    ← 이전
                  </button>
                )}
              </div>

              <div className="row" style={{ gap: 8 }}>
                <button
                  className="btn btn-secondary"
                  disabled={busy}
                  onClick={() => {
                    setErr(null);
                    setInfo(null);
                    const sKey = step as 1 | 2 | 3 | 4;
                    setStepStatus((prev) => ({ ...prev, [sKey]: "skipped" }));
                    if (step < 4) {
                      setStep((step + 1) as WizardStep);
                    } else {
                      finishWizard();
                    }
                  }}
                >
                  건너뛰기
                </button>

                <button
                  className="btn"
                  disabled={busy || !canProceed}
                  onClick={() => {
                    setErr(null);
                    if (step === 1 && kakaoFile) {
                      kakaoUploadMut.mutate();
                    } else if (step === 2) {
                      if (hasDiscordBot) {
                        if (selectedChannels.length > 0) discordFetchMut.mutate();
                      } else if (discordPasteText.trim()) {
                        discordPasteMut.mutate();
                      }
                    } else if (step === 3 && driveFolder.trim()) {
                      driveSyncMut.mutate();
                    } else if (step === 4 && githubRepo.trim()) {
                      githubSyncMut.mutate();
                    }
                  }}
                >
                  {busy
                    ? "처리 중..."
                    : step === 4
                      ? "완료 (인물 매핑으로 이동)"
                      : "다음 →"}
                </button>
              </div>
            </>
          )}
        </div>
      </div>

      {pasteModalOpen && (
        <div
          className="submodal-backdrop"
          onClick={(e) => e.target === e.currentTarget && setPasteModalOpen(false)}
        >
          <div className="submodal-card">
            <div className="modal-header" style={{ padding: "14px 18px" }}>
              <h4 style={{ margin: 0 }}>디스코드 대화 직접 붙여넣기</h4>
              <button
                className="btn btn-secondary btn-sm"
                onClick={() => setPasteModalOpen(false)}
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
                  placeholder={"홍길동 — 2026-11-19 오후 5:36\nERD 초안 올렸습니다\n김철수 — 2026-11-19 오후 5:40\n확인했어요!"}
                  value={draftPasteText}
                  onChange={(e) => setDraftPasteText(e.target.value)}
                />
              </div>
              <div className="field" style={{ marginBottom: 0 }}>
                <label>수집 기간 (선택 — 비워두면 전체)</label>
                <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 8 }}>
                  <input
                    type="date"
                    className="input"
                    value={draftPasteSince}
                    onChange={(e) => setDraftPasteSince(e.target.value)}
                  />
                  <input
                    type="date"
                    className="input"
                    value={draftPasteUntil}
                    onChange={(e) => setDraftPasteUntil(e.target.value)}
                  />
                </div>
              </div>
            </div>
            <div className="modal-footer" style={{ padding: "12px 18px" }}>
              <button
                className="btn btn-secondary btn-sm"
                onClick={() => setPasteModalOpen(false)}
              >
                취소
              </button>
              <button
                className="btn btn-sm"
                disabled={!draftPasteText.trim()}
                onClick={() => {
                  setDiscordPasteText(draftPasteText);
                  setDiscordSince(draftPasteSince);
                  setDiscordUntil(draftPasteUntil);
                  setPasteModalOpen(false);
                }}
              >
                적용하기
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
