import { createBrowserRouter, Navigate, Outlet } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { api } from "./api/client";
import type { UserMe } from "./api/types";
import { Layout } from "./components/Layout";
import { LoginPage } from "./pages/LoginPage";
import { SignupPage } from "./pages/SignupPage";
import { TeamsPage } from "./pages/TeamsPage";
import { ConnectPage } from "./pages/ConnectPage";
import { MappingPage } from "./pages/MappingPage";
import { JobsPage } from "./pages/JobsPage";
import { DashboardPage } from "./pages/DashboardPage";
import { EvidencePage } from "./pages/EvidencePage";

function RequireAuth() {
  const { data, isLoading, isError } = useQuery({
    queryKey: ["me"],
    queryFn: () => api.get<UserMe>("/auth/me", true),
    retry: false,
  });

  if (isLoading) {
    return <div className="container muted">인증 확인 중...</div>;
  }
  if (isError || !data) {
    return <Navigate to="/login" replace />;
  }
  return (
    <Layout>
      <Outlet />
    </Layout>
  );
}

export const router = createBrowserRouter([
  { path: "/login", element: <LoginPage /> },
  { path: "/signup", element: <SignupPage /> },
  {
    element: <RequireAuth />,
    children: [
      { path: "/", element: <Navigate to="/teams" replace /> },
      { path: "/teams", element: <TeamsPage /> },
      { path: "/teams/:id", element: <DashboardPage /> },
      { path: "/teams/:id/connect", element: <ConnectPage /> },
      { path: "/teams/:id/mapping", element: <MappingPage /> },
      { path: "/teams/:id/jobs", element: <JobsPage /> },
      { path: "/teams/:id/members/:mid", element: <EvidencePage /> },
    ],
  },
]);
