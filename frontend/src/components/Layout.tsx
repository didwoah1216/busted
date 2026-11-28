import { useEffect, useState } from "react";
import { Link, NavLink, useLocation, useNavigate, useParams } from "react-router-dom";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, ApiError } from "../api/client";
import type { TeamListItem, UserMe } from "../api/types";
import {
  clearSavedWizard,
  loadSavedWizard,
  ProjectWizardModal,
  type WizardStep,
} from "./ProjectWizardModal";

export function Layout({ children }: { children: React.ReactNode }) {
  const { id } = useParams();
  const activeTeamId = id ? Number(id) : null;
  const navigate = useNavigate();
  const location = useLocation();
  const qc = useQueryClient();

  const [wizardOpen, setWizardOpen] = useState(false);
  const [wizardTeamId, setWizardTeamId] = useState<number | null>(null);
  const [wizardStep, setWizardStep] = useState<WizardStep>(0);
  const [sideErr, setSideErr] = useState<string | null>(null);

  // Discord / Google OAuth 콜백 후 진행 중이던 위자드 자동 복원
  useEffect(() => {
    const params = new URLSearchParams(location.search);
    if (params.get("discord") === "ok" || params.get("google") === "ok") {
      const saved = loadSavedWizard();
      if (saved) {
        setWizardTeamId(saved.teamId);
        setWizardStep(saved.step);
        setWizardOpen(true);
      }
    }
  }, [location.search]);

  const { data: me } = useQuery({
    queryKey: ["me"],
    queryFn: () => api.get<UserMe>("/auth/me", true),
    retry: false,
  });

  const { data: teams = [] } = useQuery({
    queryKey: ["teams"],
    queryFn: () => api.get<TeamListItem[]>("/teams"),
  });

  const deleteMut = useMutation({
    mutationFn: (teamId: number) => api.delete(`/teams/${teamId}`),
    onSuccess: (_data, deletedId) => {
      qc.invalidateQueries({ queryKey: ["teams"] });
      if (activeTeamId === deletedId) {
        const remaining = teams.filter((t) => t.team_id !== deletedId);
        navigate(remaining.length > 0 ? `/teams/${remaining[0].team_id}` : "/teams");
      }
    },
    onError: (e) => setSideErr(e instanceof ApiError ? e.message : "프로젝트 삭제 실패"),
  });

  const onLogout = async () => {
    clearSavedWizard();
    await api.post("/auth/logout");
    qc.clear();
    navigate("/login");
  };

  const openNewProjectModal = () => {
    clearSavedWizard();
    setWizardTeamId(null);
    setWizardStep(0);
    setWizardOpen(true);
  };

  return (
    <div className="app-shell">
      <aside className="sidebar">
        <div className="sidebar-brand">
          <Link to="/teams" className="sidebar-brand-title" style={{ textDecoration: "none" }}>
            Busted
          </Link>
          <span style={{ fontSize: 11, color: "var(--sidebar-muted)" }}>기여도 평가</span>
        </div>

        <div className="sidebar-section-header">
          <span>내 프로젝트 ({teams.length})</span>
          <button className="sidebar-new-btn" onClick={openNewProjectModal}>
            + 새 프로젝트
          </button>
        </div>

        {sideErr && (
          <div style={{ background: "#7f1d1d", color: "#fecaca", padding: "6px 8px", borderRadius: 6, fontSize: 12, marginBottom: 8 }}>
            {sideErr}
          </div>
        )}

        <div className="sidebar-projects">
          {teams.length === 0 ? (
            <div style={{ padding: "12px 6px", fontSize: 13, color: "var(--sidebar-muted)" }}>
              아직 프로젝트가 없습니다.
              <br />
              위 <strong>+ 새 프로젝트</strong>로 시작하세요.
            </div>
          ) : (
            teams.map((t) => {
              const isActive = activeTeamId === t.team_id;
              return (
                <div
                  key={t.team_id}
                  className={`sidebar-project-item ${isActive ? "active" : ""}`}
                >
                  <Link
                    to={`/teams/${t.team_id}`}
                    style={{ flex: 1, minWidth: 0, color: "inherit", textDecoration: "none" }}
                  >
                    <div className="sidebar-project-name">{t.name}</div>
                    <div className="sidebar-project-meta">
                      {t.course_code ? `${t.course_code} · ` : ""}팀원 {t.member_count}명
                    </div>
                  </Link>
                  {t.role === "LEADER" && (
                    <button
                      className="sidebar-del-btn"
                      title="프로젝트 삭제"
                      onClick={(e) => {
                        e.stopPropagation();
                        if (confirm(`"${t.name}" 프로젝트와 수집된 모든 데이터를 삭제할까요?`)) {
                          deleteMut.mutate(t.team_id);
                        }
                      }}
                    >
                      ✕
                    </button>
                  )}
                </div>
              );
            })
          )}
        </div>

        {me && (
          <div className="sidebar-footer">
            <div style={{ fontWeight: 600, color: "#fff" }}>{me.display_name}</div>
            <div style={{ fontSize: 12, color: "var(--sidebar-muted)", marginBottom: 8 }}>
              {me.email}
            </div>
            <button
              className="btn btn-secondary btn-sm"
              style={{ width: "100%", background: "#1e293b", color: "#e2e8f0", borderColor: "#334155" }}
              onClick={onLogout}
            >
              로그아웃
            </button>
          </div>
        )}
      </aside>

      <main className="main-area">
        <div className="container">
          {id && (
            <nav className="nav-tabs">
              <NavLink to={`/teams/${id}`} end className={({ isActive }) => `nav-tab ${isActive ? "active" : ""}`}>
                대시보드
              </NavLink>
              <NavLink to={`/teams/${id}/connect`} className={({ isActive }) => `nav-tab ${isActive ? "active" : ""}`}>
                데이터 연결
              </NavLink>
              <NavLink to={`/teams/${id}/mapping`} className={({ isActive }) => `nav-tab ${isActive ? "active" : ""}`}>
                인물 매핑
              </NavLink>
              <NavLink to={`/teams/${id}/jobs`} className={({ isActive }) => `nav-tab ${isActive ? "active" : ""}`}>
                수집 진행률
              </NavLink>
            </nav>
          )}
          {children}
        </div>
      </main>

      {wizardOpen && (
        <ProjectWizardModal
          initialTeamId={wizardTeamId}
          initialStep={wizardStep}
          onClose={() => setWizardOpen(false)}
        />
      )}
    </div>
  );
}
